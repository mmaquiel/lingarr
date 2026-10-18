//! The recorded scenarios, in file order. Each `begin` starts a fixture file; ids used by later
//! requests are taken from earlier live responses.

use anyhow::{Context, Result, bail};
use lingarr_contract::mocks::data;
use lingarr_contract::mocks::openai::MODEL;
use serde_json::{Value, json};

use crate::Env;
use crate::session::{Auth, Session, wait};

const TR: &str = "TranslationRequests";
const JP: &str = "JobProgress";

const USER: &str = "admin";
const PASSWORD: &str = "secret1";
const WRONG_KEY: &str = "wrong-api-key";

pub async fn run(s: &mut Session, env: &Env) -> Result<()> {
    onboarding_auth(s).await?;
    settings(s, env).await?;
    mapping_directory(s, env).await?;
    integrations_media(s, env).await?;
    translation(s, env).await?;
    schedule_webhooks(s).await?;
    system(s).await?;
    Ok(())
}

fn id_of(value: &Value) -> Result<i64> {
    value["id"]
        .as_i64()
        .with_context(|| format!("no id in {value}"))
}

fn find<'a>(items: &'a Value, key: &str, wanted: &str) -> Result<&'a Value> {
    items
        .as_array()
        .and_then(|items| items.iter().find(|item| item[key] == wanted))
        .with_context(|| format!("no item with {key}={wanted} in {items}"))
}

fn tr_status(id: i64, status: &str) -> Value {
    json!({"id": id, "status": status})
}

/// The body the SPA sends to cancel/remove/retry/resume (the request row).
fn request_body(detail: &Value) -> Value {
    json!({
        "id": detail["id"],
        "mediaId": detail["mediaId"],
        "title": detail["title"],
        "sourceLanguage": detail["sourceLanguage"],
        "targetLanguage": detail["targetLanguage"],
        "mediaType": detail["mediaType"],
        "status": detail["status"],
    })
}

