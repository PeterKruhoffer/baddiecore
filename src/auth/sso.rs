//! Single sign-on through one OpenID Connect provider, beside local passwords. The
//! provider says who someone is and which role they have; `Auth` keeps the session.
//! It is asked again every hour while the member is signed in or has an agent, so
//! someone who leaves the company loses both. When it cannot be asked, access lasts
//! `CONFIRMED_FOR` from its last answer.
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use mysql::{PooledConn, prelude::Queryable};
use reqwest::RequestBuilder;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use url::{Url, form_urlencoded};

use super::{
    Auth, SESSION_LIFETIME, cookie_value, digest,
    id_token::{self, Expected, KeySet},
    is_account, parse_origin, random_token, unix_now,
};
use crate::{
    ApiError, AppState, Result, agents,
    db::{Locked, db_error},
    workflow::{self, Role},
};

/// How long someone may take at the provider's sign-in page.
const ATTEMPT_SECONDS: i64 = 10 * 60;
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REPLY_BYTES: usize = 1024 * 1024;
/// How long the provider's addresses are remembered, and a failure to read them.
const DISCOVERY_AGE: Duration = Duration::from_secs(60 * 60);
const FAILURE_AGE: Duration = Duration::from_secs(10);
/// How often the provider is asked about a member, and when again if that fails.
const CHECK_SECONDS: i64 = 60 * 60;
const RETRY_SECONDS: i64 = 5 * 60;
/// How long the provider's word counts: as long as a session, so a provider without
/// refresh tokens is asked at each sign-in, and an outage up to this long interrupts nobody.
const CONFIRMED_FOR: i64 = SESSION_LIFETIME.as_secs() as i64;

/// Longer names than this never become member IDs, which hold 255 bytes.
const MAX_ID_BYTES: usize = 200;

/// A configured provider. Pass it to `AppState::open_with_sso`.
#[derive(Clone)]
pub struct Sso(Arc<Provider>);

struct Provider {
    issuer: String,
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    label: String,
    /// The ID token claim that `roles` is matched against.
    claim: String,
    /// The claim values that give each role, highest role first.
    roles: [(Role, Vec<String>); 3],
    client: reqwest::Client,
    discovery: tokio::sync::Mutex<Option<Discovered>>,
}

type Discovered = (Instant, std::result::Result<Arc<Discovery>, String>);

/// The part of the provider's self-description that sign-in uses.
#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    #[serde(default)]
    scopes_supported: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Vec<String>,
}

#[derive(Deserialize)]
struct Tokens {
    id_token: Option<String>,
    /// Stored as it is. Only this application can use it, and that takes the client
    /// secret, which is not in the database, so a database copy cannot sign in.
    refresh_token: Option<String>,
}

/// Why a sign-in failed: `code` picks the sign-in page's message, `reason` is for the log.
struct Failure {
    code: &'static str,
    reason: String,
}

impl Failure {
    /// The provider cannot be used: it is down, or one side is set up wrongly.
    fn provider(reason: impl Into<String>) -> Self {
        Self {
            code: "provider",
            reason: reason.into(),
        }
    }
    /// This attempt is over, but a new one may work.
    fn attempt(reason: impl Into<String>) -> Self {
        Self {
            code: "attempt",
            reason: reason.into(),
        }
    }
    /// The provider knows this person, but gives them no role here.
    fn access(reason: impl Into<String>) -> Self {
        Self {
            code: "access",
            reason: reason.into(),
        }
    }
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Self::attempt(error.1)
    }
}

/// Someone the provider vouches for and gives a role.
struct Identity {
    /// The provider's permanent ID for this person. Names and email addresses can
    /// change hands, so they never decide whose account this is.
    subject: String,
    /// The member ID to use at the first sign-in, if nobody has it.
    id: String,
    name: String,
    role: Role,
    /// Every value of the claim that gave the role. CMS groups may name one.
    groups: Vec<String>,
}

