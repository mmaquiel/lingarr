//! Router composition and cheap, cloneable application state.

use crate::{
    config::Config,
    web::{self, WebAssets},
};
use anyhow::Result;
use axum::{Json, Router, http::StatusCode, routing::get};
use lingarr_core::{events::EventBus, settings::SettingsStore};
use serde_json::{Value, json};
use std::sync::Arc;

pub use crate::startup::db::DatabaseConnection;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Arc<DatabaseConnection>,
    pub settings: Arc<dyn SettingsStore>,
    pub events: EventBus,
    web: Arc<WebAssets>,
}

impl AppState {
    pub async fn new(
        config: Config,
        db: DatabaseConnection,
        settings: Arc<dyn SettingsStore>,
    ) -> Result<Self> {
        let web = WebAssets::load(config.web_root.clone(), config.base_path.as_deref()).await;
        Ok(Self {
            config: Arc::new(config),
            db: Arc::new(db),
            settings,
            events: EventBus::default(),
            web: Arc::new(web),
        })
    }
}

pub fn router(state: AppState) -> Router {
    let app = Router::new()
        // Mount services so both /api and /api/ enter the API router, including
        // its JSON fallback. A flattened nested fallback omits the trailing slash.
        .nest_service("/api", api_routes().with_state(state.clone()))
        .fallback_service(web::router(state.web.clone()));
    match &state.config.base_path {
        Some(base) => Router::new().nest_service(base, app),
        None => app,
    }
}

/// Later HTTP/API tasks add business routes and the auth layer here. Health stays
/// anonymous (08 §Deployment); mount the protected subrouter separately so its
/// middleware can enforce 02 §Authorization model without affecting health/static.
pub fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
        .fallback(api_not_found)
}

