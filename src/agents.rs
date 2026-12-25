//! How AI agents sign in to `/mcp`: browser sign-in (OAuth with PKCE) and
//! personal tokens. Both end as a row in `agent_tokens` that acts as one member,
//! read-only or read-write. A token grants no access by itself: every tool call
//! resolves the member's current role and grants, as an admin request does.
//!
//! The approval page is `/admin/connect` in the admin app, because the session
//! cookie is SameSite=Strict and is not sent when another site opens a page.
use axum::{
    Extension, Form, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

use crate::{
    ApiError, AppState, Json, Result,
    auth::{self, digest, random_token},
    db::{Locked, db_error},
    schedule::now,
    workflow::Role,
};

const DAY: i64 = 24 * 60 * 60;
/// How long a browser sign-in lasts.
const SIGN_IN_DAYS: i64 = 30;
const MAX_TOKEN_DAYS: i64 = 90;
const CODE_SECONDS: i64 = 60;
const MAX_NAME_CHARS: usize = 100;
const MAX_REDIRECTS: usize = 10;
const MAX_CLIENT_ID_BYTES: usize = 8192;
/// Desktop apps that receive the code through their own URL scheme. A list,
/// because the approval page navigates to the address: `javascript:` must not pass.
const APP_SCHEMES: [&str; 4] = ["cursor", "vscode", "vscode-insiders", "windsurf"];

/// The member an agent acts as, and whether it may change anything.
#[derive(Clone)]
pub(crate) struct Caller {
    pub(crate) editor: auth::Editor,
    pub(crate) write: bool,
}

/// A registered app. Its client ID is this value, encoded, so nothing is stored.
/// It is not signed: anyone may register, so a signature would prove nothing.
#[derive(Serialize, Deserialize)]
struct Client {
    name: String,
    redirect_uris: Vec<String>,
}

impl Client {
    fn new(name: Option<String>, redirect_uris: Vec<String>) -> Option<Self> {
        let name = name.unwrap_or_default();
        let name = name.trim();
        let client = Self {
            name: if name.is_empty() { "Unnamed app" } else { name }.to_owned(),
            redirect_uris,
        };
        client.is_valid().then_some(client)
    }

    fn is_valid(&self) -> bool {
        self.name.chars().count() <= MAX_NAME_CHARS
            && !self.name.contains(char::is_control)
            && (1..=MAX_REDIRECTS).contains(&self.redirect_uris.len())
            && self.redirect_uris.iter().all(|uri| redirect(uri).is_some())
    }

    fn id(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).expect("strings serialize"))
    }

    fn parse(id: &str) -> Option<Self> {
        if id.len() > MAX_CLIENT_ID_BYTES {
            return None;
        }
        let client: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(id).ok()?).ok()?;
        client.is_valid().then_some(client)
    }

    /// Whether `uri` is registered. Local apps listen on a port they pick at
    /// each sign-in, so loopback addresses match on everything but the port.
    fn allows(&self, uri: &str) -> bool {
        let Some(asked) = redirect(uri) else {
            return false;
        };
        self.redirect_uris.iter().any(|registered| {
            registered == uri
                || redirect(registered).is_some_and(|mut registered| {
                    registered.scheme() == "http"
                        && asked.scheme() == "http"
                        && registered.set_port(asked.port()).is_ok()
                        && registered == asked
                })
        })
    }
}

/// An address a sign-in may return to: HTTPS, HTTP on this computer, or a known
/// desktop app.
fn redirect(uri: &str) -> Option<Url> {
    let url = Url::parse(uri).ok()?;
    let allowed = match url.scheme() {
        "https" => true,
        "http" => is_loopback(&url),
        scheme => APP_SCHEMES.contains(&scheme),
    };
    (allowed && url.fragment().is_none() && url.username().is_empty() && url.password().is_none())
        .then_some(url)
}

fn is_loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// `/mcp` at the site's origin. Set `BADDIE_ORIGIN` in production, so a forged
/// Host header cannot change what clients are told.
fn endpoint(state: &AppState, headers: &HeaderMap) -> Result<(String, String)> {
    let origin = state
        .origin
        .site_origin(headers)
        .ok_or_else(|| ApiError::bad("the request has no valid Host"))?;
    let mcp = format!("{origin}/mcp");
    Ok((origin, mcp))
}

