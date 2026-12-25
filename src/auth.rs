//! Authentication owns login routes and editor authorization, not CMS content.
//! The built-in provider signs members in with local passwords and, when set up, single
//! sign-on. Custom implementations supply `AuthProvider` to `AppState::open_with_auth`.
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::{Cookie, SameSite};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use mysql::prelude::Queryable;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::sync::{Semaphore, SemaphorePermit};
use url::Url;
use uuid::Uuid;

use crate::{
    ApiError, Json, Result, agents,
    db::db_error,
    db::{Database, Locked},
};

mod id_token;
pub mod sso;

/// Authenticated identity. Local organization membership grants CMS access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    pub id: String,
}

pub type Authorization<'a> =
    Pin<Box<dyn Future<Output = std::result::Result<Editor, StatusCode>> + Send + 'a>>;

pub trait AuthProvider: Send + Sync {
    /// Supply /api/auth/config, /api/login and /api/logout, plus any callbacks.
    fn routes(&self) -> Router;
    fn authorize<'a>(&'a self, headers: &'a HeaderMap) -> Authorization<'a>;
    /// CMS mutation origin policy. Custom providers default to the server environment.
    fn origin_policy(&self) -> std::result::Result<OriginPolicy, String> {
        OriginPolicy::from_env(secure_cookie_from_env())
    }
}

/// Whether cookies are sent over HTTPS only: `BADDIE_SECURE_COOKIE`, or when that
/// is unset or empty, whether `BADDIE_ORIGIN` is an HTTPS address.
pub fn secure_cookie_from_env() -> bool {
    let setting = |name| std::env::var(name).unwrap_or_default();
    secure_cookie(&setting("BADDIE_SECURE_COOKIE"), &setting("BADDIE_ORIGIN"))
}

fn secure_cookie(setting: &str, origin: &str) -> bool {
    if setting.is_empty() {
        return parse_origin(origin).is_some_and(|url| url.scheme() == "https");
    }
    setting == "1" || setting.eq_ignore_ascii_case("true")
}

/// Tells an editor who is signed out from one whose session could not be looked up, who
/// must not leave the page and lose unsaved text.
pub(crate) fn sign_in_error(status: StatusCode) -> ApiError {
    let message = if status.is_server_error() {
        "could not check your sign-in; try again"
    } else {
        "authentication required"
    };
    ApiError(status, message.into())
}

const SESSION_LIFETIME: Duration = Duration::from_secs(12 * 60 * 60);
const MAX_FAILURES: u32 = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(15 * 60);
const MAX_USERNAME_CHARS: usize = 255;
const MIN_PASSWORD_CHARS: usize = 8;
const MAX_PASSWORD_BYTES: usize = 1024;

// Argon2id uses 19 MiB per hash; bound concurrent hashing memory.
static HASHING: Semaphore = Semaphore::const_new(4);
// Unknown usernames still pay for a verification so timing does not reveal them.
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| hash_now("unknown account").unwrap());

/// Start of the window and attempts in it, by digest of the username, so long names
/// take no more memory.
type Failures = HashMap<[u8; 32], (Instant, u32)>;

/// Accounts and sessions stored in MySQL. An account signs in with a local password,
/// kept as an Argon2id hash, or through single sign-on, never both.
/// Account IDs are organization member IDs.
#[derive(Clone)]
pub struct Auth {
    db: Database,
    secure_cookie: bool,
    origin: OriginPolicy,
    failures: Arc<Mutex<Failures>>,
    sso: Option<sso::Sso>,
}

impl Auth {
    pub(crate) fn new(
        db: Database,
        secure_cookie: bool,
        sso: Option<sso::Sso>,
    ) -> std::result::Result<Self, String> {
        Ok(Self {
            db,
            secure_cookie,
            origin: OriginPolicy::from_env(secure_cookie)?,
            failures: Default::default(),
            sso,
        })
    }

