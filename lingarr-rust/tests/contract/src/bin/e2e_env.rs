//! Offline upstreams for the W3-e2e browser run: the Radarr, Sonarr and OpenAI-compatible
//! mocks plus the matching media tree, kept alive until the process is killed.
//!
//! Prints one JSON object with the mock URLs, the API keys and the media directories, so the
//! orchestrator can mount `moviesDir`/`tvDir` at the upstream roots (`/media/movies`,
//! `/media/tv`) and the e2e agent can type the URLs into the settings pages.

use lingarr_contract::media::MediaTree;
use lingarr_contract::mocks::{arr, data, openai};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let media = MediaTree::build()?;
    let radarr = arr::start_radarr().await?;
    let sonarr = arr::start_sonarr().await?;
    let openai = openai::start_openai().await?;
    let env = serde_json::json!({
        "radarrUrl": radarr.base_url(),
        "radarrApiKey": data::RADARR_API_KEY,
        "sonarrUrl": sonarr.base_url(),
        "sonarrApiKey": data::SONARR_API_KEY,
        "openaiUrl": openai.base_url(),
        "mediaRoot": media.root(),
        "moviesDir": media.movies_dir(),
        "moviesUpstream": data::RADARR_ROOT,
        "tvDir": media.tv_dir(),
        "tvUpstream": data::SONARR_ROOT,
    });
    println!("{env}");
    std::future::pending::<()>().await;
    Ok(())
}