/// The `WWW-Authenticate` value that tells a client where to sign in.
pub(crate) fn challenge(state: &AppState, headers: &HeaderMap) -> Result<String> {
    let (origin, _) = endpoint(state, headers)?;
    Ok(format!(
        "Bearer resource_metadata=\"{origin}/.well-known/oauth-protected-resource/mcp\""
    ))
}

/// The routes apps call themselves. They carry no cookie, so no origin check.
pub(crate) fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/.well-known/oauth-protected-resource", get(resource))
        .route("/.well-known/oauth-protected-resource/mcp", get(resource))
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/api/oauth/register", post(register))
        .route("/api/oauth/token", post(exchange))
        .route("/api/oauth/revoke", post(revoke))
        .layer(middleware::map_response(|mut response: Response| async {
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            response
        }))
}

async fn resource(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>> {
    let (origin, mcp) = endpoint(&state, &headers)?;
    Ok(Json(json!({
        "resource": mcp,
        "authorization_servers": [origin],
        "scopes_supported": ["read", "write"],
        "bearer_methods_supported": ["header"],
        "resource_name": "Baddiecore",
    })))
}

async fn metadata(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>> {
    let (origin, _) = endpoint(&state, &headers)?;
    Ok(Json(json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}/admin/connect"),
        "token_endpoint": format!("{origin}/api/oauth/token"),
        "registration_endpoint": format!("{origin}/api/oauth/register"),
        "revocation_endpoint": format!("{origin}/api/oauth/revoke"),
        "scopes_supported": ["read", "write"],
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code"],
        "token_endpoint_auth_methods_supported": ["none"],
        "revocation_endpoint_auth_methods_supported": ["none"],
        "code_challenge_methods_supported": ["S256"],
        "authorization_response_iss_parameter_supported": true,
    })))
}

/// An error in the shape OAuth clients parse.
fn oauth_error(error: &str, description: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": error, "error_description": description})),
    )
        .into_response()
}