async fn onboarding_auth(s: &mut Session) -> Result<()> {
    s.begin(
        "01-onboarding-auth",
        &[
            "02 §Authorization model",
            "02 §Auth",
            "02 §Version",
            "01 G1",
            "01 G2",
            "01 A1",
            "01 A2",
            "01 A3",
            "01 A4",
            "01 A5",
            "01 A6",
            "09 Q1",
            "09 Q2",
        ],
    );
    s.get("/api/version")
        .anon()
        .note("anonymous")
        .expect(200)
        .send()
        .await?;
    s.get("/api/auth/authenticated")
        .anon()
        .note("before onboarding: requiresOnboarding")
        .expect(200)
        .send()
        .await?;
    s.get("/api/auth/users/any")
        .anon()
        .expect(200)
        .send()
        .await?;
    s.get("/api/setting/theme")
        .anon()
        .note("protected route before onboarding → 403")
        .expect(403)
        .send()
        .await?;
    s.get("/api/media/movies")
        .anon()
        .note("protected route before onboarding → 403")
        .expect(403)
        .send()
        .await?;
    s.post("/api/auth/signup")
        .anon()
        .json(json!({"username": "a", "password": PASSWORD}))
        .note("username < 2 → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/auth/signup")
        .anon()
        .json(json!({"username": USER, "password": "123"}))
        .note("password < 4 → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/auth/signup")
        .anon()
        .json(json!({"username": USER, "password": PASSWORD}))
        .note("creates the user and signs in")
        .expect(200)
        .send()
        .await?;
    s.get("/api/auth/users/any")
        .anon()
        .expect(200)
        .send()
        .await?;
    let key = s
        .post("/api/auth/apikey/generate")
        .anon()
        .note("anonymous during onboarding")
        .expect(200)
        .send()
        .await?;
    let key = key["apiKey"].as_str().context("apiKey")?.to_owned();
    s.set_api_key(&key);
    s.post("/api/auth/onboarding")
        .anon()
        .json(json!({"enableUserAuth": "true"}))
        .expect(200)
        .send()
        .await?;
    s.get("/api/auth/authenticated")
        .anon()
        .note("no cookie → 401")
        .expect(401)
        .send()
        .await?;
    s.get("/api/auth/authenticated")
        .note("signup cookie")
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/movies")
        .anon()
        .note("no credentials → 401")
        .expect(401)
        .send()
        .await?;
    s.post("/api/auth/login")
        .anon()
        .json(json!({"username": USER, "password": ""}))
        .note("blank password → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/auth/login")
        .anon()
        .json(json!({"username": USER, "password": "wrong"}))
        .note("wrong password → 401")
        .expect(401)
        .send()
        .await?;
    s.post("/api/auth/login")
        .anon()
        .json(json!({"username": USER, "password": PASSWORD}))
        .expect(200)
        .send()
        .await?;
    let users = s.get("/api/auth/users").expect(200).send().await?;
    let admin_id = id_of(find(&users, "username", USER)?)?;
    s.get("/api/auth/users")
        .auth(Auth::ApiKey)
        .note("X-Api-Key")
        .expect(200)
        .send()
        .await?;
    s.get("/api/auth/users")
        .auth(Auth::Key(WRONG_KEY))
        .note("wrong X-Api-Key → 401")
        .expect(401)
        .send()
        .await?;
    s.put(format!("/api/auth/users/{admin_id}"))
        .json(json!({"username": "x"}))
        .note("username < 2 → 400")
        .expect(400)
        .send()
        .await?;
    s.put("/api/auth/users/9999")
        .json(json!({"username": "nobody"}))
        .note("unknown user → 404")
        .expect(404)
        .send()
        .await?;
    s.post("/api/auth/signup")
        .json(json!({"username": "second", "password": "pass2"}))
        .note("authenticated (allowed by 09 Q2); signs in as the new user")
        .expect(200)
        .send()
        .await?;
    let users = s.get("/api/auth/users").expect(200).send().await?;
    let second_id = id_of(find(&users, "username", "second")?)?;
    s.put(format!("/api/auth/users/{second_id}"))
        .json(json!({"username": USER}))
        .note("duplicate username → 400")
        .expect(400)
        .send()
        .await?;
    s.put(format!("/api/auth/users/{second_id}"))
        .json(json!({"password": "ab"}))
        .note("password < 4 → 400")
        .expect(400)
        .send()
        .await?;
    s.put(format!("/api/auth/users/{second_id}"))
        .json(json!({"username": "second2", "password": "newpass"}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/auth/login")
        .anon()
        .json(json!({"username": "second2", "password": "newpass"}))
        .note("09 Q1: the .NET PUT hashes with a different scheme, so the new password is rejected")
        .send()
        .await?;
    s.delete(format!("/api/auth/users/{second_id}"))
        .expect(200)
        .send()
        .await?;
    s.delete(format!("/api/auth/users/{admin_id}"))
        .note("last user → 400")
        .expect(400)
        .send()
        .await?;
    s.delete("/api/auth/users/9999")
        .note("unknown user → 404")
        .expect(404)
        .send()
        .await?;
    s.post("/api/auth/logout").expect(200).send().await?;
    s.get("/api/auth/authenticated")
        .note("after logout → 401")
        .expect(401)
        .send()
        .await?;
    s.post("/api/auth/logout")
        .note("logout needs credentials → 401")
        .expect(401)
        .send()
        .await?;
    s.post("/api/auth/login")
        .anon()
        .json(json!({"username": USER, "password": PASSWORD}))
        .expect(200)
        .send()
        .await?;
    let key = s
        .post("/api/auth/apikey/generate")
        .note("regenerate (Settings → Authentication)")
        .expect(200)
        .send()
        .await?;
    let key = key["apiKey"].as_str().context("apiKey")?.to_owned();
    s.set_api_key(&key);
    s.get("/api/auth/users")
        .auth(Auth::ApiKey)
        .note("the regenerated key works")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "auth_enabled", "value": "false"}))
        .note("disable auth")
        .expect(200)
        .send()
        .await?;
    s.get("/api/auth/authenticated")
        .anon()
        .note("auth disabled → authType disabled")
        .expect(200)
        .send()
        .await?;
    s.get("/api/setting/theme")
        .anon()
        .note("auth disabled: protected route without credentials → 200")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "auth_enabled", "value": "true"}))
        .note("re-enable auth")
        .expect(200)
        .send()
        .await?;
    s.get("/api/setting/theme")
        .anon()
        .note("auth enabled again → 401")
        .expect(401)
        .send()
        .await?;
    s.post("/api/auth/signup")
        .anon()
        .json(json!({"username": "stray", "password": "stray1"}))
        .note("anonymous after onboarding (09 Q2: .NET-only); nothing later depends on it")
        .expect(200)
        .send()
        .await?;
    s.post("/api/auth/login")
        .anon()
        .json(json!({"username": USER, "password": PASSWORD}))
        .note("back to the admin session whatever the signup did")
        .expect(200)
        .send()
        .await?;
    Ok(())
}