    /// Checks a password and returns the account's hash, counting attempts to
    /// slow guessing. Attempts from a browser that signed in to this account
    /// before, shown by its device cookie, count separately from all others,
    /// so failures sent by anyone else cannot lock that browser out.
    /// Each attempt is counted before verification so concurrent requests
    /// cannot exceed the limit; a correct password clears its count.
    /// Unknown usernames count exactly like accounts, so the limit does not reveal
    /// which exist. Each counted attempt costs a hash, even when the client hangs
    /// up, and that bounds how many names one window can hold.
    async fn check_password(
        &self,
        id: &str,
        password: String,
        headers: &HeaderMap,
    ) -> Result<String> {
        let invalid = || {
            ApiError(
                StatusCode::UNAUTHORIZED,
                "invalid username or password".into(),
            )
        };
        // accounts.id is VARCHAR(255), so longer names never match and are not tracked.
        if id.chars().count() > MAX_USERNAME_CHARS {
            return Err(invalid());
        }
        let account = id.to_owned();
        let hash: Option<String> = self
            .db
            .sessions(move |db| {
                db.exec_first(
                    "SELECT password_hash FROM accounts WHERE id=? AND password_hash IS NOT NULL",
                    (account,),
                )
                .map_err(db_error)
            })
            .await?;
        let known = hash.is_some();
        let bucket = match hash
            .as_deref()
            .and_then(|hash| trusted_device(headers, hash, id))
        {
            Some(nonce) => format!("{id}\0device {nonce}"),
            None => id.to_owned(),
        };
        let id: [u8; 32] = Sha256::digest(bucket.as_bytes()).into();
        let permit = HASHING.acquire().await.unwrap();
        {
            let mut failures = self.failures.lock().unwrap();
            let now = Instant::now();
            failures.retain(|_, (since, _)| now.duration_since(*since) < FAILURE_WINDOW);
            if failures.get(&id).is_some_and(|(_, n)| *n >= MAX_FAILURES) {
                return Err(ApiError(
                    StatusCode::TOO_MANY_REQUESTS,
                    "too many failed sign-ins; try again later".into(),
                ));
            }
            failures.entry(id).or_insert((now, 0)).1 += 1;
        }
        let hash = hash.unwrap_or_else(|| DUMMY_HASH.clone());
        let valid = verify(permit, hash.clone(), password).await;
        let mut failures = self.failures.lock().unwrap();
        match valid {
            Ok(true) if known => {
                failures.remove(&id);
                Ok(hash)
            }
            Ok(_) => Err(invalid()),
            Err(e) => {
                // The password was never checked, so release the reservation.
                if let Some((_, n)) = failures.get_mut(&id) {
                    *n = n.saturating_sub(1);
                }
                Err(e)
            }
        }
    }

    async fn issue(&self, id: String, headers: &HeaderMap, response: &mut Response) -> Result<()> {
        let token = random_token();
        let old = cookie_value(headers, self.session_cookie()).map(|old| digest(&old));
        let hashed = digest(&token);
        self.db
            .sessions(move |db| {
                let now = unix_now();
                db.exec_drop("DELETE FROM sessions WHERE expires_at<=?", (now,))
                    .map_err(db_error)?;
                if let Some(old) = old {
                    db.exec_drop("DELETE FROM sessions WHERE token_hash=?", (old,))
                        .map_err(db_error)?;
                }
                db.exec_drop(
                    "INSERT INTO sessions(token_hash,account_id,expires_at) VALUES(?,?,?)",
                    (hashed, id, now + SESSION_LIFETIME.as_secs() as i64),
                )
                .map_err(db_error)
            })
            .await?;
        set_cookie(response, self.cookie(token));
        Ok(())
    }

    /// Browsers let only this exact host set a `__Host-` cookie, and only over HTTPS,
    /// so a sibling subdomain cannot plant a session here.
    fn session_cookie(&self) -> &'static str {
        if self.secure_cookie {
            "__Host-baddie_session"
        } else {
            "baddie_session"
        }
    }

    fn cookie(&self, value: String) -> Cookie<'static> {
        Cookie::build((self.session_cookie(), value))
            .http_only(true)
            .secure(self.secure_cookie)
            .same_site(SameSite::Strict)
            .path("/")
            .build()
    }

    /// Marks this browser as one that signed in to `id` with the password `hash`.
    /// It outlives sessions and sign-out; a password change revokes it.
    fn set_device_cookie(&self, response: &mut Response, id: &str, hash: &str) {
        let nonce = Uuid::new_v4().simple().to_string();
        let signature = device_signature(hash, id, &nonce).finalize().into_bytes();
        let value = format!("{nonce}.{}", URL_SAFE_NO_PAD.encode(signature));
        let cookie = Cookie::build((DEVICE_COOKIE, value))
            .http_only(true)
            .secure(self.secure_cookie)
            .same_site(SameSite::Strict)
            .path("/api")
            .build();
        let header = format!("{cookie}; Max-Age={}", DEVICE_LIFETIME.as_secs());
        response
            .headers_mut()
            .append(header::SET_COOKIE, header.parse().unwrap());
    }
}