impl Sso {
    /// Reads the `BADDIE_OIDC_*` settings and `BADDIE_ORIGIN` through `read`.
    /// Returns `None` when `BADDIE_OIDC_ISSUER` and the rest are unset. Nothing
    /// contacts the provider yet, so the server starts while the provider is down.
    pub fn new(read: impl Fn(&str) -> Option<String>) -> std::result::Result<Option<Self>, String> {
        let setting = |name: &str| {
            read(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let list = |value: Option<String>| -> Vec<String> {
            value
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let roles = [
            (Role::Admin, list(setting("BADDIE_OIDC_ADMINS"))),
            (Role::Reviewer, list(setting("BADDIE_OIDC_REVIEWERS"))),
            (Role::Editor, list(setting("BADDIE_OIDC_EDITORS"))),
        ];
        let nobody = roles.iter().all(|(_, values)| values.is_empty());
        let (issuer, client_id, client_secret) = match (
            setting("BADDIE_OIDC_ISSUER"),
            setting("BADDIE_OIDC_CLIENT_ID"),
            setting("BADDIE_OIDC_CLIENT_SECRET"),
        ) {
            (None, None, None) if nobody => return Ok(None),
            (Some(issuer), Some(id), Some(secret)) => (issuer, id, secret),
            _ => return Err(
                "set BADDIE_OIDC_ISSUER, BADDIE_OIDC_CLIENT_ID and BADDIE_OIDC_CLIENT_SECRET together, or none of the BADDIE_OIDC settings"
                    .into(),
            ),
        };
        if nobody {
            return Err(
                "nobody could sign in; set BADDIE_OIDC_ADMINS, BADDIE_OIDC_REVIEWERS or BADDIE_OIDC_EDITORS"
                    .into(),
            );
        }
        // accounts.issuer holds 255 bytes.
        if !is_secure(&issuer) || issuer.contains(['?', '#']) || issuer.len() > 255 {
            return Err("BADDIE_OIDC_ISSUER must be the provider's https address".into());
        }
        // The provider sends people back here, so a request's Host header cannot decide it.
        let origin = setting("BADDIE_ORIGIN")
            .as_deref()
            .and_then(parse_origin)
            .map(|url| url.origin().ascii_serialization())
            .filter(|origin| is_secure(origin))
            .ok_or("single sign-on needs BADDIE_ORIGIN, the CMS's own https address")?;
        // As in Webhooks::new, an error means that a provider is already installed.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("could not create the sign-in client: {e}"))?;
        Ok(Some(Self(Arc::new(Provider {
            issuer,
            client_id,
            client_secret,
            redirect_uri: format!("{origin}/api/login/callback"),
            label: setting("BADDIE_OIDC_LABEL")
                .unwrap_or_else(|| "Sign in with your work account".into()),
            claim: setting("BADDIE_OIDC_CLAIM").unwrap_or_else(|| "groups".into()),
            roles,
            client,
            discovery: Default::default(),
        }))))
    }

    /// The address to register with the provider as the redirect URI.
    pub fn redirect_uri(&self) -> &str {
        &self.0.redirect_uri
    }

    /// What the sign-in button says.
    pub(super) fn label(&self) -> &str {
        &self.0.label
    }
}

/// Codes, secrets and tokens travel only over HTTPS, or within this computer.
fn is_secure(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    })
}

impl Provider {
    async fn discovery(&self) -> std::result::Result<Arc<Discovery>, Failure> {
        // Held while asking, so many people signing in at once cause one request.
        let mut known = self.discovery.lock().await;
        if let Some((at, found)) = &*known {
            let age = if found.is_ok() {
                DISCOVERY_AGE
            } else {
                FAILURE_AGE
            };
            if at.elapsed() < age {
                return found.clone().map_err(Failure::provider);
            }
        }
        let found = self.discover().await.map(Arc::new);
        *known = Some((Instant::now(), found.clone()));
        found.map_err(Failure::provider)
    }

    async fn discover(&self) -> std::result::Result<Discovery, String> {
        let address = format!(
            "{}/.well-known/openid-configuration",
            self.issuer.trim_end_matches('/')
        );
        let found: Discovery = self.fetch(&address).await?;
        if found.issuer != self.issuer {
            return Err(format!(
                "BADDIE_OIDC_ISSUER is {:?}, but the provider calls itself {:?}",
                self.issuer, found.issuer
            ));
        }
        for endpoint in [
            &found.authorization_endpoint,
            &found.token_endpoint,
            &found.jwks_uri,
        ] {
            if !is_secure(endpoint) {
                return Err(format!(
                    "the provider names an insecure address {endpoint:?}"
                ));
            }
        }
        Ok(found)
    }

    async fn fetch<T: DeserializeOwned>(&self, address: &str) -> std::result::Result<T, String> {
        let (status, body) = send(self.client.get(address)).await?;
        if !status.is_success() {
            return Err(format!("{address} answered {status}"));
        }
        serde_json::from_slice(&body)
            .map_err(|error| format!("{address} sent an unexpected answer: {error}"))
    }

