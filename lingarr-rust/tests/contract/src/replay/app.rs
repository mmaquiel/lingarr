//! Real binary lifecycle, isolated from shell settings (08).
use anyhow::{Context, Result, bail, ensure};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tempfile::TempDir;
use tokio::process::{Child, Command};

pub struct App {
    child: Child,
    pub base: String,
    log: PathBuf,
    _dir: TempDir,
}

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

impl App {
    pub async fn start() -> Result<Self> {
        let root = workspace();
        let status = Command::new("cargo")
            .args(["build", "-p", "lingarr-server"])
            .current_dir(&root)
            .kill_on_drop(true)
            .status()
            .await
            .context("build Rust server")?;
        ensure!(
            status.success(),
            "cargo build -p lingarr-server failed: {status}"
        );
        let metadata = Command::new("cargo")
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .current_dir(&root)
            .kill_on_drop(true)
            .output()
            .await?;
        ensure!(metadata.status.success(), "cargo metadata failed");
        let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout)?;
        let package = metadata["packages"]
            .as_array()
            .context("metadata packages")?
            .iter()
            .find(|p| p["name"] == "lingarr-server")
            .context("lingarr-server package")?;
        let bins: Vec<_> = package["targets"]
            .as_array()
            .context("package targets")?
            .iter()
            .filter(|t| {
                t["kind"]
                    .as_array()
                    .is_some_and(|k| k.iter().any(|v| v == "bin"))
            })
            .collect();
        ensure!(
            bins.len() == 1,
            "expected one server binary, found {}",
            bins.len()
        );
        let binary_name = bins[0]["name"].as_str().context("server binary name")?;
        let binary = PathBuf::from(
            metadata["target_directory"]
                .as_str()
                .context("target directory")?,
        )
        .join("debug")
        .join(format!("{binary_name}{}", std::env::consts::EXE_SUFFIX));
        let dir = tempfile::Builder::new()
            .prefix("lingarr-replay-")
            .tempdir()?;
        let temp = dir.path().canonicalize()?;
        let web = temp.join("web");
        std::fs::create_dir(&web)?;
        std::fs::write(
            web.join("index.html"),
            "<!doctype html><html><head></head><body>contract</body></html>",
        )?;
        let log = temp.join("server.log");
        let output = std::fs::File::create(&log)?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let base = format!("http://127.0.0.1:{port}");
        // A closed local proxy makes the external version check fail immediately. Local
        // mock traffic bypasses it. Set both cases to override the caller's proxy env.
        let mut command = Command::new(binary);
        command.current_dir(&root);
        for name in [
            "RADARR_URL",
            "RADARR_API_KEY",
            "SONARR_URL",
            "SONARR_API_KEY",
            "SOURCE_LANGUAGES",
            "TARGET_LANGUAGES",
            "SERVICE_TYPE",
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
            "AUTH_ENABLED",
            "BASE_PATH",
            "LIBRE_TRANSLATE_URL",
            "LIBRE_TRANSLATE_API_KEY",
            "DEEPL_API_KEY",
            "TELEMETRY_ENABLED",
            "DB_HOST",
            "DB_PORT",
            "DB_DATABASE",
            "DB_USERNAME",
            "DB_PASSWORD",
            "DB_HANGFIRE_SQLITE_PATH",
        ] {
            command.env_remove(name).env_remove(format!("{name}_FILE"));
        }
        for name in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            command.env(name, "http://127.0.0.1:9");
        }
        for name in ["NO_PROXY", "no_proxy"] {
            command.env(name, "127.0.0.1,localhost");
        }
        let child = command
            .env("LISTEN_ADDR", format!("127.0.0.1:{port}"))
            .env("DB_CONNECTION", "sqlite")
            .env("SQLITE_DB_PATH", temp.join("app.db"))
            .env("ENCRYPTION_KEYS", temp.join("keys"))
            .env("WEB_ROOT", &web)
            .env("SubtitleCache__RootPath", temp.join("cache"))
            .env("MAX_CONCURRENT_JOBS", "1")
            .env("TZ", "UTC")
            .env("VERSION", "0.0.0-dev")
            .env("RUST_LOG", "info,sqlx=warn,sea_orm=warn")
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output)
            .kill_on_drop(true)
            .spawn()
            .context("spawn lingarr-server")?;
        let mut app = Self {
            child,
            base,
            log,
            _dir: dir,
        };
        let result = app.ready().await;
        if result.is_err() {
            app.stop().await;
        }
        result?;
        Ok(app)
    }
    async fn ready(&mut self) -> Result<()> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = self.child.try_wait()? {
                bail!("server exited: {status}\n{}", self.logs());
            }
            if let Ok(response) = client.get(format!("{}/api/health", self.base)).send().await
                && response.status().is_success()
            {
                return Ok(());
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "server startup timeout\n{}",
                self.logs()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    pub fn logs(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
    pub async fn stop(&mut self) {
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}