const DEVICE_COOKIE: &str = "baddie_device";
const DEVICE_LIFETIME: Duration = Duration::from_secs(180 * 24 * 60 * 60);

/// Signs a device nonce with the account's password hash, which only the server
/// holds and which changes with the password. Someone who can read the hashes
/// could forge devices, but could then guess passwords offline anyway.
fn device_signature(hash: &str, id: &str, nonce: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(hash.as_bytes()).expect("HMAC takes any key");
    mac.update(format!("device.{id}.{nonce}").as_bytes());
    mac
}

/// The nonce of the request's device cookie when it is valid for `id` and `hash`.
fn trusted_device(headers: &HeaderMap, hash: &str, id: &str) -> Option<String> {
    let value = cookie_value(headers, DEVICE_COOKIE)?;
    let (nonce, signature) = value.split_once('.')?;
    device_signature(hash, id, nonce)
        .verify_slice(&URL_SAFE_NO_PAD.decode(signature).ok()?)
        .ok()?;
    Some(nonce.to_owned())
}

impl AuthProvider for Auth {
    fn origin_policy(&self) -> std::result::Result<OriginPolicy, String> {
        Ok(self.origin.clone())
    }

    fn routes(&self) -> Router {
        let mut routes = Router::new()
            .route("/api/auth/config", get(config))
            .route("/api/login", post(login))
            .route("/api/logout", post(logout))
            .route("/api/account/password", post(change_password))
            .with_state(self.clone());
        if let Some(sso) = &self.sso {
            routes = routes.merge(sso::routes(self.clone(), sso.clone()));
        }
        routes.layer(middleware::map_response(|mut response: Response| async {
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            response
                .headers_mut()
                .insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
            response
        }))
    }

    fn authorize<'a>(&'a self, headers: &'a HeaderMap) -> Authorization<'a> {
        Box::pin(async move {
            let token =
                cookie_value(headers, self.session_cookie()).ok_or(StatusCode::UNAUTHORIZED)?;
            let hashed = digest(&token);
            let id: Option<String> = self
                .db
                .sessions(move |db| {
                    db.exec_first(
                        "SELECT s.account_id FROM sessions s JOIN accounts a ON a.id=s.account_id WHERE s.token_hash=? AND s.expires_at>? AND (a.verified_at IS NULL OR a.verified_at>?)",
                        (hashed, unix_now(), sso::confirmed_since()),
                    )
                    .map_err(db_error)
                })
                .await
                .map_err(|e| e.0)?;
            id.map(|id| Editor { id }).ok_or(StatusCode::UNAUTHORIZED)
        })
    }
}

async fn config(State(auth): State<Auth>) -> Json<serde_json::Value> {
    Json(match &auth.sso {
        Some(sso) => json!({"method": "password", "single_sign_on": sso.label()}),
        None => json!({"method": "password"}),
    })
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
}

async fn login(
    State(auth): State<Auth>,
    headers: HeaderMap,
    Json(input): Json<Login>,
) -> Result<Response> {
    auth.origin.check(&headers)?;
    let hash = auth
        .check_password(&input.username, input.password, &headers)
        .await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    auth.issue(input.username.clone(), &headers, &mut response)
        .await?;
    auth.set_device_cookie(&mut response, &input.username, &hash);
    Ok(response)
}

#[derive(Deserialize)]
struct PasswordChange {
    current_password: String,
    password: String,
}