    fn token_request(&self, discovery: &Discovery, form: &[(&str, &str)]) -> RequestBuilder {
        let mut body = form_urlencoded::Serializer::new(String::new());
        body.extend_pairs(form);
        let mut request = self
            .client
            .post(&discovery.token_endpoint)
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        // The standard's default is Basic, but providers disagree on how to escape
        // the secret there, so send it in the form wherever that is offered.
        if discovery
            .token_endpoint_auth_methods_supported
            .iter()
            .any(|method| method == "client_secret_post")
        {
            body.append_pair("client_id", &self.client_id);
            body.append_pair("client_secret", &self.client_secret);
        } else {
            let escape = |value: &str| -> String {
                form_urlencoded::byte_serialize(value.as_bytes()).collect()
            };
            request =
                request.basic_auth(escape(&self.client_id), Some(escape(&self.client_secret)));
        }
        request.body(body.finish())
    }

    /// Asks the token endpoint for tokens, as this application.
    async fn tokens(
        &self,
        discovery: &Discovery,
        form: &[(&str, &str)],
    ) -> std::result::Result<Tokens, Failure> {
        let (status, reply) = send(self.token_request(discovery, form))
            .await
            .map_err(Failure::provider)?;
        if status.is_success() {
            return serde_json::from_slice(&reply).map_err(|error| {
                Failure::provider(format!(
                    "the token endpoint sent an unexpected answer: {error}"
                ))
            });
        }
        #[derive(Default, Deserialize)]
        struct Refusal {
            #[serde(default)]
            error: String,
            #[serde(default)]
            error_description: String,
        }
        let refusal: Refusal = serde_json::from_slice(&reply).unwrap_or_default();
        let reason = format!(
            "the token endpoint answered {status}: {}",
            quote(&format!("{} {}", refusal.error, refusal.error_description))
        );
        // These concern the person or the attempt; the others, such as `invalid_client`
        // for an expired secret, concern the setup.
        Err(match refusal.error.as_str() {
            "invalid_grant" | "interaction_required" | "login_required" | "consent_required" => {
                Failure::attempt(reason)
            }
            _ => Failure::provider(reason),
        })
    }

    /// Reads who an ID token is about, and separately the role it gives them.
    async fn identify(
        &self,
        discovery: &Discovery,
        token: &str,
        nonce: Option<&str>,
    ) -> std::result::Result<(String, std::result::Result<Identity, Failure>), Failure> {
        // Read at every sign-in, so a provider may replace its keys at any time.
        let keys: KeySet = self
            .fetch(&discovery.jwks_uri)
            .await
            .map_err(Failure::provider)?;
        let expected = Expected {
            issuer: &self.issuer,
            client_id: &self.client_id,
            nonce,
            now: unix_now(),
        };
        let claims = id_token::verify(token, &keys, &expected).map_err(Failure::provider)?;
        let subject = claims["sub"].as_str().expect("verified").to_owned();
        Ok((subject, self.identity(&claims)))
    }

    async fn ask_again(&self, due: &Due) -> std::result::Result<Confirmation, Failure> {
        let discovery = self.discovery().await?;
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", due.refresh_token.as_str()),
        ];
        let tokens = self.tokens(&discovery, &form).await?;
        // The old refresh token may be used up by now, so the next one must be kept even
        // when the rest of the answer is of no use.
        let identified = match &tokens.id_token {
            Some(id_token) => self.identify(&discovery, id_token, None).await,
            None => Err(Failure::provider("the provider sent no ID token")),
        };
        let identity = match identified {
            Ok((subject, identity)) if subject == due.subject => Some(identity?),
            Ok(_) => {
                log_unconfirmed(&due.id, "the refreshed ID token names someone else");
                None
            }
            Err(failure) => {
                log_unconfirmed(&due.id, &failure.reason);
                None
            }
        };
        Ok((tokens.refresh_token, identity))
    }

