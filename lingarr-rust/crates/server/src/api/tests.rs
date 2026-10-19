use super::*;
use crate::{
    app::{self, AppState},
    config::Config,
};
use axum::http::Method;
use lingarr_core::jobs::{FakeJobQueue, JobKind};
use lingarr_db::{
    DbSettingsStore, Encryptor,
    testing::{TestDatabase, test_databases},
};
use lingarr_types::events::{Event, JobStateUpdated, SettingUpdate};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, task::JoinHandle};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
};

struct Server {
    url: String,
    state: AppState,
    client: Client,
    queue: Arc<FakeJobQueue>,
    task: JoinHandle<()>,
    _temp: tempfile::TempDir,
}
impl Server {
    async fn start(db: &TestDatabase, version: &str, upstream: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let config = Config::from_lookup(|key| match key {
            "ENCRYPTION_KEYS" => Some(temp.path().to_str().unwrap().into()),
            "WEB_ROOT" => Some(temp.path().join("web").to_str().unwrap().into()),
            _ => None,
        })
        .unwrap();
        let mut config = config;
        config.version = version.into();
        let settings = Arc::new(DbSettingsStore::new(
            db.db().clone(),
            Encryptor::new(temp.path()).unwrap(),
        ));
        let mut state = AppState::new(config, db.db().clone(), settings)
            .await
            .unwrap();
        let queue = Arc::new(FakeJobQueue::new());
        state.jobs = queue.clone();
        state.heartbeat = Duration::from_millis(40);
        state.version_check = Arc::new(version::VersionCheck::new(upstream.into()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = app::router(state.clone());
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        Self {
            url,
            state,
            client: client(),
            queue,
            task,
            _temp: temp,
        }
    }
    async fn request(&self, client: &Client, method: Method, path: &str, body: Value) -> Response {
        client
            .request(method, format!("{}{path}", self.url))
            .json(&body)
            .send()
            .await
            .unwrap()
    }
    async fn post(&self, path: &str, body: Value) -> Response {
        self.request(&self.client, Method::POST, path, body).await
    }
    async fn get(&self, path: &str) -> Response {
        self.client
            .get(format!("{}{path}", self.url))
            .send()
            .await
            .unwrap()
    }
    async fn settle(&self) {
        let _guard = self.state.settings_lock.lock().await;
    }
    async fn open(&self) {
        self.state
            .settings
            .set_many(
                &[
                    ("onboarding_completed".into(), "true".into()),
                    ("auth_enabled".into(), "false".into()),
                ]
                .into(),
            )
            .await
            .unwrap();
    }
    async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}
fn client() -> Client {
    Client::builder()
        .cookie_store(true)
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}
async fn body(response: Response, status: u16) -> Value {
    assert_eq!(response.status().as_u16(), status);
    response.json().await.unwrap()
}
fn signed_session(state: &AppState, id: i32, username: &str, issued_at: i64) -> String {
    use axum::response::IntoResponse;
    use axum_extra::extract::cookie::{Cookie, SignedCookieJar};
    let response = SignedCookieJar::new(state.cookie_key.clone())
        .add(Cookie::new(
            "Lingarr.Auth",
            serde_json::to_string(&(id, username, issued_at + 7 * 24 * 60 * 60)).unwrap(),
        ))
        .into_response();
    response.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}
fn session_principal(state: &AppState, set_cookie: &str) -> (i32, String, i64) {
    use axum::http::{HeaderMap, header::COOKIE};
    use axum_extra::extract::cookie::SignedCookieJar;
    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        set_cookie.split(';').next().unwrap().parse().unwrap(),
    );
    let cookies = SignedCookieJar::from_headers(&headers, state.cookie_key.clone());
    serde_json::from_str(cookies.get("Lingarr.Auth").unwrap().value()).unwrap()
}
async fn chunk_until(response: &mut Response, needle: &str) -> String {
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut output = String::new();
        while !output.contains(needle) {
            output.push_str(&String::from_utf8_lossy(
                &response.chunk().await.unwrap().expect("open SSE stream"),
            ));
        }
        output
    })
    .await
    .unwrap()
}

