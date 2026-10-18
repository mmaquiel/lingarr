//! Records the .NET app's HTTP and real-time contract into `tests/contract/fixtures/*.json`.
//!
//! `cargo run -p lingarr-contract --bin record` starts the mocks and the media tree, builds and
//! starts `../Lingarr.Server` (Release) on a free port with a fresh database, subscribes to the
//! three SignalR hubs over long polling, runs the scenarios in order, normalises everything and
//! writes one fixture per scenario. The child process is always killed.
//!
//! Environment:
//! - `LINGARR_DOTNET_PROJECT`: path of the `Lingarr.Server` project (default: next to the Rust
//!   workspace);
//! - `LINGARR_CONTRACT_SKIP_BUILD=1`: use the existing Release build;
//! - `RUST_LOG`: log filter (default `info`).
//!
//! The process exits with status 1 when any step returned an unexpected status, a wait timed
//! out or a hub connection died (the fixtures are still written, so they can be inspected).

mod app;
mod scenarios;
mod session;
mod signalr;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use lingarr_contract::fixture::CHANNELS;
use lingarr_contract::media::MediaTree;
use lingarr_contract::mocks::{self, MockServer};
use lingarr_contract::normalize::{self, Normalizer};

use crate::app::DotnetApp;
use crate::session::Session;

/// Everything the scenarios need besides the session.
pub struct Env {
    pub media: MediaTree,
    pub radarr: MockServer,
    pub sonarr: MockServer,
    pub openai: MockServer,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match run().await {
        Ok(warnings) if warnings.is_empty() => ExitCode::SUCCESS,
        Ok(warnings) => {
            eprintln!("recorded with {} warning(s):", warnings.len());
            for warning in warnings {
                eprintln!("  - {warning}");
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<Vec<String>> {
    let env = Env {
        media: MediaTree::build()?,
        radarr: mocks::start_radarr().await?,
        sonarr: mocks::start_sonarr().await?,
        openai: mocks::start_openai().await?,
    };
    let dll = app::build(&app::project_dir()).await?;
    let mut app = DotnetApp::start(&dll).await?;
    let result = tokio::select! {
        result = record(&app, &env) => result,
        _ = tokio::signal::ctrl_c() => Err(anyhow::anyhow!("interrupted")),
    };
    app.stop().await;
    if result.is_err() {
        eprintln!("dotnet log: {}", app.log_path.display());
    }
    result
}

async fn record(app: &DotnetApp, env: &Env) -> Result<Vec<String>> {
    let events = signalr::EventLog::new();
    let mut hubs = Vec::new();
    for hub in CHANNELS {
        hubs.push(signalr::connect(&app.base_url, hub, events.clone()).await?);
    }
    let normalizer = Normalizer::new()
        .with(env.media.root().to_string_lossy(), normalize::MEDIA)
        .with(env.radarr.base_url(), normalize::RADARR)
        .with(env.sonarr.base_url(), normalize::SONARR)
        .with(env.openai.base_url(), normalize::OPENAI)
        .with(app.base_url.clone(), normalize::SERVER);
    let mut session = Session::new(app.base_url.clone(), normalizer, events.clone())?;
    scenarios::run(&mut session, env).await?;
    for dead in events.take_dead() {
        session.warn(dead);
    }
    session.finish();
    drop(hubs);
    write_fixtures(&session)?;
    Ok(session.warnings)
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

fn write_fixtures(session: &Session) -> Result<()> {
    let dir = fixtures_dir();
    std::fs::create_dir_all(&dir)?;
    let written: Vec<String> = session
        .fixtures
        .iter()
        .map(|(stem, _)| format!("{stem}.json"))
        .collect();
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.ends_with(".json") && !written.iter().any(|w| w == name) {
            std::fs::remove_file(&path)?;
        }
    }
    for ((_, fixture), name) in session.fixtures.iter().zip(&written) {
        let mut text = serde_json::to_string_pretty(fixture)?;
        text.push('\n');
        std::fs::write(dir.join(name), text).with_context(|| name.clone())?;
        tracing::info!(file = %name, steps = fixture.steps.len(), events = fixture.events.len(), "fixture written");
    }
    Ok(())
}