    fn identity(&self, claims: &Map<String, Value>) -> std::result::Result<Identity, Failure> {
        let text = |name| {
            claims
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| {
                    !v.is_empty() && v.len() <= MAX_ID_BYTES && !v.contains(char::is_control)
                })
        };
        let subject = claims["sub"].as_str().expect("verified").to_owned();
        let id = ["preferred_username", "email", "sub"]
            .into_iter()
            .find_map(text)
            .map_or_else(|| digest(&subject), str::to_owned);
        let values: Vec<String> = match claims.get(&self.claim) {
            Some(Value::String(one)) => vec![one.clone()],
            Some(Value::Array(many)) => many
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        let role = self
            .roles
            .iter()
            .find(|(_, giving)| giving.iter().any(|value| values.contains(value)))
            .map(|(role, _)| role.clone())
            .ok_or_else(|| {
                let claim = &self.claim;
                // Entra ID leaves out the groups of someone who is in more than 200.
                let why = if claims
                    .get("_claim_names")
                    .is_some_and(|names| names.get(claim).is_some())
                {
                    format!("the provider left out {claim:?} because it is too long; see docs/entra-id.md")
                } else if values.is_empty() {
                    format!("the ID token has no {claim:?} claim with values")
                } else {
                    format!(
                        "none of the values of {claim:?} gives a role: {}",
                        quote(&values.join(", "))
                    )
                };
                Failure::access(format!("{} has no access: {why}", quote(&id)))
            })?;
        Ok(Identity {
            name: text("name").unwrap_or(&id).to_owned(),
            subject,
            id,
            role,
            groups: values,
        })
    }
}

/// Sends a request and returns the reply, unless it is too large to be a real one.
async fn send(request: RequestBuilder) -> std::result::Result<(StatusCode, Vec<u8>), String> {
    let mut response = request.send().await.map_err(|e| describe(&e))?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| describe(&e))? {
        if body.len() + chunk.len() > MAX_REPLY_BYTES {
            return Err("the provider's answer is too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok((response.status(), body))
}

fn log_unconfirmed(id: &str, reason: &str) {
    eprintln!("single sign-on could not confirm {}: {reason}", quote(id));
}

/// Names the innermost cause too, such as an unknown host or a rejected certificate.
fn describe(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    format!("could not reach the provider: {error} ({cause})")
}

/// Text from outside for the log: on one line, without control characters, and short.
fn quote(text: &str) -> String {
    format!("{:?}", text.chars().take(500).collect::<String>())
}

/// Everything an attempt needs, derived from one secret that only this browser holds:
/// `state` and `nonce` go through the provider's page and reveal nothing about `verifier`.
struct Attempt {
    state: String,
    nonce: String,
    verifier: String,
}

impl Attempt {
    fn new(secret: &str) -> Self {
        let derive = |purpose| digest(&format!("{purpose}.{secret}"));
        Self {
            state: derive("state"),
            nonce: derive("nonce"),
            verifier: derive("verifier"),
        }
    }
}

type SignOn = (Auth, Sso);

pub(super) fn routes(auth: Auth, sso: Sso) -> Router {
    Router::new()
        .route("/api/login", get(start))
        .route("/api/login/callback", get(callback))
        .with_state((auth, sso))
}

fn attempt_cookie(auth: &Auth, value: &str, seconds: i64) -> String {
    let (name, secure) = if auth.secure_cookie {
        ("__Host-baddie_sign_on", "; Secure")
    } else {
        ("baddie_sign_on", "")
    };
    // Lax, unlike the session: the provider's page sends the browser back here.
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={seconds}{secure}")
}

/// Sends the browser to the provider. `?switch` asks the provider to offer other accounts.
async fn start(
    State((auth, sso)): State<SignOn>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let provider = &sso.0;
    let discovery = match provider.discovery().await {
        Ok(discovery) => discovery,
        Err(failure) => return refuse(&failure),
    };
    let Ok(mut address) = Url::parse(&discovery.authorization_endpoint) else {
        return refuse(&Failure::provider(
            "the provider's sign-in address is invalid",
        ));
    };
    let secret = random_token();
    let attempt = Attempt::new(&secret);
    let mut scope = "openid profile email".to_owned();
    // `offline_access` asks for the refresh token, and some providers send groups only
    // when asked. Providers refuse scopes they don't know.
    for extra in ["offline_access", &provider.claim] {
        if discovery
            .scopes_supported
            .iter()
            .any(|scope| scope == extra)
        {
            scope = format!("{scope} {extra}");
        }
    }
    address
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &provider.client_id)
        .append_pair("redirect_uri", &provider.redirect_uri)
        .append_pair("scope", &scope)
        .append_pair("state", &attempt.state)
        .append_pair("nonce", &attempt.nonce)
        .append_pair(
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(&attempt.verifier)),
        )
        .append_pair("code_challenge_method", "S256");
    if query.contains_key("switch") {
        address
            .query_pairs_mut()
            .append_pair("prompt", "select_account");
    }
    let cookie = attempt_cookie(&auth, &secret, ATTEMPT_SECONDS);
    let to = [
        (header::LOCATION, address.to_string()),
        (header::SET_COOKIE, cookie),
    ];
    (StatusCode::SEE_OTHER, to).into_response()
}

