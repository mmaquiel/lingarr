use anyhow::{Context, Result};
use lingarr_server::logs::{LogBuffer, LogLayer};
use lingarr_server::{config::Config, startup};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,sea_orm=warn,hyper=warn,reqwest=warn"));
    let logs = LogBuffer::default();
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(lingarr_server::logs::ColourWriter))
        .with(LogLayer(logs.clone()))
        .init();
    if let Err(error) = run(logs).await {
        tracing::error!(error = %format!("{error:#}"), "Server failed");
        return Err(error);
    }
    Ok(())
}

async fn run(logs: LogBuffer) -> Result<()> {
    let mut state = startup::initialize(Config::from_env()?).await?;
    state.logs = logs;
    let listener = tokio::net::TcpListener::bind(&state.config.listen_addr)
        .await
        .context("Unable to bind LISTEN_ADDR")?;
    tracing::info!(address = %listener.local_addr()?, version = state.config.version, "Server listening");
    startup::serve(state, listener, shutdown_signal()?).await
}

fn shutdown_signal() -> Result<impl Future<Output = ()> + Send> {
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .context("Unable to install SIGTERM handler")?;
    Ok(async move {
        let ctrl_c = async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "Unable to listen for SIGINT; shutting down");
            }
        };
        let terminate = async {
            #[cfg(unix)]
            terminate.recv().await;
            #[cfg(not(unix))]
            std::future::pending::<()>().await;
        };
        tokio::select! {
            () = ctrl_c => {},
            () = terminate => {},
        }
        tracing::info!("Shutdown requested; draining HTTP connections");
    })
}