/// Members change their own password. This ends their other sessions.
async fn change_password(
    State(auth): State<Auth>,
    headers: HeaderMap,
    Json(input): Json<PasswordChange>,
) -> Result<Response> {
    auth.origin.check(&headers)?;
    let editor = auth.authorize(&headers).await.map_err(sign_in_error)?;
    let hash = hash_password(input.password).await?;
    auth.check_password(&editor.id, input.current_password, &headers)
        .await
        .map_err(|e| match e.0 {
            StatusCode::UNAUTHORIZED => ApiError(
                StatusCode::FORBIDDEN,
                "current password is incorrect".into(),
            ),
            _ => e,
        })?;
    let (id, stored) = (editor.id.clone(), hash.clone());
    auth.db
        .run(move |db| store_password(db, &id, &stored))
        .await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    auth.issue(editor.id.clone(), &headers, &mut response)
        .await?;
    // The new hash revokes every device cookie; this browser keeps its trust.
    auth.set_device_cookie(&mut response, &editor.id, &hash);
    Ok(response)
}

async fn logout(State(auth): State<Auth>, headers: HeaderMap) -> Result<Response> {
    auth.origin.check(&headers)?;
    if let Some(token) = cookie_value(&headers, auth.session_cookie()) {
        let hashed = digest(&token);
        auth.db
            .sessions(move |db| {
                db.exec_drop("DELETE FROM sessions WHERE token_hash=?", (hashed,))
                    .map_err(db_error)
            })
            .await?;
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    let mut cookie = auth.cookie(String::new());
    cookie.make_removal();
    set_cookie(&mut response, cookie);
    Ok(response)
}

fn validate_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD_CHARS || password.len() > MAX_PASSWORD_BYTES {
        return Err(ApiError::bad(format!(
            "passwords need {MIN_PASSWORD_CHARS} to {MAX_PASSWORD_BYTES} characters"
        )));
    }
    Ok(())
}

/// Validates and hashes a new password on a blocking thread.
pub(crate) async fn hash_password(password: String) -> Result<String> {
    validate_password(&password)?;
    let _permit = HASHING.acquire().await.unwrap();
    tokio::task::spawn_blocking(move || hash_now(&password))
        .await
        .map_err(|_panicked| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "hashing failed".into()))?
}

/// Synchronous variant for startup and the CLI.
pub(crate) fn hash_password_now(password: &str) -> Result<String> {
    validate_password(password)?;
    hash_now(password)
}

fn hash_now(password: &str) -> Result<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|error| {
            eprintln!("hashing failed: {error}");
            ApiError(StatusCode::INTERNAL_SERVER_ERROR, "hashing failed".into())
        })
}

/// The hashing task holds `permit`, so an abandoned request still occupies its slot.
/// It hands the permit back instead of dropping it, so the next hash reuses this
/// thread and its 19 MiB rather than starting another.
async fn verify(permit: SemaphorePermit<'static>, hash: String, password: String) -> Result<bool> {
    let (_permit, valid) = tokio::task::spawn_blocking(move || {
        let valid = PasswordHash::new(&hash).is_ok_and(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        });
        (permit, valid)
    })
    .await
    .map_err(|_panicked| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "hashing failed".into()))?;
    Ok(valid)
}

/// Sets an account's password hash, ends all of its sessions and disconnects its
/// agents: whoever knew the old password could have connected one. An account that used
/// single sign-on becomes a local one, so `reset-admin` works for every member.
pub(crate) fn store_password(db: &mut Locked<'_>, id: &str, hash: &str) -> Result<()> {
    if id.trim().is_empty() || id.len() > 255 {
        return Err(ApiError::bad("usernames need 1 to 255 bytes"));
    }
    db.exec_drop(
        "INSERT INTO accounts(id,password_hash) VALUES(?,?) ON DUPLICATE KEY UPDATE password_hash=VALUES(password_hash), issuer=NULL, subject=NULL, verified_at=NULL, refresh_token=NULL, check_at=NULL",
        (id, hash),
    )
    .map_err(db_error)?;
    db.exec_drop("DELETE FROM sessions WHERE account_id=?", (id,))
        .map_err(db_error)?;
    agents::remove_all(db, id)
}

/// Deletes a member's password, sessions and connected agents.
pub(crate) fn remove_account(db: &mut Locked<'_>, id: &str) -> Result<()> {
    agents::remove_all(db, id)?;
    db.exec_drop("DELETE FROM accounts WHERE id=?", (id,))
        .map_err(db_error)
}