#[derive(Deserialize)]
struct Registration {
    #[serde(default)]
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

async fn register(Json(input): Json<Registration>) -> Response {
    let Some(client) = Client::new(input.client_name, input.redirect_uris) else {
        return oauth_error(
            "invalid_redirect_uri",
            "send a client_name of up to 100 characters and 1 to 10 redirect_uris, each https, http on localhost, or a supported desktop app",
        );
    };
    let id = client.id();
    if id.len() > MAX_CLIENT_ID_BYTES {
        return oauth_error("invalid_client_metadata", "the redirect_uris are too long");
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "client_id": id,
            "client_id_issued_at": now(),
            "client_name": client.name,
            "redirect_uris": client.redirect_uris,
            "grant_types": ["authorization_code"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub(crate) struct ClientQuery {
    client_id: String,
    redirect_uri: String,
}

/// Names the app on the approval page, and where the sign-in returns to.
pub(crate) async fn client(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Query(query): Query<ClientQuery>,
) -> Result<Json<serde_json::Value>> {
    if !state.mcp {
        return Err(ApiError::not_found());
    }
    let client = known_client(&query.client_id, &query.redirect_uri)?;
    let url = redirect(&query.redirect_uri).ok_or_else(ApiError::not_found)?;
    Ok(Json(json!({
        "name": client.name,
        "local": url.scheme() != "https",
        "host": url.host_str(),
        "member": editor.id,
    })))
}

fn known_client(client_id: &str, redirect_uri: &str) -> Result<Client> {
    Client::parse(client_id)
        .filter(|client| client.allows(redirect_uri))
        .ok_or_else(|| {
            ApiError::bad("this app is not registered correctly; start again from the app")
        })
}

#[derive(Deserialize)]
pub(crate) struct Approval {
    approve: bool,
    #[serde(default)]
    write: bool,
    client_id: String,
    redirect_uri: String,
    response_type: String,
    code_challenge: String,
    code_challenge_method: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    resource: Option<String>,
}

/// Records the member's answer and returns the address that hands it to the app.
pub(crate) async fn approve(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    headers: HeaderMap,
    Json(input): Json<Approval>,
) -> Result<Json<serde_json::Value>> {
    if !state.mcp {
        return Err(ApiError::not_found());
    }
    let client = known_client(&input.client_id, &input.redirect_uri)?;
    let (origin, mcp) = endpoint(&state, &headers)?;
    if input.response_type != "code"
        || input.code_challenge_method != "S256"
        || input.code_challenge.len() != 43
    {
        return Err(ApiError::bad(
            "the app must use a code with an S256 challenge",
        ));
    }
    if input
        .resource
        .as_deref()
        .is_some_and(|resource| !same_resource(resource, &mcp))
    {
        return Err(ApiError::bad("the app asked for access to another server"));
    }
    let mut url = redirect(&input.redirect_uri).ok_or_else(ApiError::not_found)?;
    if input.approve {
        let code = random_token();
        let hashed = digest(&code);
        let Approval {
            client_id,
            redirect_uri,
            code_challenge,
            write,
            ..
        } = input;
        state
            .run_as(editor, move |db, access| {
                db.exec_drop("DELETE FROM agent_codes WHERE expires_at<=?", (now(),))
                    .map_err(db_error)?;
                db.exec_drop(
                    "INSERT INTO agent_codes(code_hash,member_id,name,client_hash,redirect_uri,challenge,can_write,expires_at) VALUES(?,?,?,?,?,?,?,?)",
                    (
                        hashed,
                        access.id,
                        client.name,
                        digest(&client_id),
                        redirect_uri,
                        code_challenge,
                        write,
                        now() + CODE_SECONDS,
                    ),
                )
                .map_err(db_error)
            })
            .await?;
        url.query_pairs_mut().append_pair("code", &code);
    } else {
        url.query_pairs_mut().append_pair("error", "access_denied");
    }
    if let Some(value) = &input.state {
        url.query_pairs_mut().append_pair("state", value);
    }
    url.query_pairs_mut().append_pair("iss", &origin);
    Ok(Json(json!({"redirect_url": url.as_str()})))
}

fn same_resource(asked: &str, mcp: &str) -> bool {
    match (Url::parse(asked), Url::parse(mcp)) {
        (Ok(asked), Ok(mcp)) => {
            asked.origin() == mcp.origin()
                && matches!(asked.path().trim_end_matches('/'), "" | "/mcp")
        }
        _ => false,
    }
}

#[derive(Deserialize)]
struct Exchange {
    grant_type: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    redirect_uri: String,
    #[serde(default)]
    code_verifier: String,
}

/// Trades a code for a token. Reading the code deletes it, so it works once,
/// whether or not the rest of the request is right.
async fn exchange(State(state): State<AppState>, Form(input): Form<Exchange>) -> Result<Response> {
    if input.grant_type != "authorization_code" {
        return Ok(oauth_error(
            "unsupported_grant_type",
            "only authorization_code is supported",
        ));
    }
    let token = random_token();
    let hashed = digest(&token);
    let write = state
        .db
        .sessions(move |db| {
            let code = digest(&input.code);
            type Row = (String, String, String, String, String, bool, i64);
            let row: Option<Row> = db
                .exec_first(
                    "SELECT member_id,name,client_hash,redirect_uri,challenge,can_write,expires_at FROM agent_codes WHERE code_hash=?",
                    (&code,),
                )
                .map_err(db_error)?;
            let Some((member, name, client, redirect_uri, challenge, write, expires_at)) = row
            else {
                return Ok(None);
            };
            db.exec_drop("DELETE FROM agent_codes WHERE code_hash=?", (&code,))
                .map_err(db_error)?;
            // Another request took the code between the two statements.
            if db.affected_rows() == 0 {
                return Ok(None);
            }
            let verifier = URL_SAFE_NO_PAD.encode(Sha256::digest(input.code_verifier.as_bytes()));
            if expires_at <= now()
                || client != digest(&input.client_id)
                || redirect_uri != input.redirect_uri
                || !bool::from(verifier.as_bytes().ct_eq(challenge.as_bytes()))
            {
                return Ok(None);
            }
            insert(
                db,
                &NewToken {
                    hash: &hashed,
                    member: &member,
                    name: &name,
                    kind: Kind::SignIn,
                    write,
                    days: SIGN_IN_DAYS,
                },
            )?;
            Ok(Some(write))
        })
        .await?;
    Ok(match write {
        None => oauth_error(
            "invalid_grant",
            "the code is wrong, used or expired; sign in again",
        ),
        Some(write) => Json(json!({
            "access_token": token,
            "token_type": "Bearer",
            "expires_in": SIGN_IN_DAYS * DAY,
            "scope": if write { "read write" } else { "read" },
        }))
        .into_response(),
    })
}

#[derive(Deserialize)]
struct Revocation {
    token: String,
}

/// An app signs itself out. Unknown tokens also get 200, as RFC 7009 requires.
async fn revoke(
    State(state): State<AppState>,
    Form(input): Form<Revocation>,
) -> Result<StatusCode> {
    state
        .db
        .sessions(move |db| {
            db.exec_drop(
                "DELETE FROM agent_tokens WHERE token_hash=?",
                (digest(&input.token),),
            )
            .map_err(db_error)
        })
        .await?;
    Ok(StatusCode::OK)
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    SignIn,
    Token,
}

struct NewToken<'a> {
    hash: &'a str,
    member: &'a str,
    name: &'a str,
    kind: Kind,
    write: bool,
    days: i64,
}

fn insert(db: &mut impl Queryable, token: &NewToken<'_>) -> Result<(String, i64)> {
    let (id, created_at) = (Uuid::new_v4().to_string(), now());
    let expires_at = created_at + token.days * DAY;
    db.exec_drop(
        "DELETE FROM agent_tokens WHERE ABS(expires_at)<=?",
        (created_at,),
    )
    .map_err(db_error)?;
    db.exec_drop(
        "INSERT INTO agent_tokens(id,token_hash,member_id,name,personal,can_write,created_at,expires_at) VALUES(?,?,?,?,?,?,?,?)",
        (
            &id,
            token.hash,
            token.member,
            token.name,
            matches!(token.kind, Kind::Token),
            token.write,
            created_at,
            expires_at,
        ),
    )
    .map_err(db_error)?;
    Ok((id, expires_at))
}

/// The member the request's bearer token acts as, or `None` when the token is
/// missing, unknown or expired, or when single sign-on no longer vouches for the
/// member. Tool calls still resolve membership themselves.
pub(crate) async fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<Option<Caller>> {
    let Some(token) = auth::bearer(headers) else {
        return Ok(None);
    };
    let hashed = digest(token);
    state
        .db
        .sessions(move |db| {
            let row: Option<(String, String, bool, Option<i64>)> = db
                .exec_first(
                    "SELECT t.id,t.member_id,t.can_write,t.last_used_at FROM agent_tokens t LEFT JOIN accounts a ON a.id=t.member_id WHERE t.token_hash=? AND t.expires_at>? AND (a.verified_at IS NULL OR a.verified_at>?)",
                    (hashed, now(), auth::sso::confirmed_since()),
                )
                .map_err(db_error)?;
            let Some((id, member, write, last_used_at)) = row else {
                return Ok(None);
            };
            // Accurate to a minute, so a busy agent does not write on every call.
            if last_used_at.is_none_or(|at| at < now() - 60) {
                db.exec_drop(
                    "UPDATE agent_tokens SET last_used_at=? WHERE id=?",
                    (now(), id),
                )
                .map_err(db_error)?;
            }
            Ok(Some(Caller {
                editor: auth::Editor { id: member },
                write,
            }))
        })
        .await
}

/// Disconnects every agent that acts as `member`, and voids its unused codes.
pub(crate) fn remove_all(db: &mut Locked<'_>, member: &str) -> Result<()> {
    for table in ["agent_tokens", "agent_codes"] {
        db.exec_drop(format!("DELETE FROM {table} WHERE member_id=?"), (member,))
            .map_err(db_error)?;
    }
    Ok(())
}

/// Pauses the agents of every member single sign-on no longer vouches for, by making
/// `expires_at` negative. Versions without single sign-on see an expired token, so going
/// back to one does not let these agents in again.
pub(crate) fn pause_unconfirmed(db: &mut impl Queryable) -> Result<()> {
    db.exec_drop(
        "UPDATE agent_tokens t JOIN accounts a ON a.id=t.member_id SET t.expires_at=-t.expires_at WHERE t.expires_at>0 AND a.verified_at<=?",
        (auth::sso::confirmed_since(),),
    )
    .map_err(db_error)
}

/// Lets a member's paused agents work again, until their original expiry.
pub(crate) fn resume(db: &mut impl Queryable, member: &str) -> Result<()> {
    db.exec_drop(
        "UPDATE agent_tokens SET expires_at=-expires_at WHERE member_id=? AND expires_at<0",
        (member,),
    )
    .map_err(db_error)
}

#[derive(Serialize)]
pub(crate) struct Agent {
    id: String,
    member_id: String,
    name: String,
    kind: Kind,
    write: bool,
    /// Unix seconds, like the other times.
    created_at: i64,
    expires_at: i64,
    last_used_at: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct Agents {
    /// The address to give an agent, or null when `BADDIE_MCP` is off.
    url: Option<String>,
    agents: Vec<Agent>,
}

/// Connected agents, newest first: a member's own, or everyone's for administrators.
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    headers: HeaderMap,
) -> Result<Json<Agents>> {
    let url = match state.mcp {
        true => Some(endpoint(&state, &headers)?.1),
        false => None,
    };
    let agents = state
        .read_as(editor, |db, access| {
            db.exec_map(
                "SELECT id,member_id,name,personal,can_write,created_at,ABS(expires_at),last_used_at FROM agent_tokens WHERE ABS(expires_at)>? AND (? OR member_id=?) ORDER BY created_at DESC,id",
                (now(), access.role == Role::Admin, access.id),
                |(id, member_id, name, personal, write, created_at, expires_at, last_used_at)| {
                    Agent {
                        id,
                        member_id,
                        name,
                        kind: if personal { Kind::Token } else { Kind::SignIn },
                        write,
                        created_at,
                        expires_at,
                        last_used_at,
                    }
                },
            )
            .map_err(db_error)
        })
        .await?;
    Ok(Json(Agents { url, agents }))
}

#[derive(Deserialize)]
pub(crate) struct TokenRequest {
    name: String,
    write: bool,
    days: i64,
}

/// Creates a personal token for the signed-in member. Only this response holds it.
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<TokenRequest>,
) -> Result<Response> {
    if !state.mcp {
        return Err(ApiError::not_found());
    }
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.contains(char::is_control) {
        return Err(ApiError::bad("token names need 1 to 100 characters"));
    }
    if !(1..=MAX_TOKEN_DAYS).contains(&input.days) {
        return Err(ApiError::bad("tokens last 1 to 90 days"));
    }
    let token = random_token();
    let hashed = digest(&token);
    let (id, expires_at) = state
        .run_as(editor, move |db, access| {
            insert(
                db,
                &NewToken {
                    hash: &hashed,
                    member: &access.id,
                    name: &name,
                    kind: Kind::Token,
                    write: input.write,
                    days: input.days,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "token": token, "expires_at": expires_at})),
    )
        .into_response())
}

/// Disconnects one agent. Another member's is a 404, unless an administrator asks.
pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            db.exec_drop(
                "DELETE FROM agent_tokens WHERE id=? AND (? OR member_id=?)",
                (id, access.role == Role::Admin, access.id),
            )
            .map_err(db_error)?;
            if db.affected_rows() == 0 {
                return Err(ApiError::not_found());
            }
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(uris: &[&str]) -> Option<Client> {
        Client::new(
            Some("App".into()),
            uris.iter().map(|uri| uri.to_string()).collect(),
        )
    }