fn refuse(failure: &Failure) -> Response {
    eprintln!("single sign-on failed: {}", failure.reason);
    let to = format!("/admin?auth_error={}", failure.code);
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

/// Where the provider sends the browser back to, with a code or an error.
async fn callback(
    State((auth, sso)): State<SignOn>,
    headers: HeaderMap,
    Query(answer): Query<HashMap<String, String>>,
) -> Response {
    let name = if auth.secure_cookie {
        "__Host-baddie_sign_on"
    } else {
        "baddie_sign_on"
    };
    // Without this, a link could sign a browser in as whoever made the link.
    let attempt = cookie_value(&headers, name)
        .map(|secret| Attempt::new(&secret))
        .filter(|attempt| answer.get("state") == Some(&attempt.state));
    let Some(attempt) = attempt else {
        return refuse(&Failure::attempt(
            "the answer does not belong to a sign-in this browser started in the last 10 minutes",
        ));
    };
    let mut response = match finish(&auth, &sso.0, &headers, &answer, &attempt).await {
        Ok(response) => response,
        Err(failure) => refuse(&failure),
    };
    response.headers_mut().append(
        header::SET_COOKIE,
        attempt_cookie(&auth, "", 0).parse().unwrap(),
    );
    response
}

async fn finish(
    auth: &Auth,
    provider: &Provider,
    headers: &HeaderMap,
    answer: &HashMap<String, String>,
    attempt: &Attempt,
) -> std::result::Result<Response, Failure> {
    // Providers that send `iss` protect against answers from another one (RFC 9207).
    if answer.get("iss").is_some_and(|iss| *iss != provider.issuer) {
        return Err(Failure::attempt("the answer is from another issuer"));
    }
    let Some(code) = answer.get("code") else {
        let said = |name| answer.get(name).map_or("", String::as_str);
        return Err(Failure::attempt(format!(
            "the provider sent no code: {}",
            quote(&format!("{} {}", said("error"), said("error_description")))
        )));
    };
    let discovery = provider.discovery().await?;
    let tokens = provider
        .tokens(
            &discovery,
            &[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &provider.redirect_uri),
                ("code_verifier", &attempt.verifier),
            ],
        )
        .await?;
    let id_token = tokens
        .id_token
        .as_deref()
        .ok_or_else(|| Failure::provider("the provider sent no ID token"))?;
    let (subject, identity) = provider
        .identify(&discovery, id_token, Some(&attempt.nonce))
        .await?;
    let issuer = provider.issuer.clone();
    let identity = match identity {
        Ok(identity) => identity,
        Err(refused) => {
            // What this person may still have open here ends now, not at the next check.
            auth.db
                .unlocked(move |db| {
                    let known: Option<String> = db
                        .exec_first(
                            "SELECT id FROM accounts WHERE issuer=? AND subject=?",
                            (issuer, subject),
                        )
                        .map_err(db_error)?;
                    known.map_or(Ok(()), |id| suspend(db, &id))
                })
                .await?;
            return Err(refused);
        }
    };
    let id = auth
        .db
        .run(move |db| admit(db, &issuer, &identity, tokens.refresh_token.as_deref()))
        .await?;
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, "/admin")]).into_response();
    auth.issue(id, headers, &mut response).await?;
    Ok(response)
}

/// Finds or creates the person's account, brings their membership up to date and
/// returns their member ID.
fn admit(
    db: &mut Locked<'_>,
    issuer: &str,
    identity: &Identity,
    refresh_token: Option<&str>,
) -> Result<String> {
    let known: Option<String> = db
        .exec_first(
            "SELECT id FROM accounts WHERE issuer=? AND subject=?",
            (issuer, &identity.subject),
        )
        .map_err(db_error)?;
    let id = match known {
        Some(id) => id,
        None => {
            let id = unused_id(db, &identity.id)?;
            db.exec_drop(
                "INSERT INTO accounts(id,issuer,subject) VALUES(?,?,?)",
                (&id, issuer, &identity.subject),
            )
            .map_err(db_error)?;
            id
        }
    };
    db.exec_drop(
        "UPDATE accounts SET verified_at=?, refresh_token=?, check_at=? WHERE id=?",
        (
            unix_now(),
            refresh_token,
            refresh_token.map(|_| unix_now() + CHECK_SECONDS),
            &id,
        ),
    )
    .map_err(db_error)?;
    agents::resume(db, &id)?;
    sync(db, &id, identity)?;
    Ok(id)
}