async fn api_not_found() -> (StatusCode, Json<Value>) {
    (StatusCode::NOT_FOUND, Json(json!({"message": "Not found"})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::{Client, Response, header};
    use std::path::Path;
    use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

    struct Server {
        url: String,
        client: Client,
        shutdown: Option<oneshot::Sender<()>>,
        task: Option<JoinHandle<()>>,
        db: DatabaseConnection,
        _database_dir: tempfile::TempDir,
    }

    impl Server {
        async fn start(root: &Path, base: &str) -> Self {
            let database_dir = tempfile::tempdir().unwrap();
            let config = Config::from_lookup(|key| match key {
                "WEB_ROOT" => Some(root.to_str().unwrap().to_owned()),
                "BASE_PATH" => Some(base.to_owned()),
                "SQLITE_DB_PATH" => {
                    Some(database_dir.path().join("app.db").to_str().unwrap().into())
                }
                "ENCRYPTION_KEYS" => {
                    Some(database_dir.path().join("keys").to_str().unwrap().into())
                }
                _ => None,
            })
            .unwrap();
            let state = crate::startup::initialize(config).await.unwrap();
            let db = state.db.as_ref().clone();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let (shutdown, rx) = oneshot::channel();
            let task = tokio::spawn(async move {
                axum::serve(listener, router(state))
                    .with_graceful_shutdown(async {
                        let _ = rx.await;
                    })
                    .await
                    .unwrap();
            });
            Self {
                url,
                client: Client::builder()
                    .timeout(std::time::Duration::from_secs(5))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .unwrap(),
                shutdown: Some(shutdown),
                task: Some(task),
                db,
                _database_dir: database_dir,
            }
        }

        async fn get(&self, path: &str) -> Response {
            self.client
                .get(format!("{}{path}", self.url))
                .send()
                .await
                .unwrap()
        }

        async fn stop(mut self) {
            let _ = self.shutdown.take().unwrap().send(());
            self.task.take().unwrap().await.unwrap();
            self.db.clone().close().await.unwrap();
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            if let Some(task) = &self.task {
                task.abort();
            }
        }
    }

    // 08 §Deployment; 02 intro; 01 intro: health/API boundaries and SPA assets under BASE_PATH.
    #[tokio::test]
    async fn router_root_and_base_path() {
        for base in ["", "/lingarr", "/apps/lingarr"] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(
                dir.path().join("index.html"),
                "<head><title>SPA</title></head>",
            )
            .unwrap();
            std::fs::write(dir.path().join("app.js"), "console.log('unchanged');").unwrap();
            // API-looking files cannot escape the API's JSON fallback.
            std::fs::create_dir(dir.path().join("api")).unwrap();
            std::fs::write(dir.path().join("api/x"), "not JSON").unwrap();
            let server = Server::start(dir.path(), base).await;
            let response = server.get(&format!("{base}/api/health")).await;
            assert_eq!(response.status(), 200);
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"status":"ok"})
            );
            for path in ["/api/x", "/api", "/api/", "/api/unknown/deep"] {
                let response = server.get(&format!("{base}{path}")).await;
                assert_eq!(response.status(), 404, "{base}{path}");
                assert_eq!(
                    response.json::<Value>().await.unwrap(),
                    json!({"message":"Not found"})
                );
            }
            for path in ["/", "/movies/42", "/index.html", "/missing.js"] {
                let response = server.get(&format!("{base}{path}")).await;
                assert_eq!(response.status(), 200, "{base}{path}");
                assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
                assert!(
                    response.headers()[header::CONTENT_TYPE]
                        .to_str()
                        .unwrap()
                        .starts_with("text/html")
                );
                assert_eq!(
                    response.text().await.unwrap(),
                    format!("<head><base href=\"{base}/\"><title>SPA</title></head>")
                );
            }
            let response = server.get(&format!("{base}/app.js")).await;
            assert_eq!(response.status(), 200);
            assert!(
                response.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .contains("javascript")
            );
            assert_eq!(response.text().await.unwrap(), "console.log('unchanged');");
            let response = server
                .client
                .post(format!("{}{base}/api/x", server.url))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), 404);
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"message":"Not found"})
            );
            assert_eq!(
                server
                    .client
                    .post(format!("{}{base}/movies", server.url))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                405
            );
            if !base.is_empty() {
                for outside in [
                    "/",
                    "/api/health",
                    "/index.html",
                    "/app.js",
                    "/other/movies",
                ] {
                    assert_eq!(server.get(outside).await.status(), 404);
                }
                assert_eq!(
                    server
                        .get(&format!("{base}extra/api/health"))
                        .await
                        .status(),
                    404
                );
                // Both prefix forms should work without a redirect out of the base path.
                assert_eq!(server.get(base).await.status(), 200);
            }
            server.stop().await;
        }
    }

    // 01 intro: index read once, existing base replaced even for explicit /index.html.
    #[tokio::test]
    async fn cached_index_with_replaced_base() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.html");
        std::fs::write(&path, "<head><base href=\"/old/\"></head>").unwrap();
        let server = Server::start(dir.path(), "/lingarr").await;
        std::fs::write(&path, "changed on disk").unwrap();
        for path in [
            "/lingarr/",
            "/lingarr/index.html",
            "/lingarr/deep/link",
            "/lingarr/%69ndex.html",
            "/lingarr/index%2ehtml",
        ] {
            let response = server.get(path).await;
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
            assert_eq!(
                response.text().await.unwrap(),
                "<head><base href=\"/lingarr/\"></head>"
            );
        }
        server.stop().await;
    }

    // 08 §Environment variables: missing WEB_ROOT keeps API alive and static paths 404.
    #[tokio::test]
    async fn missing_web_root() {
        let dir = tempfile::tempdir().unwrap();
        for base in ["", "/lingarr"] {
            let root = dir.path().join("missing");
            let server = Server::start(&root, base).await;
            assert_eq!(
                server.get(&format!("{base}/api/health")).await.status(),
                200
            );
            for path in ["/", "/index.html", "/app.js", "/movies"] {
                assert_eq!(server.get(&format!("{base}{path}")).await.status(), 404);
            }
            server.stop().await;
        }
    }

    // 01 intro; 08 §Environment variables: missing index doesn't hide existing assets.
    #[tokio::test]
    async fn missing_index() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.js"), "asset").unwrap();
        let server = Server::start(dir.path(), "").await;
        assert_eq!(server.get("/app.js").await.status(), 200);
        assert_eq!(server.get("/deep/link").await.status(), 404);
        assert_eq!(server.get("/api/health").await.status(), 200);
        server.stop().await;
    }
}