    #[test]
    fn apps_may_return_only_to_https_this_computer_or_known_desktop_apps() {
        for good in [
            "https://claude.ai/api/mcp/auth_callback",
            "http://localhost:8123/callback",
            "http://127.0.0.1/callback",
            "http://[::1]:9/callback",
            "cursor://anysphere.cursor-mcp/oauth/callback",
        ] {
            assert!(client(&[good]).is_some(), "{good}");
        }
        for bad in [
            "http://example.com/callback",
            "http://localhost.example.com/callback",
            "javascript://localhost/%0aalert(1)",
            "javascript:alert(1)",
            "data:text/html,x",
            "https://user@example.com/callback",
            "https://example.com/callback#x",
            "/callback",
        ] {
            assert!(client(&[bad]).is_none(), "{bad}");
        }
        assert!(client(&[]).is_none());
    }

    #[test]
    fn only_loopback_addresses_match_on_another_port() {
        let id = client(&[
            "http://localhost:1/callback",
            "https://app.example/callback",
        ])
        .unwrap()
        .id();
        let client = Client::parse(&id).unwrap();
        for good in [
            "http://localhost:1/callback",
            "http://localhost:50123/callback",
            "https://app.example/callback",
        ] {
            assert!(client.allows(good), "{good}");
        }
        for bad in [
            "http://127.0.0.1:1/callback",
            "http://localhost:1/other",
            "http://localhost:1/callback?x=1",
            "https://app.example:8443/callback",
            "https://app.example/callback/",
        ] {
            assert!(!client.allows(bad), "{bad}");
        }
    }

    #[test]
    fn a_hand_made_client_id_gets_the_same_checks_as_registration() {
        let forged = Client {
            name: "App".into(),
            redirect_uris: vec!["javascript://x/%0aalert(1)".into()],
        };
        assert!(Client::parse(&forged.id()).is_none());
    }
}