fn sync(db: &mut Locked<'_>, id: &str, identity: &Identity) -> Result<()> {
    workflow::sync_member(db, id, &identity.name, &identity.role, &identity.groups)
}

/// Ends the member's sessions, and pauses their agents until they sign in again. The
/// member, their grants and their connected agents stay, because a provider also refuses
/// when it only wants a fresh sign-in.
fn suspend(db: &mut impl Queryable, id: &str) -> Result<()> {
    db.exec_drop(
        "UPDATE accounts SET verified_at=0, refresh_token=NULL, check_at=NULL WHERE id=?",
        (id,),
    )
    .map_err(db_error)?;
    end_unconfirmed(db)
}

/// Ends the sessions and pauses the agents of everyone the provider no longer vouches for.
/// `authorize` and `agents::authenticate` refuse them anyway; this makes an older version,
/// which does not know `verified_at`, refuse them too.
fn end_unconfirmed(db: &mut impl Queryable) -> Result<()> {
    db.exec_drop(
        "DELETE s FROM sessions s JOIN accounts a ON a.id=s.account_id WHERE a.verified_at<=?",
        (confirmed_since(),),
    )
    .map_err(db_error)?;
    agents::pause_unconfirmed(db)
}

/// The oldest `accounts.verified_at` that still counts. Local accounts have none.
pub(crate) fn confirmed_since() -> i64 {
    unix_now() - CONFIRMED_FOR
}

/// Ends access for members of any provider but the current one, at startup.
pub(crate) fn retire_others(db: &mut Locked<'_>, sso: Option<&Sso>) -> Result<()> {
    db.exec_drop(
        "UPDATE accounts SET verified_at=0, refresh_token=NULL, check_at=NULL WHERE issuer IS NOT NULL AND NOT (issuer <=> ?)",
        (sso.map(|sso| &sso.0.issuer),),
    )
    .map_err(db_error)?;
    end_unconfirmed(db)
}

/// A member who signs in through the provider, for the Organization screen.
#[derive(Serialize)]
pub(crate) struct SignedOn {
    id: String,
    /// When the provider last vouched for them (Unix seconds), or null once it refused.
    confirmed_at: Option<i64>,
}

pub(crate) fn members(db: &mut impl Queryable) -> Result<Vec<SignedOn>> {
    db.query_map(
        "SELECT id,NULLIF(verified_at,0) FROM accounts WHERE issuer IS NOT NULL ORDER BY id",
        |(id, confirmed_at)| SignedOn { id, confirmed_at },
    )
    .map_err(db_error)
}

/// A member whose check is due, claimed by this server.
struct Due {
    id: String,
    subject: String,
    refresh_token: String,
}

impl AppState {
    /// Asks the provider about every member whose check is due, and returns how many it
    /// confirmed. Each server claims a member first, so several may share a database
    /// without using one refresh token twice, which some providers treat as theft.
    pub async fn confirm_due_members(&self) -> std::result::Result<usize, String> {
        let Some(sso) = self.sso.clone() else {
            return Ok(0);
        };
        let due: Vec<String> = self
            .db
            .unlocked(|db| {
                db.exec(
                    "SELECT id FROM accounts WHERE check_at<=? ORDER BY check_at LIMIT 100",
                    (unix_now(),),
                )
                .map_err(db_error)
            })
            .await
            .map_err(|e| e.1)?;
        let mut confirmed = 0;
        for id in due {
            let claimed = self.db.unlocked(move |db| claim(db, id)).await;
            let Some(due) = claimed.map_err(|e| e.1)? else {
                continue;
            };
            let answer = sso.0.ask_again(&due).await;
            if let Err(failure) = &answer {
                log_unconfirmed(&due.id, &failure.reason);
                if failure.code == "provider" {
                    // The others would fail the same way; they are due again next time.
                    break;
                }
            }
            let kept = matches!(answer, Ok((_, Some(_))));
            self.db
                .run(move |db| record(db, &due, answer.ok()))
                .await
                .map_err(|e| e.1)?;
            confirmed += usize::from(kept);
        }
        self.db.unlocked(end_unconfirmed).await.map_err(|e| e.1)?;
        Ok(confirmed)
    }

