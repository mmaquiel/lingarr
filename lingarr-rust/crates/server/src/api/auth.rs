//! 02 §Authorization model, §Auth; 08 §Authentication & security mechanics.
use super::ApiPath as Path;
use super::{ApiError, ApiJson, Result, invalid, message};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use axum_extra::extract::cookie::{Cookie, Key, SameSite, SignedCookieJar};
use base64::{
    Engine,
    prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD},
};
use chrono::Utc;
use lingarr_core::{error::LingarrError, settings::SettingsMap};
use lingarr_db::entities::users;
use lingarr_types::{
    auth::*,
    error::{AuthRequiredBody, OnboardingRequiredBody},
};
use rand::{TryRng, rngs::SysRng};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    QueryOrder, Set,
};
use sha2::{Digest, Sha256, Sha512};
use subtle::ConstantTimeEq;

const COOKIE: &str = "Lingarr.Auth";
const LIFETIME: i64 = 7 * 24 * 60 * 60;

pub async fn cookie_key(directory: &std::path::Path) -> anyhow::Result<Key> {
    let key = tokio::fs::read(directory.join("lingarr.key")).await?;
    let mut hash = Sha512::new();
    hash.update(b"Lingarr signed session cookie v1\0");
    hash.update(key);
    Ok(Key::from(&hash.finalize()))
}
fn jar(state: &AppState, headers: &HeaderMap) -> SignedCookieJar {
    SignedCookieJar::from_headers(headers, state.cookie_key.clone())
}
fn secure(headers: &HeaderMap, uri: &axum::http::Uri) -> bool {
    uri.scheme_str() == Some("https")
        || headers
            .get("x-forwarded-proto")
            .is_some_and(|v| v == "https")
}
fn cookie_path(state: &AppState) -> String {
    state.config.base_path.clone().unwrap_or_else(|| "/".into())
}
fn session_cookie(state: &AppState, id: i32, username: &str, secure: bool) -> Cookie<'static> {
    let principal = serde_json::to_string(&(id, username, Utc::now().timestamp() + LIFETIME))
        .expect("session tuple");
    Cookie::build((COOKIE, principal))
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .path(cookie_path(state))
        .max_age(
            std::time::Duration::from_secs(LIFETIME as u64)
                .try_into()
                .expect("seven days"),
        )
        .build()
}
struct Principal {
    id: i32,
    username: String,
    expires_at: i64,
}
impl Principal {
    fn should_renew(&self, now: i64) -> bool {
        // 02 Cookie: the signed expiry implies issuance seven days earlier;
        // renew only after strictly more than half of that lifetime has passed.
        self.expires_at < now + LIFETIME / 2
    }
}
fn renew_cookie(
    state: &AppState,
    cookies: SignedCookieJar,
    principal: Principal,
    secure: bool,
) -> SignedCookieJar {
    if principal.should_renew(Utc::now().timestamp()) {
        cookies.add(session_cookie(
            state,
            principal.id,
            &principal.username,
            secure,
        ))
    } else {
        cookies
    }
}
fn clear_cookie(state: &AppState, cookies: SignedCookieJar) -> SignedCookieJar {
    cookies.remove(Cookie::build(COOKIE).path(cookie_path(state)).build())
}
fn reject_cookie(state: &AppState, cookies: SignedCookieJar, response: Response) -> Response {
    // 09 Q45: a signed cookie without a valid, existing user is cleared on 401.
    if cookies.get(COOKIE).is_some() {
        (clear_cookie(state, cookies), response).into_response()
    } else {
        response
    }
}
async fn principal(state: &AppState, jar: &SignedCookieJar) -> Result<Option<Principal>> {
    let Some(cookie) = jar.get(COOKIE) else {
        return Ok(None);
    };
    let Ok((id, _name, expiry)) = serde_json::from_str::<(i32, String, i64)>(cookie.value()) else {
        return Ok(None);
    };
    if expiry <= Utc::now().timestamp() {
        return Ok(None);
    }
    Ok(users::Entity::find_by_id(id)
        .one(state.db.as_ref())
        .await?
        .map(|user| Principal {
            id: user.id,
            username: user.username,
            expires_at: expiry,
        }))
}
fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(AuthRequiredBody {
            message: "Authentication required".into(),
            authenticated: false,
        }),
    )
        .into_response()
}
pub async fn authorize(State(state): State<AppState>, request: Request, next: Next) -> Response {
    match check(
        &state,
        request.method().clone(),
        request.uri().clone(),
        request.headers().clone(),
    )
    .await
    {
        Ok(renewal) => {
            let response = next.run(request).await;
            // A handler that signs in or clears the cookie owns the final value.
            if response
                .headers()
                .get_all(axum::http::header::SET_COOKIE)
                .iter()
                .any(|v| v.to_str().is_ok_and(|v| v.starts_with("Lingarr.Auth=")))
            {
                return response;
            }
            match renewal {
                Some(jar) => (jar, response).into_response(),
                None => response,
            }
        }
        Err(response) => response,
    }
}
async fn check(
    state: &AppState,
    method: Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> std::result::Result<Option<SignedCookieJar>, Response> {
    let path = uri.path().trim_end_matches('/');
    let anonymous = (method == Method::GET
        && matches!(
            path,
            "/health" | "/version" | "/auth/authenticated" | "/auth/users/any"
        ))
        || (method == Method::POST && path == "/auth/login");
    if anonymous {
        return Ok(None);
    }
    let onboarding = state
        .settings
        .get_bool("onboarding_completed")
        .await
        .map_err(|e| ApiError(e).into_response())?;
    if !onboarding {
        if method == Method::POST
            && matches!(
                path,
                "/auth/signup" | "/auth/onboarding" | "/auth/apikey/generate"
            )
        {
            return Ok(None);
        }
        return Err((
            StatusCode::FORBIDDEN,
            Json(OnboardingRequiredBody {
                message: "Onboarding required".into(),
                onboarding_required: true,
            }),
        )
            .into_response());
    }
    if state
        .settings
        .get("auth_enabled")
        .await
        .map_err(|e| ApiError(e).into_response())?
        .as_deref()
        == Some("false")
    {
        return Ok(None);
    }
    let cookies = jar(state, &headers);
    let mut cross_site = false;
    if let Some(principal) = principal(state, &cookies)
        .await
        .map_err(IntoResponse::into_response)?
    {
        if is_unsafe(&method) && is_cross_site(&headers) {
            // The cookie does not count; a valid API key below still does.
            cross_site = true;
        } else {
            // Logout's deletion must win over sliding renewal.
            return Ok((path != "/auth/logout")
                .then(|| renew_cookie(state, cookies, principal, secure(&headers, &uri))));
        }
    }
    if let Some(provided) = headers.get("x-api-key") {
        let stored = state
            .settings
            .get_decrypted("api_key")
            .await
            .map_err(|e| ApiError(e).into_response())?
            .unwrap_or_default();
        if !stored.is_empty() && bool::from(stored.as_bytes().ct_eq(provided.as_bytes())) {
            return Ok(None);
        }
    }
    if cross_site {
        return Err((
            StatusCode::FORBIDDEN,
            message("Cross-site request rejected"),
        )
            .into_response());
    }
    Err(reject_cookie(state, cookies, unauthorized()))
}
fn is_unsafe(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}
/// SameSite=Lax still sends the cookie from other ports of the same host, so
/// state-changing cookie requests must come from this origin.
fn is_cross_site(headers: &HeaderMap) -> bool {
    if let Some(site) = headers.get("sec-fetch-site") {
        return site == "cross-site" || site == "same-site";
    }
    let Some(origin) = headers.get(axum::http::header::ORIGIN) else {
        return false;
    };
    let Some(authority) = origin.to_str().ok().and_then(|o| o.split_once("://")) else {
        return true;
    };
    // Behind a reverse proxy the public host may only be in X-Forwarded-Host.
    ![axum::http::header::HOST.as_str(), "x-forwarded-host"]
        .iter()
        .filter_map(|name| headers.get(*name)?.to_str().ok())
        .any(|host| host.eq_ignore_ascii_case(authority.1))
}
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", post(login))
        .route("/signup", post(signup))
        .route("/authenticated", get(authenticated))
        .route("/logout", post(logout))
        .route("/onboarding", post(onboarding))
        .route("/apikey/generate", post(api_key))
        .route("/users/any", get(any))
        .route("/users", get(list))
        .route("/users/{id}", put(edit).delete(delete))
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|e| LingarrError::Internal(e.to_string()))?;
    Ok(bytes)
}
fn hash(password: &str) -> Result<String> {
    let salt = random::<16>()?;
    let mut output = [0; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, 100_000, &mut output);
    Ok(format!(
        "{}:{}",
        BASE64_STANDARD.encode(salt),
        BASE64_STANDARD.encode(output)
    ))
}
/// Well-formed (16-byte salt, 32-byte hash) so `verify` runs the full PBKDF2; no
/// password derives an all-zero hash.
pub(super) const DUMMY_HASH: &str =
    "AAAAAAAAAAAAAAAAAAAAAA==:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