// 02 Cookie: protected routes and the anonymous session probe share sliding renewal.
#[tokio::test]
async fn cookie_renewal_only_after_half_lifetime() {
    let upstream = MockServer::start().await;
    for db in test_databases().await.unwrap() {
        let server = Server::start(&db, "1.0.0", &upstream.uri()).await;
        let signup = server
            .post(
                "/api/auth/signup",
                json!({"username":"user", "password":"abcd"}),
            )
            .await;
        assert_eq!(signup.status(), 200);
        let initial = signup.headers()["set-cookie"].to_str().unwrap();
        let (id, username, _) = session_principal(&server.state, initial);
        server
            .state
            .settings
            .set_many(
                &[
                    ("onboarding_completed".into(), "true".into()),
                    ("auth_enabled".into(), "true".into()),
                ]
                .into(),
            )
            .await
            .unwrap();
        let requests = client();
        for (route, status) in [
            ("/api/setting/theme", 200),
            ("/api/auth/authenticated", 200),
            ("/api/setting/no_such_key", 400),
        ] {
            let fresh = server.get(route).await;
            assert_eq!(fresh.status(), status);
            assert!(!fresh.headers().contains_key("set-cookie"), "{route}");
            for age_days in [3, 4] {
                let before = chrono::Utc::now().timestamp();
                let old = signed_session(&server.state, id, &username, before - age_days * 86400);
                let response = requests
                    .get(format!("{}{route}", server.url))
                    .header("Cookie", &old)
                    .header("X-Forwarded-Proto", "https")
                    .send()
                    .await
                    .unwrap();
                assert_eq!(response.status(), status);
                if age_days == 3 {
                    assert!(!response.headers().contains_key("set-cookie"), "{route}");
                    continue;
                }
                assert_eq!(response.headers().get_all("set-cookie").iter().count(), 1);
                let renewed = response.headers()["set-cookie"].to_str().unwrap();
                for attribute in [
                    "HttpOnly",
                    "SameSite=Lax",
                    "Secure",
                    "Path=/",
                    "Max-Age=604800",
                ] {
                    assert!(renewed.contains(attribute), "{renewed}");
                }
                let (renewed_id, renewed_name, expiry) = session_principal(&server.state, renewed);
                assert_eq!((renewed_id, renewed_name), (id, username.clone()));
                assert!(expiry >= before + 604800);
                assert!(expiry <= chrono::Utc::now().timestamp() + 604800);
                // The renewed signed value starts another seven-day window.
                let next = requests
                    .get(format!("{}{route}", server.url))
                    .header("Cookie", renewed.split(';').next().unwrap())
                    .send()
                    .await
                    .unwrap();
                assert_eq!(next.status(), status);
                assert!(!next.headers().contains_key("set-cookie"));
            }
        }
        // Sign-in always sets a cookie even when the request already has a fresh one.
        let login = server
            .post(
                "/api/auth/login",
                json!({"username":"user", "password":"abcd"}),
            )
            .await;
        assert_eq!(login.status(), 200);
        assert!(login.headers().contains_key("set-cookie"));
        // Logout's deletion wins for both fresh and renewal-eligible cookies.
        for age_days in [0, 4] {
            let cookie = signed_session(
                &server.state,
                id,
                &username,
                chrono::Utc::now().timestamp() - age_days * 86400,
            );
            let logout = requests
                .post(format!("{}/api/auth/logout", server.url))
                .header("Cookie", cookie)
                .send()
                .await
                .unwrap();
            assert_eq!(logout.status(), 200);
            assert_eq!(logout.headers().get_all("set-cookie").iter().count(), 1);
            assert!(
                logout.headers()["set-cookie"]
                    .to_str()
                    .unwrap()
                    .contains("Max-Age=0")
            );
        }
        server.stop().await;
        db.close().await.unwrap();
    }
}

// 09 Q45: deleting a user revokes its signed cookie and clears it on every auth 401.
#[tokio::test]
async fn deleted_user_cookie_is_rejected_and_cleared() {
    let upstream = MockServer::start().await;
    for db in test_databases().await.unwrap() {
        let server = Server::start(&db, "1.0.0", &upstream.uri()).await;
        let signup = server
            .post(
                "/api/auth/signup",
                json!({"username":"deleted", "password":"abcd"}),
            )
            .await;
        assert_eq!(signup.status(), 200);
        let (id, username, _) = session_principal(
            &server.state,
            signup.headers()["set-cookie"].to_str().unwrap(),
        );
        assert_eq!(
            server
                .post(
                    "/api/auth/signup",
                    json!({"username":"remaining", "password":"abcd"}),
                )
                .await
                .status(),
            200
        );
        server
            .state
            .settings
            .set_many(
                &[
                    ("onboarding_completed".into(), "true".into()),
                    ("auth_enabled".into(), "true".into()),
                ]
                .into(),
            )
            .await
            .unwrap();
        assert_eq!(
            server
                .request(
                    &server.client,
                    Method::DELETE,
                    &format!("/api/auth/users/{id}"),
                    json!(null),
                )
                .await
                .status(),
            200
        );
        let requests = client();
        for age_days in [0, 4] {
            let cookie = signed_session(
                &server.state,
                id,
                &username,
                chrono::Utc::now().timestamp() - age_days * 86400,
            );
            for (method, route) in [
                (Method::GET, "/api/setting/theme"),
                (Method::GET, "/api/auth/authenticated"),
                (Method::POST, "/api/auth/logout"),
            ] {
                let response = requests
                    .request(method, format!("{}{route}", server.url))
                    .header("Cookie", &cookie)
                    .send()
                    .await
                    .unwrap();
                assert_eq!(response.status(), 401, "{route}");
                assert_eq!(response.headers().get_all("set-cookie").iter().count(), 1);
                let cleared = response.headers()["set-cookie"].to_str().unwrap();
                assert!(cleared.starts_with("Lingarr.Auth="), "{cleared}");
                assert!(cleared.contains("Max-Age=0"), "{cleared}");
                assert!(cleared.contains("Path=/"), "{cleared}");
                let expected = if route == "/api/auth/authenticated" {
                    json!({"authenticated":false,"requiresOnboarding":false})
                } else {
                    json!({"message":"Authentication required","authenticated":false})
                };
                assert_eq!(body(response, 401).await, expected);
            }
        }
        server.stop().await;
        db.close().await.unwrap();
    }
}

// 08 §Authentication: the missing-user dummy hash is well-formed, so login runs
// the full PBKDF2 for unknown usernames too.
#[test]
fn dummy_hash_runs_pbkdf2() {
    use base64::{Engine, prelude::BASE64_STANDARD};
    let (salt, hash) = auth::DUMMY_HASH.split_once(':').unwrap();
    assert_eq!(BASE64_STANDARD.decode(salt).unwrap().len(), 16);
    assert_eq!(BASE64_STANDARD.decode(hash).unwrap().len(), 32);
    for password in ["", "password", "abcd"] {
        assert!(!auth::verify(password, auth::DUMMY_HASH));
    }
}

