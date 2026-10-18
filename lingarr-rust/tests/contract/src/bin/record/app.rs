//! Builds and runs the original .NET server as a child process.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tempfile::TempDir;
use tokio::process::{Child, Command};

/// Environment variables the .NET app reads as setting overrides or configuration (04 §Startup
/// sequence, 08); removed from the child's environment so the user's shell can't leak into the
/// recording (their `_FILE` variants too).
const CLEARED_VARS: &[&str] = &[
    "RADARR_URL",
    "RADARR_API_KEY",
    "SONARR_URL",
    "SONARR_API_KEY",
    "SOURCE_LANGUAGES",
    "TARGET_LANGUAGES",
    "SERVICE_TYPE",
    "LIBRE_TRANSLATE_URL",
    "LIBRE_TRANSLATE_API_KEY",
    "AI_PROMPT",
    "OPENAI_MODEL",
    "OPENAI_API_KEY",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_VERSION",
    "LOCAL_AI_MODEL",
    "LOCAL_AI_API_KEY",
    "LOCAL_AI_ENDPOINT",
    "GEMINI_MODEL",
    "GEMINI_API_KEY",
    "DEEPSEEK_MODEL",
    "DEEPSEEK_API_KEY",
    "DEEPL_API_KEY",
    "AUTH_ENABLED",
    "TELEMETRY_ENABLED",
    "BASE_PATH",
    "DB_HOST",
    "DB_PORT",
    "DB_DATABASE",
    "DB_USERNAME",
    "DB_PASSWORD",
];

/// The running .NET app.
pub struct DotnetApp {
    child: Child,
    pub base_url: String,
    pub log_path: PathBuf,
    _dir: TempDir,
}

/// `Lingarr.Server` project directory: `$LINGARR_DOTNET_PROJECT`, else `../Lingarr.Server` next
/// to the Rust workspace.
pub fn project_dir() -> PathBuf {
    std::env::var_os("LINGARR_DOTNET_PROJECT")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Lingarr.Server"))
}

/// `dotnet build -c Release` (skipped with `LINGARR_CONTRACT_SKIP_BUILD=1`), then returns the
/// built `Lingarr.Server.dll`.
pub async fn build(project: &Path) -> Result<PathBuf> {
    if std::env::var("LINGARR_CONTRACT_SKIP_BUILD").as_deref() != Ok("1") {
        tracing::info!(project = %project.display(), "dotnet build -c Release");
        let status = Command::new("dotnet")
            .arg("build")
            .arg(project)
            .args(["-c", "Release", "--nologo", "-v", "quiet"])
            .stdin(Stdio::null())
            .status()
            .await
            .context("running dotnet build")?;
        if !status.success() {
            bail!("dotnet build failed: {status}");
        }
    }
    let release = project.join("bin/Release");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&release).with_context(|| release.display().to_string())? {
        let dll = entry?.path().join("Lingarr.Server.dll");
        if dll.is_file() {
            found.push(dll);
        }
    }
    found.sort();
    found
        .pop()
        .with_context(|| format!("no Lingarr.Server.dll under {}", release.display()))
}

fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

impl DotnetApp {
    /// Starts the app with a fresh SQLite database, Hangfire store and key ring in a temporary
    /// directory, and waits until `GET /api/version` answers.
    pub async fn start(dll: &Path) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("lingarr-contract-app-")
            .tempdir()?;
        let root = dir.path().canonicalize()?;
        let webroot = root.join("wwwroot");
        std::fs::create_dir_all(&webroot)?;
        std::fs::write(
            webroot.join("index.html"),
            "<!doctype html><html><head></head><body>contract</body></html>",
        )?;
        // The app lower-cases ENCRYPTION_KEYS; keep the directory name lower-case.
        let keys = root.join("keys");
        let log_path = root.join("app.log");
        let log = std::fs::File::create(&log_path)?;
        let port = free_port()?;
        let base_url = format!("http://127.0.0.1:{port}");
        let content_root = dll.parent().context("dll has no directory")?;

        let mut command = Command::new("dotnet");
        command
            .arg(dll)
            .current_dir(content_root)
            .env("ASPNETCORE_URLS", &base_url)
            .env("ASPNETCORE_ENVIRONMENT", "Production")
            .env("ASPNETCORE_WEBROOT", &webroot)
            .env("DB_CONNECTION", "sqlite")
            .env("SQLITE_DB_PATH", root.join("lingarr.db"))
            .env("DB_HANGFIRE_SQLITE_PATH", root.join("hangfire.db"))
            .env("ENCRYPTION_KEYS", &keys)
            .env("MAX_CONCURRENT_JOBS", "1")
            .env("TZ", "UTC")
            // The version check calls api.lingarr.com: send it to a closed local port so it
            // fails fast and `latestVersion` falls back to the current version every run.
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("NO_PROXY", "127.0.0.1,localhost")
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true);
        for var in CLEARED_VARS {
            command.env_remove(var).env_remove(format!("{var}_FILE"));
        }
        let child = command.spawn().context("starting dotnet")?;
        let mut app = Self {
            child,
            base_url,
            log_path,
            _dir: dir,
        };
        if let Err(error) = app.wait_ready().await {
            app.stop().await;
            return Err(error);
        }
        Ok(app)
    }

    async fn wait_ready(&mut self) -> Result<()> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait()? {
                bail!(
                    "dotnet exited during startup ({status}); see {}",
                    self.log_path.display()
                );
            }
            if let Ok(response) = http
                .get(format!("{}/api/version", self.base_url))
                .send()
                .await
                && response.status().is_success()
            {
                tracing::info!(url = %self.base_url, "dotnet app ready");
                // Recurring jobs are registered on ApplicationStarted; let that settle.
                tokio::time::sleep(Duration::from_secs(2)).await;
                return Ok(());
            }
            if started.elapsed() > Duration::from_secs(180) {
                bail!(
                    "dotnet app not ready after 180 s; see {}",
                    self.log_path.display()
                );
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// Kills the child and waits for it.
    pub async fn stop(&mut self) {
        let _ = self.child.start_kill();
        match tokio::time::timeout(Duration::from_secs(15), self.child.wait()).await {
            Ok(Ok(status)) => tracing::info!(%status, "dotnet app stopped"),
            Ok(Err(error)) => tracing::error!(%error, "waiting for dotnet app"),
            Err(_) => tracing::error!("dotnet app did not exit after kill"),
        }
    }
}