pub(super) fn verify(password: &str, encoded: &str) -> bool {
    let Some((salt, expected)) = encoded.split_once(':') else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (
        BASE64_STANDARD.decode(salt),
        BASE64_STANDARD.decode(expected),
    ) else {
        return false;
    };
    if salt.len() != 16 || expected.len() != 32 {
        return false;
    }
    let mut output = [0; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, 100_000, &mut output);
    bool::from(output.ct_eq(&expected))
}
async fn password_hash(password: String) -> Result<String> {
    tokio::task::spawn_blocking(move || hash(&password))
        .await
        .map_err(|e| LingarrError::Internal(e.to_string()))?
}
fn validate(username: Option<&str>, password: Option<&str>) -> Result<()> {
    if username.is_some_and(|s| s.trim().is_empty() || s.chars().count() < 2) {
        return Err(invalid("Username must be at least 2 characters long"));
    }
    if password.is_some_and(|s| s.trim().is_empty() || s.chars().count() < 4) {
        return Err(invalid("Password must be at least 4 characters long"));
    }
    Ok(())
}
async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    ApiJson(input): ApiJson<LoginRequest>,
) -> Result<Response> {
    if input.username.trim().is_empty() || input.password.trim().is_empty() {
        return Err(invalid("Username and password are required"));
    }
    let user = users::Entity::find()
        .filter(users::Column::Username.eq(&input.username))
        .one(state.db.as_ref())
        .await?;
    // A missing user still pays for PBKDF2 so timing does not reveal usernames.
    let encoded = user
        .as_ref()
        .map_or_else(|| DUMMY_HASH.into(), |u| u.password_hash.clone());
    let valid = tokio::task::spawn_blocking(move || verify(&input.password, &encoded))
        .await
        .map_err(|e| LingarrError::Internal(e.to_string()))?;
    let Some(user) = user.filter(|_| valid) else {
        return Ok((
            StatusCode::UNAUTHORIZED,
            message("Invalid username or password"),
        )
            .into_response());
    };
    let (id, name) = (user.id, user.username.clone());
    let mut active = user.into_active_model();
    active.last_login_at = Set(Some(Utc::now()));
    active.update(state.db.as_ref()).await?;
    Ok((
        jar(&state, &headers).add(session_cookie(&state, id, &name, secure(&headers, &uri))),
        StatusCode::OK,
    )
        .into_response())
}
async fn signup(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    ApiJson(input): ApiJson<SignupRequest>,
) -> Result<Response> {
    validate(Some(&input.username), Some(&input.password))?;
    let result: Result<users::Model> = async {
        let _guard = state.users_lock.lock().await;
        let user = users::ActiveModel {
            username: Set(input.username),
            password_hash: Set(password_hash(input.password).await?),
            ..Default::default()
        }
        .insert(state.db.as_ref())
        .await?;
        Ok(user)
    }
    .await;
    match result {
        Ok(user) => Ok((
            jar(&state, &headers).add(session_cookie(
                &state,
                user.id,
                &user.username,
                secure(&headers, &uri),
            )),
            StatusCode::OK,
        )
            .into_response()),
        Err(error) => {
            tracing::error!(?error, "Signup failed");
            Ok((
                StatusCode::INTERNAL_SERVER_ERROR,
                message("An error occurred during signup"),
            )
                .into_response())
        }
    }
}
async fn authenticated(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Result<Response> {
    let mut response = AuthenticatedResponse {
        authenticated: false,
        auth_type: None,
        requires_onboarding: !state.settings.get_bool("onboarding_completed").await?,
    };
    if response.requires_onboarding {
        return Ok(Json(response).into_response());
    }
    if state.settings.get("auth_enabled").await?.as_deref() == Some("false") {
        response.authenticated = true;
        response.auth_type = Some("disabled".into());
        return Ok(Json(response).into_response());
    }
    let cookies = jar(&state, &headers);
    if let Some(principal) = principal(&state, &cookies).await? {
        response.authenticated = true;
        response.auth_type = Some("Cookie".into());
        return Ok((
            renew_cookie(&state, cookies, principal, secure(&headers, &uri)),
            Json(response),
        )
            .into_response());
    }
    Ok(reject_cookie(
        &state,
        cookies,
        (StatusCode::UNAUTHORIZED, Json(response)).into_response(),
    ))
}
async fn logout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    (
        clear_cookie(&state, jar(&state, &headers)),
        message("Logged out successfully"),
    )
}
async fn onboarding(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<OnboardingRequest>,
) -> Result<()> {
    super::settings::write(
        &state,
        SettingsMap::from([
            ("auth_enabled".into(), input.enable_user_auth),
            ("onboarding_completed".into(), "true".into()),
        ]),
        false,
    )
    .await
}
async fn api_key(State(state): State<AppState>) -> Result<Json<ApiKeyResponse>> {
    let api_key = BASE64_URL_SAFE_NO_PAD.encode(random::<32>()?);
    super::settings::write(&state, [("api_key".into(), api_key.clone())].into(), true).await?;
    Ok(Json(ApiKeyResponse { api_key }))
}
async fn any(State(state): State<AppState>) -> Result<Json<AnyUsersResponse>> {
    Ok(Json(
        users::Entity::find().count(state.db.as_ref()).await? > 0,
    ))
}
async fn list(State(state): State<AppState>) -> Result<Json<UsersResponse>> {
    Ok(Json(
        users::Entity::find()
            .order_by_asc(users::Column::Id)
            .all(state.db.as_ref())
            .await?
            .into_iter()
            .map(|u| UserResponse {
                id: u.id,
                username: u.username,
                created_at: u.created_at,
                last_login_at: u.last_login_at,
            })
            .collect(),
    ))
}
async fn edit(
    State(state): State<AppState>,
    Path(id): Path<i32>,
    ApiJson(input): ApiJson<UpdateUserRequest>,
) -> Result<impl IntoResponse> {
    let _guard = state.users_lock.lock().await;
    let user = users::Entity::find_by_id(id)
        .one(state.db.as_ref())
        .await?
        .ok_or_else(|| LingarrError::NotFound("User not found".into()))?;
    validate(input.username.as_deref(), input.password.as_deref())?;
    let mut active = user.into_active_model();
    if let Some(name) = input.username {
        if users::Entity::find()
            .filter(users::Column::Username.eq(&name))
            .filter(users::Column::Id.ne(id))
            .one(state.db.as_ref())
            .await?
            .is_some()
        {
            return Err(invalid("Username already exists"));
        }
        active.username = Set(name);
    }
    if let Some(password) = input.password {
        active.password_hash = Set(password_hash(password).await?);
    }
    active.update(state.db.as_ref()).await?;
    Ok(message("User updated successfully"))
}
async fn delete(State(state): State<AppState>, Path(id): Path<i32>) -> Result<impl IntoResponse> {
    let _guard = state.users_lock.lock().await;
    if users::Entity::find_by_id(id)
        .one(state.db.as_ref())
        .await?
        .is_none()
    {
        return Err(LingarrError::NotFound("User not found".into()).into());
    }
    if users::Entity::find().count(state.db.as_ref()).await? <= 1 {
        return Err(invalid("Cannot delete the last user"));
    }
    users::Entity::delete_by_id(id)
        .exec(state.db.as_ref())
        .await?;
    Ok(message("User deleted successfully"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // 02 Cookie: exactly half the lifetime is not enough to trigger renewal.
    #[test]
    fn sliding_renewal_threshold() {
        let issued_at = 1_700_000_000;
        let principal = Principal {
            id: 1,
            username: "user".into(),
            expires_at: issued_at + LIFETIME,
        };
        assert!(!principal.should_renew(issued_at));
        assert!(!principal.should_renew(issued_at + LIFETIME / 2 - 1));
        assert!(!principal.should_renew(issued_at + LIFETIME / 2));
        assert!(principal.should_renew(issued_at + LIFETIME / 2 + 1));
    }
}