/// Keys the SPA loads on start (`MainLayout`: `SETTINGS` / `ENCRYPTED_SETTINGS`), abridged to
/// the ones the scenarios touch plus a few defaults.
const SETTING_KEYS: &[&str] = &[
    "radarr_url",
    "sonarr_url",
    "radarr_settings_completed",
    "sonarr_settings_completed",
    "service_type",
    "source_languages",
    "target_languages",
    "theme",
    "movie_schedule",
    "show_schedule",
    "automation_enabled",
    "use_batch_translation",
    "remove_language_tag",
    "ai_prompt",
    "local_ai_endpoint",
    "local_ai_model",
    "onboarding_completed",
    "auth_enabled",
];
const ENCRYPTED_KEYS: &[&str] = &[
    "radarr_api_key",
    "sonarr_api_key",
    "local_ai_api_key",
    "api_key",
];

async fn settings(s: &mut Session, env: &Env) -> Result<()> {
    s.begin(
        "02-settings",
        &[
            "02 §Settings",
            "03 §setting-updates",
            "01 G3",
            "01 G4",
            "01 G6",
            "01 S2",
            "01 S2b",
            "01 S4",
            "09 Q37",
        ],
    );
    s.post("/api/setting/multiple/get")
        .json(json!(SETTING_KEYS))
        .note("G3: initial settings load")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/encrypted/get")
        .json(json!(ENCRYPTED_KEYS))
        .note("G3: encrypted settings come back decrypted (api_key)")
        .expect(200)
        .send()
        .await?;
    s.get("/api/setting/theme").expect(200).send().await?;
    s.get("/api/setting/no_such_key")
        .note("unknown key → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "theme", "value": "dark"}))
        .expect(200)
        .send()
        .await?;
    s.get("/api/setting/theme").expect(200).send().await?;
    s.post("/api/setting")
        .json(json!({"key": "no_such_key", "value": "x"}))
        .note("unknown key → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/setting/multiple/set")
        .json(json!({"theme": "light", "max_translations_per_run": "5"}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/set")
        .json(json!({"theme": "dark", "no_such_key": "x"}))
        .note("any unknown key → 400 and nothing written")
        .expect(400)
        .send()
        .await?;
    s.post("/api/setting/multiple/get")
        .json(json!(["theme", "max_translations_per_run", "no_such_key"]))
        .note("theme unchanged; missing keys omitted")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/encrypted")
        .json(json!({"Key": "local_ai_api_key", "Value": "contract-local-key"}))
        .note("PascalCase body (what the SPA sends)")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/encrypted")
        .json(json!({"key": "deepl_api_key", "value": "contract-deepl-key"}))
        .note("camelCase body")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/encrypted")
        .json(json!({"key": "no_such_key", "value": "x"}))
        .note("unknown key → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/setting/multiple/encrypted/get")
        .json(json!(["local_ai_api_key", "deepl_api_key", "no_such_key"]))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/get")
        .json(json!(["local_ai_api_key"]))
        .note("plain read of an encrypted key returns the ciphertext")
        .expect(200)
        .send()
        .await?;
    // The stored ciphertext changes per run: keep only the body's shape.
    s.redact_last_body();

    s.post("/api/setting/multiple/set")
        .json(json!({
            "target_languages": "[{\"name\":\"Dutch\",\"code\":\"nl\"},{\"name\":\"German\",\"code\":\"de\"}]",
            "remove_language_tag": "true",
        }))
        .note("09 Q37: accepted by .NET; the Rust server rejects it with 400")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/set")
        .json(json!({"remove_language_tag": "false"}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "service_type", "value": "[\"localai\"]"}))
        .note("primary service LocalAI (OpenAI-compatible endpoint of the mock)")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/set")
        .json(json!({
            "local_ai_endpoint": format!("{}/v1/chat/completions", env.openai.base_url()),
            "local_ai_model": MODEL,
            "ai_prompt": "Translate from {sourceLanguage} to {targetLanguage}.",
            "source_languages": "[{\"name\":\"English\",\"code\":\"en\"}]",
            "target_languages": "[{\"name\":\"Dutch\",\"code\":\"nl\"}]",
        }))
        .note("translation configuration used by 05")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/get")
        .json(json!([
            "service_type",
            "local_ai_endpoint",
            "source_languages",
            "target_languages",
            "use_batch_translation"
        ]))
        .expect(200)
        .send()
        .await?;
    Ok(())
}

async fn mapping_directory(s: &mut Session, env: &Env) -> Result<()> {
    s.begin(
        "03-mapping-directory",
        &[
            "02 §Mapping",
            "02 §Directory",
            "02 §Image proxy",
            "05 §1",
            "01 S6",
        ],
    );
    s.get("/api/mapping/get")
        .note("empty")
        .expect(200)
        .send()
        .await?;
    let [movies, shows] = env.media.path_mappings();
    s.post("/api/mapping/set")
        .json(json!([
            {"sourcePath": "/somewhere", "destinationPath": "/elsewhere", "mediaType": 0},
        ]))
        .note("mediaType as a number")
        .expect(200)
        .send()
        .await?;
    s.get("/api/mapping/get").expect(200).send().await?;
    s.post("/api/mapping/set")
        .json(json!([
            {"sourcePath": movies.0, "destinationPath": movies.1, "mediaType": movies.2},
            {"sourcePath": shows.0, "destinationPath": shows.1, "mediaType": shows.2},
        ]))
        .note("replaces all rows")
        .expect(200)
        .send()
        .await?;
    s.get("/api/mapping/get").expect(200).send().await?;
    s.post("/api/mapping/set")
        .json(json!([{"sourcePath": "/a", "destinationPath": "/b", "mediaType": "Bogus"}]))
        .note("invalid mediaType → 400")
        .expect(400)
        .send()
        .await?;
    let root = env.media.root().to_string_lossy().into_owned();
    s.get("/api/directory/get")
        .query("path", &root)
        .note("sub-directories only, sorted")
        .expect(200)
        .send()
        .await?;
    s.get("/api/directory/get")
        .query("path", env.media.movies_dir().to_string_lossy())
        .expect(200)
        .send()
        .await?;
    s.get("/api/directory/get")
        .query("path", format!("{root}/missing"))
        .note("missing → 404")
        .expect(404)
        .send()
        .await?;
    s.get("/api/image/movie/MediaCover/1/poster.jpg")
        .note("Radarr not configured → 400")
        .expect(400)
        .send()
        .await?;
    s.get("/api/image/show/MediaCover/10/poster.jpg")
        .note("Sonarr not configured → 400")
        .expect(400)
        .send()
        .await?;
    Ok(())
}

async fn integrations_media(s: &mut Session, env: &Env) -> Result<()> {
    s.begin(
        "04-integrations-media",
        &[
            "02 §Settings",
            "02 §Media",
            "02 §Subtitle",
            "02 §Image proxy",
            "03 §setting-updates",
            "03 §job-progress",
            "04 §Setting reactions",
            "05 §2",
            "05 §3",
            "01 G4",
            "01 G5",
            "01 S1",
            "01 M1",
            "01 M2",
            "01 M3",
            "01 M4",
            "01 M5",
            "01 M6",
            "01 M7",
        ],
    );
    s.post("/api/setting")
        .json(json!({"key": "radarr_url", "value": env.radarr.base_url()}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/encrypted")
        .json(json!({"key": "radarr_api_key", "value": data::RADARR_API_KEY}))
        .note("url + key complete: radarr_settings_completed, SyncMovieJob scheduled in 1 min")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "sonarr_url", "value": env.sonarr.base_url()}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/encrypted")
        .json(json!({"key": "sonarr_api_key", "value": data::SONARR_API_KEY}))
        .note("waits for both scheduled sync jobs")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "SyncMovieJob", "state": "Succeeded"})),
        ))
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "SyncShowJob", "state": "Succeeded"})),
        ))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/get")
        .json(json!([
            "radarr_url",
            "sonarr_url",
            "radarr_settings_completed",
            "sonarr_settings_completed"
        ]))
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting/multiple/encrypted/get")
        .json(json!(["radarr_api_key", "sonarr_api_key"]))
        .expect(200)
        .send()
        .await?;

    let movies = s
        .get("/api/media/movies")
        .note("default: Title ascending")
        .expect(200)
        .send()
        .await?;
    let items = movies["items"].clone();
    let inception = id_of(find(&items, "title", "Inception")?)?;
    s.get("/api/media/movies")
        .query("pageSize", 2)
        .query("pageNumber", 2)
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/movies")
        .query("searchQuery", "MATRIX")
        .note("case-insensitive search")
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/movies")
        .query("orderBy", "DateAdded")
        .query("ascending", "false")
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/movies")
        .query("orderBy", "Id")
        .query("ascending", "true")
        .expect(200)
        .send()
        .await?;
    let shows = s.get("/api/media/shows").expect(200).send().await?;
    s.get("/api/media/shows")
        .query("searchQuery", "dark")
        .expect(200)
        .send()
        .await?;
    let shows = shows["items"].clone();
    let breaking_bad = find(&shows, "title", "Breaking Bad")?;
    let bb_id = id_of(breaking_bad)?;
    let season = breaking_bad["seasons"]
        .as_array()
        .and_then(|seasons| seasons.iter().find(|season| season["seasonNumber"] == 1))
        .context("Breaking Bad season 1")?;
    let season_id = id_of(season)?;
    let episode_id = id_of(&season["episodes"][0])?;

    s.post("/api/media/include")
        .json(json!({"mediaType": "Movie", "id": inception, "include": false}))
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/include/summary")
        .query("mediaType", "Movie")
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/include/all")
        .json(json!({"mediaType": "Movie", "include": true}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/include")
        .json(json!({"mediaType": "Show", "id": bb_id, "include": false}))
        .note("cascades to seasons and episodes")
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/include/summary")
        .query("mediaType", "Show")
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/include")
        .json(json!({"mediaType": "Season", "id": season_id, "include": true}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/include")
        .json(json!({"mediaType": "Episode", "id": episode_id, "include": false}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/include")
        .json(json!({"mediaType": "Movie", "id": 999, "include": true}))
        .note("unknown id → false")
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/include")
        .json(json!({"mediaType": "Bogus", "id": 1, "include": true}))
        .note("invalid mediaType → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/media/include/all")
        .json(json!({"mediaType": "Show", "include": true}))
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/include/summary")
        .query("mediaType", "Season")
        .note("unsupported type → 0/0")
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/threshold")
        .json(json!({"mediaType": "Movie", "id": inception, "hours": 12}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/threshold")
        .json(json!({"mediaType": "Show", "id": bb_id, "hours": 48}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/media/threshold")
        .json(json!({"mediaType": "Movie", "id": 999, "hours": 1}))
        .note("unknown id → false")
        .expect(200)
        .send()
        .await?;
    s.get("/api/media/movies")
        .query("searchQuery", "Inception")
        .note("include + threshold reflected")
        .expect(200)
        .send()
        .await?;

    let tv = env.media.tv_dir();
    s.post("/api/subtitle/all")
        .json(json!({"path": tv.join("Breaking Bad").join("Season 01").to_string_lossy()}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/subtitle/all")
        .json(json!({"path": tv.join("Dark").to_string_lossy()}))
        .note("recursive")
        .expect(200)
        .send()
        .await?;
    s.post("/api/subtitle/all")
        .json(json!({"path": tv.join("Missing").to_string_lossy()}))
        .note("missing directory → []")
        .expect(200)
        .send()
        .await?;

    s.get("/api/image/movie/MediaCover/1/poster.jpg")
        .expect(200)
        .send()
        .await?;
    s.get("/api/image/show/api/v3/MediaCover/10/fanart.jpg")
        .note("everything before MediaCover is dropped")
        .expect(200)
        .send()
        .await?;
    s.get("/api/image/movie/MediaCover/99/poster.jpg")
        .note("upstream 404 → 404")
        .expect(404)
        .send()
        .await?;
    Ok(())
}

async fn translation(s: &mut Session, env: &Env) -> Result<()> {
    s.begin(
        "05-translation",
        &[
            "02 §Translate",
            "02 §Translation requests",
            "03 §translation-requests",
            "03 §job-progress",
            "05 §6",
            "05 §7",
            "06 §OpenAI-compatible / LocalAI",
            "06 §Structured batch protocol",
            "01 M8",
            "01 M9",
            "01 M10",
            "01 T1",
            "01 T2",
            "01 T3",
            "01 T4",
            "01 X2",
            "09 Q5",
            "09 Q27",
            "09 Q28",
        ],
    );
    s.post("/api/translate/line")
        .json(json!({"subtitleLine": "Good morning.", "sourceLanguage": "en", "targetLanguage": "nl"}))
        .note("raw string, primary service")
        .expect(200)
        .send()
        .await?;
    s.post("/api/translate/line")
        .json(json!({"subtitleLine": "", "sourceLanguage": "en", "targetLanguage": "nl"}))
        .note("empty input → empty string")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translate/languages").expect(200).send().await?;
    s.get("/api/translate/models")
        .note("LocalAI lists no models")
        .expect(200)
        .send()
        .await?;
    let content = json!({
        "arrMediaId": 2,
        "title": "Content request",
        "sourceLanguage": "en",
        "targetLanguage": "nl",
        "mediaType": "Movie",
        "lines": [{"position": 1, "line": "Hello."}, {"position": 2, "line": "Goodbye."}],
    });
    s.post("/api/translate/content")
        .auth(Auth::ApiKey)
        .json(content.clone())
        .note("external tool via X-Api-Key, per line")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "use_batch_translation", "value": "true"}))
        .expect(200)
        .send()
        .await?;
    s.post("/api/translate/content")
        .auth(Auth::ApiKey)
        .json(content)
        .note("structured batch")
        .expect(200)
        .send()
        .await?;
    s.post("/api/setting")
        .json(json!({"key": "use_batch_translation", "value": "false"}))
        .expect(200)
        .send()
        .await?;

    let movies = s.get("/api/media/movies").expect(200).send().await?;
    let items = movies["items"].clone();
    let inception = id_of(find(&items, "title", "Inception")?)?;
    let matrix = id_of(find(&items, "title", "The Matrix")?)?;
    let arrival = id_of(find(&items, "title", "Arrival")?)?;
    let movies_dir = env.media.movies_dir();
    let sub = |folder: &str, file: &str| {
        movies_dir
            .join(folder)
            .join(file)
            .to_string_lossy()
            .into_owned()
    };

    let a = s
        .post("/api/translate/file")
        .json(json!({
            "mediaId": inception,
            "subtitlePath": sub("Inception (2010)", "Inception.2010.en.srt"),
            "subtitleFormat": ".srt",
            "sourceLanguage": "en",
            "targetLanguage": "nl",
            "mediaType": "Movie",
        }))
        .note("request A; its first line is held by the mock for 15 s")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "TranslationJob", "state": "Processing"})),
        ))
        .expect(200)
        .send()
        .await?;
    let a = a["jobId"].as_i64().context("jobId of A")?;
    let b = s
        .post("/api/translate/file")
        .json(json!({
            "mediaId": matrix,
            "subtitlePath": sub("The Matrix (1999)", "The.Matrix.1999.en.srt"),
            "subtitleFormat": ".srt",
            "sourceLanguage": "en",
            "targetLanguage": "nl",
            "mediaType": "Movie",
        }))
        .note("request B stays Pending while A runs")
        .expect(200)
        .send()
        .await?;
    let b = b["jobId"].as_i64().context("jobId of B")?;
    s.get("/api/translationRequest/active")
        .expect(200)
        .send()
        .await?;
    let b_detail = s
        .get(format!("/api/translationRequest/{b}"))
        .expect(200)
        .send()
        .await?;
    s.post("/api/translationRequest/cancel")
        .json(request_body(&b_detail))
        .note("cancel pending B; then wait for A to complete")
        .wait(wait(TR, "RequestProgress", Some(tr_status(a, "Completed"))))
        .expect(200)
        .send()
        .await?;
    let a_detail = s
        .get(format!("/api/translationRequest/{a}"))
        .note("detail with events and lines")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("orderBy", "Title")
        .query("ascending", "true")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("orderBy", "CreatedAt")
        .query("ascending", "true")
        .note("09 Q5: .NET returns newest first for ascending=true")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("orderBy", "CompletedAt")
        .query("ascending", "false")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("searchQuery", "matrix")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("pageSize", 1)
        .query("pageNumber", 2)
        .expect(200)
        .send()
        .await?;
    let b_detail = s
        .get(format!("/api/translationRequest/{b}"))
        .expect(200)
        .send()
        .await?;
    s.post("/api/translationRequest/resume")
        .json(request_body(&b_detail))
        .note("resume cancelled B")
        .wait(wait(TR, "RequestProgress", Some(tr_status(b, "Completed"))))
        .expect(200)
        .send()
        .await?;
    s.post("/api/translationRequest/resume")
        .json(request_body(&a_detail))
        .note("A is Completed: not resumable → 404")
        .expect(404)
        .send()
        .await?;

    let c = s
        .post("/api/translate/file")
        .json(json!({
            "mediaId": arrival,
            "subtitlePath": sub("Arrival (2016)", "Arrival.2016.missing.en.srt"),
            "subtitleFormat": ".srt",
            "sourceLanguage": "en",
            "targetLanguage": "nl",
            "mediaType": "Movie",
        }))
        .note("request C for a missing file fails")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "TranslationJob", "state": "Failed"})),
        ))
        .expect(200)
        .send()
        .await?;
    let c = c["jobId"].as_i64().context("jobId of C")?;
    let c_detail = s
        .get(format!("/api/translationRequest/{c}"))
        .note("failed: errorMessage, stackTrace")
        .expect(200)
        .send()
        .await?;
    s.post("/api/translationRequest/retry")
        .json(request_body(&c_detail))
        .note("creates request D, which fails too; C is kept")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "TranslationJob", "state": "Failed"})),
        ))
        .expect(200)
        .send()
        .await?;
    let a_detail = s
        .get(format!("/api/translationRequest/{a}"))
        .expect(200)
        .send()
        .await?;
    s.post("/api/translationRequest/cancel")
        .json(request_body(&a_detail))
        .note("09 Q28: a Completed request can be cancelled")
        .expect(200)
        .send()
        .await?;
    s.get(format!("/api/translationRequest/{a}"))
        .expect(200)
        .send()
        .await?;
    s.post("/api/translationRequest/remove")
        .json(request_body(&c_detail))
        .expect(200)
        .send()
        .await?;
    s.get(format!("/api/translationRequest/{c}"))
        .note("removed → 404")
        .expect(404)
        .send()
        .await?;
    let missing = json!({
        "id": 9999, "title": "Missing", "sourceLanguage": "en", "targetLanguage": "nl",
        "mediaType": "Movie", "status": "Pending",
    });
    for (action, note) in [
        ("cancel", "unknown → 404"),
        ("remove", "unknown → 404"),
        ("retry", "unknown → 404"),
        ("resume", "unknown → 404"),
    ] {
        s.post(format!("/api/translationRequest/{action}"))
            .json(missing.clone())
            .note(note)
            .expect(404)
            .send()
            .await?;
    }
    s.post("/api/translationRequest/cancel")
        .json(json!({"id": a}))
        .note("missing required fields → 400")
        .expect(400)
        .send()
        .await?;

    let shows = s
        .get("/api/media/shows")
        .query("searchQuery", "Breaking")
        .expect(200)
        .send()
        .await?;
    let bb = id_of(&shows["items"][0])?;
    s.post("/api/translate/bulk")
        .json(json!({"mediaIds": [bb], "targetLanguage": "nl", "mediaType": "Show"}))
        .note("server-side discovery: one request per episode with a subtitle")
        .wait(lingarr_contract::fixture::WaitFor {
            count: 2,
            ..wait(TR, "RequestProgress", Some(json!({"status": "Completed"})))
        })
        .expect(200)
        .send()
        .await?;
    s.post("/api/translate/file")
        .json(json!({"mediaId": inception, "sourceLanguage": "en", "targetLanguage": "nl"}))
        .note("missing required fields → 400")
        .expect(400)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("orderBy", "Title")
        .query("pageSize", 50)
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/active")
        .expect(200)
        .send()
        .await?;
    s.get("/api/translationRequest/9999")
        .note("unknown → 404")
        .expect(404)
        .send()
        .await?;
    Ok(())
}