pub(crate) fn has_password(db: &mut impl Queryable, id: &str) -> Result<bool> {
    Ok(db
        .exec_first::<i64, _, _>(
            "SELECT 1 FROM accounts WHERE id=? AND password_hash IS NOT NULL",
            (id,),
        )
        .map_err(db_error)?
        .is_some())
}

fn is_account(db: &mut impl Queryable, id: &str) -> Result<bool> {
    Ok(db
        .exec_first::<i64, _, _>("SELECT 1 FROM accounts WHERE id=?", (id,))
        .map_err(db_error)?
        .is_some())
}

/// Session and agent tokens are stored only as digests, so a database copy cannot sign in.
pub(crate) fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

/// An unguessable token of 64 hex characters.
pub(crate) fn random_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// The token of the request's only `Authorization: Bearer` header.
pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let (scheme, token) = value.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("Bearer").then_some(token)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn set_cookie(response: &mut Response, cookie: Cookie<'_>) {
    response
        .headers_mut()
        .append(header::SET_COOKIE, cookie.to_string().parse().unwrap());
}

/// Trusted browser-facing origin, or preserved Host plus the configured transport.
#[derive(Clone)]
pub struct OriginPolicy {
    external: Option<Url>,
    secure: bool,
}

impl OriginPolicy {
    pub(crate) fn from_env(secure: bool) -> std::result::Result<Self, String> {
        Self::new(
            std::env::var("BADDIE_ORIGIN")
                .ok()
                .filter(|v| !v.is_empty())
                .as_deref(),
            secure,
        )
    }

    pub fn new(external: Option<&str>, secure: bool) -> std::result::Result<Self, String> {
        let external = external
            .map(|value| {
                parse_origin(value)
                    .ok_or("BADDIE_ORIGIN must be an HTTP(S) origin without a path".to_owned())
            })
            .transpose()?;
        if external
            .as_ref()
            .is_some_and(|url| secure && url.scheme() != "https")
        {
            return Err("secure cookies require an HTTPS BADDIE_ORIGIN".into());
        }
        Ok(Self { external, secure })
    }

    pub(crate) fn check(&self, headers: &HeaderMap) -> Result<()> {
        if self.allows(headers) {
            Ok(())
        } else {
            Err(ApiError(
                StatusCode::FORBIDDEN,
                "origin does not match host".into(),
            ))
        }
    }

    /// `BADDIE_ORIGIN`, for links in messages that no request asked for.
    pub(crate) fn configured(&self) -> Option<String> {
        Some(self.external.as_ref()?.origin().ascii_serialization())
    }

    /// The site's browser-facing origin, such as `https://example.com`, for
    /// absolute links. `BADDIE_ORIGIN` when set; otherwise the request's Host,
    /// which a client controls.
    pub(crate) fn site_origin(&self, headers: &HeaderMap) -> Option<String> {
        if let Some(external) = &self.external {
            return Some(external.origin().ascii_serialization());
        }
        let host = headers.get(header::HOST)?.to_str().ok()?;
        let scheme = if self.secure { "https" } else { "http" };
        parse_origin(&format!("{scheme}://{host}")).map(|url| url.origin().ascii_serialization())
    }

    fn allows(&self, headers: &HeaderMap) -> bool {
        let Some(origin) = headers.get(header::ORIGIN) else {
            return true;
        };
        let Some(origin) = origin.to_str().ok().and_then(parse_origin) else {
            return false;
        };
        if let Some(expected) = &self.external {
            return origin.origin() == expected.origin();
        }
        let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
            return false;
        };
        let scheme = if self.secure { "https" } else { "http" };
        parse_origin(&format!("{scheme}://{host}"))
            .is_some_and(|expected| origin.origin() == expected.origin())
    }
}

fn parse_origin(value: &str) -> Option<Url> {
    let (_, authority) = value.split_once("://")?;
    if authority
        .strip_suffix('/')
        .unwrap_or(authority)
        .contains('/')
    {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && !value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\'))
    .then_some(url)
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (key, value) = part.trim().split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
}

#[cfg(test)]
mod tests;