// 02 §Authorization model, §Auth; 08 §Authentication; 09 Q1, Q2, Q12, Q44.
#[tokio::test]
async fn authorization_and_all_auth_routes() {
    let upstream = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version":"1.0.0"})))
        .mount(&upstream)
        .await;
    for db in test_databases().await.unwrap() {
        let server = Server::start(&db, "1.0.0", &upstream.uri()).await;
        let anonymous = client();
        assert_eq!(
            body(server.get("/api/setting/theme").await, 403).await,
            json!({"message":"Onboarding required", "onboardingRequired":true})
        );
        assert_eq!(
            body(server.get("/api/auth/authenticated").await, 200).await,
            json!({"authenticated":false,"requiresOnboarding":true})
        );
        assert_eq!(
            body(server.get("/api/auth/users/any").await, 200).await,
            false
        );
        assert_eq!(server.get("/api/health").await.status(), 200);
        assert_eq!(server.get("/api/version").await.status(), 200);
        assert_eq!(
            body(
                server
                    .post("/api/auth/login", json!({"username":"", "password":""}))
                    .await,
                400
            )
            .await["message"],
            "Username and password are required"
        );
        for (username, password, expected) in [
            ("x", "abcd", "Username must be at least 2 characters long"),
            ("user", "abc", "Password must be at least 4 characters long"),
        ] {
            assert_eq!(
                body(
                    server
                        .post(
                            "/api/auth/signup",
                            json!({"username":username,"password":password})
                        )
                        .await,
                    400
                )
                .await["message"],
                expected
            );
        }
        assert_eq!(
            server
                .post(
                    "/api/auth/signup",
                    json!({"USERNAME":"user", "password":"abcd"})
                )
                .await
                .status(),
            400
        );
        let signup = server
            .post(
                "/api/auth/signup",
                json!({"Username":"user", "Password":"abcd"}),
            )
            .await;
        assert_eq!(signup.status(), 200);
        let cookie = signup.headers()["set-cookie"].to_str().unwrap().to_owned();
        assert!(
            cookie.contains("Lingarr.Auth=")
                && cookie.contains("HttpOnly")
                && cookie.contains("SameSite=Lax")
                && cookie.contains("Max-Age=604800")
        );
        assert!(!cookie.contains("Secure"));
        assert_eq!(
            body(
                server
                    .post(
                        "/api/auth/login",
                        json!({"username":"missing","password":"abcd"})
                    )
                    .await,
                401
            )
            .await["message"],
            "Invalid username or password"
        );
        // Anonymous pre-onboarding routes are exempt from the cross-site check.
        let generated = body(
            anonymous
                .post(format!("{}/api/auth/apikey/generate", server.url))
                .header("Sec-Fetch-Site", "cross-site")
                .send()
                .await
                .unwrap(),
            200,
        )
        .await;
        let api_key = generated["apiKey"].as_str().unwrap();
        assert_eq!(api_key.len(), 43);
        assert!(
            api_key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert!(
            server
                .state
                .settings
                .get("api_key")
                .await
                .unwrap()
                .unwrap()
                .starts_with("v1:")
        );
        assert_eq!(
            server
                .request(
                    &anonymous,
                    Method::POST,
                    "/api/auth/onboarding",
                    json!({"enableUserAuth":"true", "ignored":"x"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            body(
                server
                    .request(&anonymous, Method::GET, "/api/setting/theme", json!(null))
                    .await,
                401
            )
            .await,
            json!({"message":"Authentication required", "authenticated":false})
        );
        for route in [
            "/api/auth/signup",
            "/api/auth/onboarding",
            "/api/auth/apikey/generate",
        ] {
            assert_eq!(
                server
                    .request(&anonymous, Method::POST, route, json!({}))
                    .await
                    .status(),
                401
            );
        }
        assert_eq!(
            body(
                server
                    .request(
                        &anonymous,
                        Method::GET,
                        "/api/auth/authenticated",
                        json!(null)
                    )
                    .await,
                401
            )
            .await,
            json!({"authenticated":false,"requiresOnboarding":false})
        );
        for key in ["", "wrong"] {
            assert_eq!(
                anonymous
                    .get(format!("{}/api/setting/theme", server.url))
                    .header("X-Api-Key", key)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                401
            );
        }
        assert_eq!(
            anonymous
                .get(format!("{}/api/setting/theme", server.url))
                .header("X-Api-Key", api_key)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            body(server.get("/api/auth/authenticated").await, 200).await["authType"],
            "Cookie"
        );
        let users = body(server.get("/api/auth/users").await, 200).await;
        let id = users[0]["id"].as_i64().unwrap();
        assert!(users[0].get("passwordHash").is_none());
        assert_eq!(
            server
                .request(
                    &server.client,
                    Method::DELETE,
                    &format!("/api/auth/users/{id}"),
                    json!(null)
                )
                .await
                .status(),
            400
        );
        for (payload, expected) in [
            (
                json!({"username":"x"}),
                "Username must be at least 2 characters long",
            ),
            (
                json!({"password":"abc"}),
                "Password must be at least 4 characters long",
            ),
        ] {
            assert_eq!(
                body(
                    server
                        .request(
                            &server.client,
                            Method::PUT,
                            &format!("/api/auth/users/{id}"),
                            payload
                        )
                        .await,
                    400
                )
                .await["message"],
                expected
            );
        }
        assert_eq!(
            server
                .post(
                    "/api/auth/signup",
                    json!({"username":"other", "password":"abcd"})
                )
                .await
                .status(),
            200
        );
        assert_eq!(
            body(
                server
                    .request(
                        &server.client,
                        Method::PUT,
                        &format!("/api/auth/users/{id}"),
                        json!({"username":"other"})
                    )
                    .await,
                400
            )
            .await["message"],
            "Username already exists"
        );
        assert_eq!(
            server
                .request(
                    &server.client,
                    Method::PUT,
                    &format!("/api/auth/users/{id}"),
                    json!({"username":"renamed", "password":"edited"})
                )
                .await
                .status(),
            200
        );
        for method in [Method::PUT, Method::DELETE] {
            assert_eq!(
                body(
                    server
                        .request(&server.client, method, "/api/auth/users/999999", json!({}))
                        .await,
                    404
                )
                .await["message"],
                "User not found"
            );
        }
        assert_eq!(
            server
                .request(
                    &server.client,
                    Method::DELETE,
                    &format!("/api/auth/users/{id}"),
                    json!(null)
                )
                .await
                .status(),
            200
        );
        // Create another user, edit its password, then log in with the edited PBKDF2 hash (Q1).
        let users = body(server.get("/api/auth/users").await, 200).await;
        let other = users[0]["id"].as_i64().unwrap();
        assert_eq!(
            server
                .request(
                    &server.client,
                    Method::PUT,
                    &format!("/api/auth/users/{other}"),
                    json!({"password":"edited"})
                )
                .await
                .status(),
            200
        );
        assert_eq!(
            server.post("/api/auth/logout", json!(null)).await.status(),
            200
        );
        assert_eq!(server.get("/api/setting/theme").await.status(), 401);
        assert_eq!(
            body(
                server
                    .post(
                        "/api/auth/login",
                        json!({"username":"other","password":"wrong"})
                    )
                    .await,
                401
            )
            .await["message"],
            "Invalid username or password"
        );
        let login = server
            .post(
                "/api/auth/login",
                json!({"username":"other","password":"edited"}),
            )
            .await;
        assert_eq!(login.status(), 200);
        assert!(login.headers().contains_key("set-cookie"));
        assert_eq!(server.get("/api/setting/theme").await.status(), 200);
        // Cross-site cookie requests that change state are rejected.
        for (headers, status) in [
            (vec![("Sec-Fetch-Site", "cross-site")], 403),
            (vec![("Sec-Fetch-Site", "same-site")], 403),
            (vec![("Origin", "http://evil.example")], 403),
            (vec![("Origin", "null")], 403),
            (vec![("Sec-Fetch-Site", "same-origin")], 200),
            (vec![("Sec-Fetch-Site", "none")], 200),
            (vec![("Origin", server.url.as_str())], 200),
            (
                vec![
                    ("Origin", "https://lingarr.example"),
                    ("X-Forwarded-Host", "lingarr.example"),
                ],
                200,
            ),
            // Sec-Fetch-Site wins over a matching Origin.
            (
                vec![
                    ("Sec-Fetch-Site", "cross-site"),
                    ("Origin", server.url.as_str()),
                ],
                403,
            ),
            (vec![], 200),
        ] {
            let mut request = server
                .client
                .post(format!("{}/api/setting", server.url))
                .json(&json!({"key":"theme","value":"csrf"}));
            for (name, value) in &headers {
                request = request.header(*name, *value);
            }
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), status, "{headers:?}");
            if status == 403 {
                assert_eq!(
                    response.json::<Value>().await.unwrap(),
                    json!({"message":"Cross-site request rejected"})
                );
            }
        }
        // Safe methods are not checked.
        assert_eq!(
            server
                .client
                .get(format!("{}/api/setting/theme", server.url))
                .header("Sec-Fetch-Site", "cross-site")
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        // A cross-site logout does not end the session.
        assert_eq!(
            server
                .client
                .post(format!("{}/api/auth/logout", server.url))
                .header("Sec-Fetch-Site", "cross-site")
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(server.get("/api/setting/theme").await.status(), 200);
        // API-key requests are exempt.
        assert_eq!(
            anonymous
                .post(format!("{}/api/setting", server.url))
                .header("X-Api-Key", api_key)
                .header("Sec-Fetch-Site", "cross-site")
                .json(&json!({"key":"theme","value":"api"}))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        server.settle().await;
        assert!(
            body(server.get("/api/auth/users").await, 200).await[0]
                .get("lastLoginAt")
                .is_some()
        );
        // Cookie integrity and persisted-key derivation survive reconstruction.
        assert_eq!(
            auth::cookie_key(&server.state.config.encryption_keys)
                .await
                .unwrap()
                .master(),
            server.state.cookie_key.master()
        );
        assert_eq!(
            anonymous
                .get(format!("{}/api/setting/theme", server.url))
                .header("Cookie", "Lingarr.Auth=forged")
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
        // Validate expiry server-side even when a client sends an expired cookie.
        use axum::response::IntoResponse;
        use axum_extra::extract::cookie::{Cookie, SignedCookieJar};
        let expired = SignedCookieJar::new(server.state.cookie_key.clone())
            .add(Cookie::new(
                "Lingarr.Auth",
                serde_json::to_string(&(other, "other", chrono::Utc::now().timestamp() - 1))
                    .unwrap(),
            ))
            .into_response();
        let expired = expired.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        assert_eq!(
            anonymous
                .get(format!("{}/api/setting/theme", server.url))
                .header("Cookie", expired)
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
        // 02 Cookie: a fresh session is not renewed on every protected request.
        let fresh = server.get("/api/setting/theme").await;
        assert_eq!(fresh.status(), 200);
        assert!(!fresh.headers().contains_key("set-cookie"));
        // A fresh AppState derived from the same key accepts the existing jar.
        let restarted = AppState::new(
            (*server.state.config).clone(),
            db.db().clone(),
            server.state.settings.clone(),
        )
        .await
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let restart_url = format!(
            "http://{}/api/setting/theme",
            listener.local_addr().unwrap()
        );
        let restart_task = tokio::spawn(async move {
            axum::serve(listener, app::router(restarted)).await.unwrap();
        });
        assert_eq!(
            server
                .client
                .get(restart_url)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        restart_task.abort();
        let _ = restart_task.await;
        server
            .state
            .settings
            .set_encrypted("api_key", "")
            .await
            .unwrap();
        assert_eq!(
            anonymous
                .get(format!("{}/api/setting/theme", server.url))
                .header("X-Api-Key", api_key)
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
        // Only literal false disables authentication (Q12).
        server
            .state
            .settings
            .set("auth_enabled", "False")
            .await
            .unwrap();
        assert_eq!(
            server
                .request(&anonymous, Method::GET, "/api/setting/theme", json!(null))
                .await
                .status(),
            401
        );
        server
            .state
            .settings
            .set("auth_enabled", "false")
            .await
            .unwrap();
        assert_eq!(
            server
                .request(&anonymous, Method::GET, "/api/setting/theme", json!(null))
                .await
                .status(),
            200
        );
        assert_eq!(
            body(
                server
                    .request(
                        &anonymous,
                        Method::GET,
                        "/api/auth/authenticated",
                        json!(null)
                    )
                    .await,
                200
            )
            .await["authType"],
            "disabled"
        );
        let secure = anonymous
            .post(format!("{}/api/auth/signup", server.url))
            .header("x-forwarded-proto", "https")
            .json(&json!({"username":"secure","password":"abcd"}))
            .send()
            .await
            .unwrap();
        assert_eq!(secure.status(), 200);
        assert!(
            secure.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .contains("Secure")
        );
        // Inject an unexpected database failure after the route's validation.
        use sea_orm::ConnectionTrait;
        db.db()
            .execute_unprepared("DROP TABLE users")
            .await
            .unwrap();
        assert_eq!(
            body(
                server
                    .post(
                        "/api/auth/signup",
                        json!({"username":"failure","password":"abcd"})
                    )
                    .await,
                500
            )
            .await["message"],
            "An error occurred during signup"
        );
        server.stop().await;
        db.close().await.unwrap();
    }
}

// 02 §Settings; 03 §setting-updates; 04 §Setting reactions; 09 Q9/Q13/Q34/Q37.
#[tokio::test]
async fn settings_atomic_validation_encryption_and_reactions() {
    use lingarr_db::entities::{episodes, movies, seasons, shows};
    use sea_orm::{ActiveModelTrait, EntityTrait, Set};
    let upstream = MockServer::start().await;
    for db in test_databases().await.unwrap() {
        let server = Server::start(&db, "1.0.0", &upstream.uri()).await;
        server.open().await;
        let mut events = server.state.events.subscribe();
        assert_eq!(
            server.get("/api/setting/theme").await.text().await.unwrap(),
            "lingarr"
        );
        assert_eq!(
            body(server.get("/api/setting/unknown").await, 400).await["message"],
            "Setting not found"
        );
        assert_eq!(
            body(
                server
                    .post("/api/setting/multiple/get", json!(["theme", "unknown"]))
                    .await,
                200
            )
            .await,
            json!({"theme":"lingarr"})
        );
        assert_eq!(
            server
                .post(
                    "/api/setting/multiple/set",
                    json!({"theme":"changed","unknown":"x"})
                )
                .await
                .status(),
            400
        );
        assert_eq!(
            server.get("/api/setting/theme").await.text().await.unwrap(),
            "lingarr"
        );
        assert_eq!(
            server
                .post("/api/setting", json!({"key":"theme","value":"dark"}))
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            events.recv().await.unwrap(),
            Event::SettingUpdate(SettingUpdate {
                key: "theme".into(),
                value: "dark".into()
            })
        );
        assert_eq!(
            server
                .post("/api/setting", json!({"key":"theme","value":"dark"}))
                .await
                .status(),
            200
        );
        server.settle().await;
        assert!(events.try_recv().is_err());
        assert_eq!(
            server
                .post(
                    "/api/setting/encrypted",
                    json!({"Key":"openai_api_key","Value":"secret"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        // 03 §setting-updates: encrypted keys never produce an event.
        assert!(events.try_recv().is_err());
        assert_eq!(
            body(
                server
                    .post(
                        "/api/setting/multiple/encrypted/get",
                        json!(["openai_api_key", "unknown"])
                    )
                    .await,
                200
            )
            .await,
            json!({"openai_api_key":"secret"})
        );
        assert!(
            body(
                server
                    .post("/api/setting/multiple/get", json!(["openai_api_key"]))
                    .await,
                200
            )
            .await["openai_api_key"]
                .as_str()
                .unwrap()
                .starts_with("v1:")
        );
        assert_eq!(
            server
                .post(
                    "/api/setting/encrypted",
                    json!({"key":"openai_api_key","value":"secret"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert!(events.try_recv().is_err());
        for targets in ["[]", r#"[{"code":"fr"},{"code":"de"}]"#] {
            assert_eq!(server.post("/api/setting/multiple/set", json!({"theme":"must not write","remove_language_tag":"true","target_languages":targets})).await.status(), 400);
            assert_eq!(
                server.get("/api/setting/theme").await.text().await.unwrap(),
                "dark"
            );
        }
        assert_eq!(
            server
                .post(
                    "/api/setting/multiple/set",
                    json!({"remove_language_tag":"true","target_languages":"[{\"code\":\"fr\"}]"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(server.post("/api/setting", json!({"key":"target_languages","value":"[{\"code\":\"fr\"},{\"code\":\"de\"}]"})).await.status(), 400);
        for (url, key, completed, kind) in [
            (
                "radarr_url",
                "radarr_api_key",
                "radarr_settings_completed",
                JobKind::SyncMovie,
            ),
            (
                "sonarr_url",
                "sonarr_api_key",
                "sonarr_settings_completed",
                JobKind::SyncShow,
            ),
        ] {
            assert_eq!(
                server
                    .post(
                        "/api/setting/encrypted",
                        json!({"key":key,"value":"credential"})
                    )
                    .await
                    .status(),
                200
            );
            server.settle().await;
            assert!(!server.state.settings.get_bool(completed).await.unwrap());
            assert_eq!(server.post("/api/setting/multiple/set", json!({url:"http://integration", key:Encryptor::new(&server.state.config.encryption_keys).unwrap().encrypt("updated credential").unwrap()})).await.status(), 200);
            server.settle().await;
            assert!(server.state.settings.get_bool(completed).await.unwrap());
            let jobs = server.queue.enqueued();
            let job = &jobs
                .iter()
                .find(|(_, j)| j.job_type == kind.name())
                .unwrap()
                .1;
            assert!((job.run_at.unwrap() - chrono::Utc::now()).num_seconds() >= 55);
            assert_eq!(
                server
                    .post("/api/setting", json!({"key":url,"value":"http://updated"}))
                    .await
                    .status(),
                200
            );
            server.settle().await;
            assert_eq!(
                server
                    .queue
                    .enqueued()
                    .iter()
                    .filter(|(_, j)| j.job_type == kind.name())
                    .count(),
                1
            );
        }
        assert_eq!(server.post("/api/setting/multiple/set", json!({"automation_enabled":"true","translation_schedule":"*/5 * * * *","max_translations_per_run":"5"})).await.status(), 200);
        server.settle().await;
        assert_eq!(
            server.queue.recurring()[JobKind::AutomatedTranslation.name()].cron,
            "*/5 * * * *"
        );
        assert_eq!(
            server.state.jobs.list_recurring().await.unwrap()[0].time_zone,
            "UTC"
        );
        assert_eq!(
            server
                .post(
                    "/api/setting",
                    json!({"key":"automation_enabled","value":"false"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert!(server.queue.recurring().is_empty());
        assert_eq!(
            server
                .post(
                    "/api/setting/multiple/set",
                    json!({"movie_schedule":"1 * * * *","show_schedule":"2 * * * *"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            server.queue.recurring()[JobKind::SyncMovie.name()].cron,
            "1 * * * *"
        );
        assert_eq!(
            server.queue.recurring()[JobKind::SyncShow.name()].cron,
            "2 * * * *"
        );
        // 04: a group with an empty key does not run (no empty cron registered).
        assert_eq!(
            server
                .post("/api/setting", json!({"key":"movie_schedule","value":""}))
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            server.queue.recurring()[JobKind::SyncMovie.name()].cron,
            "1 * * * *"
        );
        assert_eq!(
            server.queue.recurring()[JobKind::SyncShow.name()].cron,
            "2 * * * *"
        );
        let movie = movies::ActiveModel {
            radarr_id: Set(1),
            title: Set("Movie".into()),
            media_hash: Set(Some("hash".into())),
            include_in_translation: Set(true),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let show = shows::ActiveModel {
            sonarr_id: Set(1),
            title: Set("Show".into()),
            path: Set("/tv".into()),
            include_in_translation: Set(true),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let season = seasons::ActiveModel {
            show_id: Set(show.id),
            season_number: Set(1),
            include_in_translation: Set(true),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let episode = episodes::ActiveModel {
            sonarr_id: Set(1),
            season_id: Set(season.id),
            episode_number: Set(1),
            title: Set("Episode".into()),
            media_hash: Set(Some("hash".into())),
            include_in_translation: Set(true),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        assert_eq!(
            server
                .post(
                    "/api/setting",
                    json!({"key":"source_languages","value":"[{\"code\":\"en\"}]"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            movies::Entity::find_by_id(movie.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .media_hash,
            None
        );
        assert_eq!(
            episodes::Entity::find_by_id(episode.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .media_hash,
            None
        );
        // 04: clearing source_languages is an empty group and keeps the hashes.
        movies::ActiveModel {
            id: Set(movie.id),
            media_hash: Set(Some("hash".into())),
            ..Default::default()
        }
        .update(db.db())
        .await
        .unwrap();
        assert_eq!(
            server
                .post("/api/setting", json!({"key":"source_languages","value":""}))
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            movies::Entity::find_by_id(movie.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .media_hash
                .as_deref(),
            Some("hash")
        );
        for (key, value) in [
            ("ai_context_prompt_enabled", "true"),
            ("use_batch_translation", "true"),
        ] {
            assert_eq!(
                server
                    .post("/api/setting", json!({"key":key,"value":value}))
                    .await
                    .status(),
                200
            );
            server.settle().await;
        }
        assert!(
            !server
                .state
                .settings
                .get_bool("ai_context_prompt_enabled")
                .await
                .unwrap()
        );
        assert_eq!(
            server
                .post(
                    "/api/setting",
                    json!({"key":"service_type","value":"anthropic"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert!(
            server
                .state
                .settings
                .get_bool("use_batch_translation")
                .await
                .unwrap()
        );
        assert_eq!(
            server
                .post(
                    "/api/setting",
                    json!({"key":"service_type","value":"deepseek"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert!(
            !server
                .state
                .settings
                .get_bool("use_batch_translation")
                .await
                .unwrap()
        );
        // Same primary with a changed fallback leaves batch on (Q9).
        server
            .state
            .settings
            .set("use_batch_translation", "true")
            .await
            .unwrap();
        assert_eq!(
            server
                .post(
                    "/api/setting",
                    json!({"key":"service_type","value":"[\"deepseek\",\"openai\"]"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert!(
            server
                .state
                .settings
                .get_bool("use_batch_translation")
                .await
                .unwrap()
        );
        assert_eq!(
            server
                .post(
                    "/api/setting",
                    json!({"key":"service_type","value":"[\"deepl\",\"gemini\"]"})
                )
                .await
                .status(),
            200
        );
        server.settle().await;
        assert_eq!(
            server
                .state
                .settings
                .get("service_type")
                .await
                .unwrap()
                .unwrap(),
            "[\"gemini\"]"
        );
        let published: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        assert!(published.contains(&Event::SettingUpdate(SettingUpdate {
            key: "radarr_settings_completed".into(),
            value: "true".into()
        })));
        // Derived writes publish too (Q9 / batch → context prompt off).
        assert!(published.contains(&Event::SettingUpdate(SettingUpdate {
            key: "ai_context_prompt_enabled".into(),
            value: "false".into()
        })));
        // radarr_api_key was written through multiple/set: still no secret event.
        assert!(!published.iter().any(
            |e| matches!(e, Event::SettingUpdate(u) if lingarr_core::settings::is_encrypted_key(&u.key))
        ));
        server.stop().await;
        db.close().await.unwrap();
    }
}

// 02 §Mapping, §Directory, §Request templates, §Version.
#[tokio::test]
async fn mappings_directory_templates_version() {
    let upstream = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/latest"))
        .and(header("User-Agent", "Lingarr/1.2.3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version":"v1.3.0"})))
        .expect(1..=2)
        .mount(&upstream)
        .await;
    for db in test_databases().await.unwrap() {
        let server = Server::start(&db, "1.2.3+build", &format!("{}/latest", upstream.uri())).await;
        server.open().await;
        let mappings = json!([{"sourcePath":"/movies","destinationPath":"/media","mediaType":0},{"SourcePath":"/tv","DestinationPath":"/shows","MediaType":"Show"}]);
        assert_eq!(
            server.post("/api/mapping/set", mappings).await.status(),
            200
        );
        let listed = body(server.get("/api/mapping/get").await, 200).await;
        assert_eq!(listed.as_array().unwrap().len(), 2);
        assert_eq!(listed[0]["mediaType"], "Movie");
        assert_eq!(
            server
                .post(
                    "/api/mapping/set",
                    json!([{"sourcePath":"/new","destinationPath":"/dest","mediaType":"Movie"}])
                )
                .await
                .status(),
            200
        );
        assert_eq!(
            body(server.get("/api/mapping/get").await, 200)
                .await
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            server.post("/api/mapping/set", json!([])).await.status(),
            200
        );
        assert_eq!(
            body(server.get("/api/mapping/get").await, 200).await,
            json!([])
        );
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("z")).unwrap();
        std::fs::create_dir(temp.path().join("a")).unwrap();
        std::fs::write(temp.path().join("file"), "x").unwrap();
        // A symlinked directory is listed; a dangling link is skipped, not an error.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(temp.path().join("z"), temp.path().join("m")).unwrap();
            std::os::unix::fs::symlink(temp.path().join("gone"), temp.path().join("dangling"))
                .unwrap();
        }
        let expected: &[&str] = if cfg!(unix) {
            &["a", "m", "z"]
        } else {
            &["a", "z"]
        };
        let mut directory_url =
            reqwest::Url::parse(&format!("{}/api/directory/get", server.url)).unwrap();
        directory_url
            .query_pairs_mut()
            .append_pair("path", temp.path().to_str().unwrap());
        let listing = server.client.get(directory_url).send().await.unwrap();
        let listing = body(listing, 200).await;
        assert_eq!(
            listing
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            listing[0]["fullPath"],
            temp.path().join("a").to_str().unwrap()
        );
        assert_eq!(
            body(
                server
                    .get("/api/directory/get?path=/missing-lingarr-directory")
                    .await,
                404
            )
            .await["message"],
            "Directory not found: /missing-lingarr-directory"
        );
        assert_eq!(
            body(server.get("/api/requesttemplate/defaults").await, 200).await,
            serde_json::to_value(lingarr_providers::templates::default_templates()).unwrap()
        );
        for _ in 0..2 {
            assert_eq!(
                body(server.get("/api/version").await, 200).await,
                json!({"newVersion":true,"isDevelopment":false,"currentVersion":"1.2.3","latestVersion":"v1.3.0"})
            );
        }
        server.stop().await;
        db.close().await.unwrap();
    }
    // test_databases always includes SQLite, and optionally Postgres.
    assert!(upstream.received_requests().await.unwrap().len() <= 2);
}

// 02 §Version: development versions and failed/malformed upstream responses.
#[tokio::test]
async fn version_development_and_failure() {
    for (current, response, latest, development) in [
        (
            "0.0.0-dev",
            ResponseTemplate::new(200).set_body_json(json!({"version":"9.0.0"})),
            "9.0.0",
            true,
        ),
        ("1.2.3", ResponseTemplate::new(503), "1.2.3", false),
        (
            "1.2.3",
            ResponseTemplate::new(200).set_body_string("invalid"),
            "1.2.3",
            false,
        ),
    ] {
        let upstream = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(response)
            .mount(&upstream)
            .await;
        for db in test_databases().await.unwrap() {
            let server = Server::start(&db, current, &upstream.uri()).await;
            let response = body(server.get("/api/version").await, 200).await;
            assert_eq!(response["latestVersion"], latest);
            assert_eq!(response["isDevelopment"], development);
            assert_eq!(response["newVersion"], false);
            server.stop().await;
            db.close().await.unwrap();
        }
    }
}

// 03 §Event stream endpoint; 02 §Logs; 08 §Logging.
#[tokio::test]
async fn sse_topics_heartbeat_and_log_replay() {
    let upstream = MockServer::start().await;
    for db in test_databases().await.unwrap() {
        let server = Server::start(&db, "1.0.0", &upstream.uri()).await;
        for path in ["/api/events", "/api/logs/stream"] {
            assert_eq!(server.get(path).await.status(), 403);
        }
        server
            .state
            .settings
            .set("onboarding_completed", "true")
            .await
            .unwrap();
        server
            .state
            .settings
            .set("auth_enabled", "true")
            .await
            .unwrap();
        for path in ["/api/events", "/api/logs/stream"] {
            assert_eq!(server.get(path).await.status(), 401);
        }
        server.open().await;
        let mut response = server.get("/api/events?topics=setting-updates").await;
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        assert_eq!(response.headers()["cache-control"], "no-cache");
        assert!(
            chunk_until(&mut response, "retry: 5000\n\n")
                .await
                .contains("retry: 5000\n\n")
        );
        server
            .state
            .events
            .publish(Event::JobStateUpdated(JobStateUpdated {
                job_id: "SyncMovieJob".into(),
                state: lingarr_types::enums::JobState::Succeeded,
            }));
        server
            .state
            .events
            .publish(Event::SettingUpdate(SettingUpdate {
                key: "theme".into(),
                value: "dark".into(),
            }));
        let frame = chunk_until(&mut response, "\n\n").await;
        // A heartbeat can win the race; collect through the named event.
        let frame = if frame.contains("SettingUpdate") {
            frame
        } else {
            format!(
                "{}{}",
                frame,
                chunk_until(&mut response, "event: SettingUpdate").await
            )
        };
        assert!(
            frame
                .contains("event: SettingUpdate\ndata: {\"key\":\"theme\",\"value\":\"dark\"}\n\n")
        );
        assert!(!frame.contains("JobStateUpdated"));
        assert!(
            chunk_until(&mut response, ": ping\n\n")
                .await
                .contains(": ping\n\n")
        );
        drop(response);
        let mut all = server.get("/api/events").await;
        chunk_until(&mut all, "retry: 5000").await;
        server
            .state
            .events
            .publish(Event::JobStateUpdated(JobStateUpdated {
                job_id: "SyncMovieJob".into(),
                state: lingarr_types::enums::JobState::Succeeded,
            }));
        let frame = chunk_until(&mut all, "event: JobStateUpdated").await;
        assert!(frame.contains("data: {\"jobId\":\"SyncMovieJob\",\"state\":\"Succeeded\"}"));
        // Without yielding, exceed the bounded receiver on this current-thread runtime.
        for _ in 0..2048 {
            server
                .state
                .events
                .publish(Event::SettingUpdate(SettingUpdate {
                    key: "x".into(),
                    value: "y".into(),
                }));
        }
        assert!(
            tokio::time::timeout(Duration::from_secs(2), all.chunk())
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        drop(all);
        let subscriber =
            tracing_subscriber::registry().with(crate::logs::LogLayer(server.state.logs.clone()));
        use tracing_subscriber::layer::SubscriberExt;
        tracing::subscriber::with_default(subscriber, || {
            for n in 0..105 {
                tracing::info!(target:"Lingarr.Test.Category", "|Green|entry {n}|/Green|");
            }
        });
        let mut logs = server.get("/api/logs/stream").await;
        let replay = chunk_until(&mut logs, "entry 104").await;
        let entries: Vec<Value> = replay
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(entries.len(), 100);
        assert_eq!(entries[0]["message"], "|Green|entry 5|/Green|");
        assert_eq!(entries[0]["logLevel"], "Information");
        assert_eq!(entries[0]["category"], "Lingarr.Test.Category");
        assert_eq!(entries[0]["formattedSource"], "Category");
        assert_eq!(entries[0]["formattedTime"].as_str().unwrap().len(), 8);
        assert_eq!(entries[0]["formattedDate"].as_str().unwrap().len(), 10);
        assert!(entries[0]["timestamp"].as_str().is_some());
        let subscriber =
            tracing_subscriber::registry().with(crate::logs::LogLayer(server.state.logs.clone()));
        tracing::subscriber::with_default(
            subscriber,
            || tracing::error!(target:"Lingarr.Test.Category",error="detail","live error"),
        );
        let frame = chunk_until(&mut logs, "live error").await;
        assert!(frame.contains("live error\\nException: detail"));
        drop(logs);
        server.stop().await;
        db.close().await.unwrap();
    }
}