    /// Calls `confirm_due_members` every minute. Returns at once without single
    /// sign-on. Servers spawn this once alongside the router.
    pub async fn confirm_members(self) {
        let Some(sso) = &self.sso else {
            return;
        };
        // Tells whoever set this up about a wrong address before anyone tries to sign in.
        if let Err(failure) = sso.0.discovery().await {
            eprintln!("single sign-on does not work yet: {}", failure.reason);
        }
        loop {
            if let Err(error) = self.confirm_due_members().await {
                eprintln!("could not confirm single sign-on members: {error}");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    }
}

fn claim(db: &mut PooledConn, id: String) -> Result<Option<Due>> {
    let now = unix_now();
    db.exec_drop(
        "UPDATE accounts SET check_at=? WHERE id=? AND check_at<=?",
        (now + RETRY_SECONDS, &id, now),
    )
    .map_err(db_error)?;
    if db.affected_rows() == 0 {
        return Ok(None);
    }
    let row: Option<(String, String, bool)> = db
        .exec_first(
            "SELECT a.subject,a.refresh_token,EXISTS(SELECT 1 FROM sessions s WHERE s.account_id=a.id AND s.expires_at>?) OR EXISTS(SELECT 1 FROM agent_tokens t WHERE t.member_id=a.id AND ABS(t.expires_at)>?) FROM accounts a WHERE a.id=? AND a.refresh_token IS NOT NULL",
            (now, now, &id),
        )
        .map_err(db_error)?;
    let Some((subject, refresh_token, in_use)) = row else {
        return Ok(None);
    };
    if !in_use {
        // Nothing is open here, so there is nothing to confirm until the next sign-in.
        db.exec_drop(
            "UPDATE accounts SET refresh_token=NULL, check_at=NULL WHERE id=? AND refresh_token=?",
            (&id, &refresh_token),
        )
        .map_err(db_error)?;
        return Ok(None);
    }
    Ok(Some(Due {
        id,
        subject,
        refresh_token,
    }))
}

/// What the provider said about a member it still accepts: their next refresh token, and
/// who they are now. The standard lets it leave the latter out. Their role is then unknown,
/// so this does not count as its word: access lasts `CONFIRMED_FOR` from the last that does.
type Confirmation = (Option<String>, Option<Identity>);

/// Stores the provider's answer, or its refusal. Does nothing when the member was removed
/// or signed in again while the question was open.
fn record(db: &mut Locked<'_>, due: &Due, answer: Option<Confirmation>) -> Result<()> {
    let current: Option<i64> = db
        .exec_first(
            "SELECT 1 FROM accounts WHERE id=? AND refresh_token=? FOR UPDATE",
            (&due.id, &due.refresh_token),
        )
        .map_err(db_error)?;
    if current.is_none() {
        return Ok(());
    }
    let Some((refresh_token, identity)) = answer else {
        return suspend(db, &due.id);
    };
    db.exec_drop(
        "UPDATE accounts SET verified_at=COALESCE(?, verified_at), refresh_token=?, check_at=? WHERE id=?",
        (
            identity.as_ref().map(|_| unix_now()),
            refresh_token.as_ref().unwrap_or(&due.refresh_token),
            unix_now() + CHECK_SECONDS,
            &due.id,
        ),
    )
    .map_err(db_error)?;
    let Some(identity) = identity else {
        return Ok(());
    };
    agents::resume(db, &due.id)?;
    sync(db, &due.id, &identity)
}

/// `wanted`, or `wanted-2` and so on when someone has it. A new person never takes over
/// an existing member, even one with the same email address: whoever can set an address at
/// the provider could otherwise become that member.
fn unused_id(db: &mut Locked<'_>, wanted: &str) -> Result<String> {
    let taken = workflow::member_ids(db)?;
    let mut id = wanted.to_owned();
    for number in 2.. {
        // Compared without case, so nobody can pass for `admin` as `Admin`.
        let same = |other: &String| other.to_lowercase() == id.to_lowercase();
        if !taken.iter().any(same) && !is_account(db, &id)? {
            break;
        }
        id = format!("{wanted}-{number}");
    }
    Ok(id)
}