async fn schedule_webhooks(s: &mut Session) -> Result<()> {
    s.begin(
        "06-schedule-webhooks",
        &[
            "02 §Schedule",
            "02 §Webhooks",
            "03 §job-progress",
            "04 §Recurring jobs",
            "01 S5",
            "01 S7",
            "01 X1",
            "01 X3",
            "09 Q32",
            "09 Q35",
        ],
    );
    s.get("/api/schedule/jobs").expect(200).send().await?;
    s.post("/api/schedule/job/start")
        .json(json!({"jobName": "StatisticsJob"}))
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "StatisticsJob", "state": "Succeeded"})),
        ))
        .wait_timeout(90)
        .expect(200)
        .send()
        .await?;
    s.get("/api/schedule/job/movie")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "SyncMovieJob", "state": "Succeeded"})),
        ))
        .expect(200)
        .send()
        .await?;
    s.get("/api/schedule/job/show")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "SyncShowJob", "state": "Succeeded"})),
        ))
        .expect(200)
        .send()
        .await?;
    s.post("/api/schedule/job/index/movies")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "SyncMovieJob", "state": "Succeeded"})),
        ))
        .expect(200)
        .send()
        .await?;
    s.post("/api/schedule/job/index/shows")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "SyncShowJob", "state": "Succeeded"})),
        ))
        .expect(200)
        .send()
        .await?;
    s.get("/api/schedule/job/automation")
        .note("automation disabled: the job reports Processing and returns")
        .wait(wait(
            JP,
            "JobStateUpdated",
            Some(json!({"jobId": "AutomatedTranslationJob", "state": "Processing"})),
        ))
        .wait_timeout(90)
        .expect(200)
        .send()
        .await?;
    s.get("/api/schedule/jobs").expect(200).send().await?;
    s.delete("/api/schedule/job/remove/999999")
        .note("unknown job → 404")
        .expect(404)
        .send()
        .await?;
    s.post("/api/schedule/job/start")
        .json(json!({"jobName": "NoSuchJob"}))
        .note("unknown recurring job: Hangfire ignores it → 200")
        .expect(200)
        .send()
        .await?;
    s.post("/api/webhook/radarr")
        .auth(Auth::ApiKey)
        .json(json!({"eventType": "Download", "movie": {"id": 3, "title": "Arrival"}}))
        .note("Radarr calls with X-Api-Key; Arrival gets a Dutch translation")
        .wait(wait(
            TR,
            "RequestProgress",
            Some(json!({"status": "Completed"})),
        ))
        .wait_timeout(90)
        .expect(200)
        .send()
        .await?;
    s.post("/api/webhook/sonarr")
        .auth(Auth::ApiKey)
        .json(json!({
            "eventType": "Download",
            "series": {"id": 11, "title": "Dark"},
            "episodes": [{"id": 301}],
        }))
        .wait(wait(
            TR,
            "RequestProgress",
            Some(json!({"status": "Completed"})),
        ))
        .wait_timeout(90)
        .expect(200)
        .send()
        .await?;
    s.post("/api/webhook/radarr")
        .auth(Auth::ApiKey)
        .json(json!({"eventType": "Test", "movie": {"id": 0, "title": "Test"}}))
        .note("Radarr test event (id 0) → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/webhook/radarr")
        .auth(Auth::ApiKey)
        .json(json!({"eventType": "Download"}))
        .note("missing movie → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/webhook/sonarr")
        .auth(Auth::ApiKey)
        .json(json!({"series": {"id": 11, "title": "Dark"}, "episodes": []}))
        .note("no episodes → 400")
        .expect(400)
        .send()
        .await?;
    s.post("/api/webhook/sonarr")
        .anon()
        .json(json!({"series": {"id": 11, "title": "Dark"}, "episodes": [{"id": 301}]}))
        .note("webhooks are protected → 401")
        .expect(401)
        .send()
        .await?;
    s.get("/api/translationRequest/requests")
        .query("orderBy", "Title")
        .query("pageSize", 50)
        .expect(200)
        .send()
        .await?;
    Ok(())
}

async fn system(s: &mut Session) -> Result<()> {
    s.begin(
        "07-system",
        &[
            "02 §Version",
            "02 §Request templates",
            "02 §Statistics",
            "02 §Logs",
            "01 G5",
            "01 D1",
            "01 D2",
            "01 S3",
            "01 S8",
            "09 Q10",
        ],
    );
    s.get("/api/version").expect(200).send().await?;
    s.get("/api/requesttemplate/defaults")
        .expect(200)
        .send()
        .await?;
    s.get("/api/statistics").expect(200).send().await?;
    s.get("/api/statistics/daily/30").expect(200).send().await?;
    s.get("/api/statistics/daily/abc")
        .note("non-numeric days → 400")
        .expect(400)
        .send()
        .await?;
    let first = s
        .get("/api/logs/stream")
        .stream()
        .note("first buffered entry, compared by shape")
        .expect(200)
        .send()
        .await?;
    if first.is_null() {
        bail!("log stream sent no entry");
    }
    s.get("/api/logs/stream")
        .anon()
        .note("no credentials → 401")
        .expect(401)
        .send()
        .await?;
    s.post("/api/statistics/reset").expect(200).send().await?;
    s.get("/api/statistics").expect(200).send().await?;
    Ok(())
}
