//! Single sign-on against an OpenID Connect provider that runs inside the test. The
//! provider checks what a real one checks: the client's secret, the redirect URI, the
//! PKCE verifier, and that each code and refresh token is used once. It can also lie,
//! which `tests/keycloak.mjs`, the same flow against a real provider, cannot.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    body::Body,
    extract::State,
    http::{Request, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use baddiecore::{AppState, auth::sso::Sso, router};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::BodyExt;
use mysql::prelude::Queryable;
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use url::Url;

mod common;
use common::TestDatabase;

const PASSWORD: &str = "test-password";
const ORIGIN: &str = "http://localhost:3000";
const SECRET: &str = "s3cret~with/odd+chars&=%";

/// Changes an ID token's claims before the provider signs them.
type Lie = fn(&mut Value);

struct Provider {
    issuer: String,
    state: Mutex<ProviderState>,
}

struct ProviderState {
    key: EcdsaKeyPair,
    /// Signs in place of `key`, while the provider still publishes `key`.
    forger: Option<EcdsaKeyPair>,
    lie: Option<Lie>,
    down: bool,
    /// Claims by subject. Removing a person disables their account.
    people: HashMap<String, Value>,
    /// Redirect URI, PKCE challenge, nonce and subject by unused code.
    codes: HashMap<String, (String, String, String, String)>,
    /// Subject by unused refresh token. Each use replaces the token.
    refresh_tokens: HashMap<String, String>,
    /// When set, refreshing waits for a notification, once the answer is decided.
    hold: Option<Arc<tokio::sync::Notify>>,
    /// How many answers waited, or still wait, for `hold`.
    held: usize,
}

fn new_key() -> EcdsaKeyPair {
    let random = SystemRandom::new();
    let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let document = EcdsaKeyPair::generate_pkcs8(alg, &random).unwrap();
    EcdsaKeyPair::from_pkcs8(alg, document.as_ref(), &random).unwrap()
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

impl Provider {
    async fn start() -> Arc<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider = Arc::new(Self {
            issuer: format!("http://{}", listener.local_addr().unwrap()),
            state: Mutex::new(ProviderState {
                key: new_key(),
                forger: None,
                lie: None,
                down: false,
                people: HashMap::new(),
                codes: HashMap::new(),
                refresh_tokens: HashMap::new(),
                hold: None,
                held: 0,
            }),
        });
        let routes = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/keys", get(keys))
            .route("/token", post(token))
            .with_state(provider.clone());
        tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        provider
    }

    fn person(&self, subject: &str, claims: Value) {
        self.lock().people.insert(subject.into(), claims);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ProviderState> {
        self.state.lock().unwrap()
    }

    /// What the provider's sign-in page does once `subject` has signed in there.
    fn approve(&self, authorize: &str, subject: &str) -> String {
        let query: HashMap<String, String> = Url::parse(authorize)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(query["client_id"], "cms");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["scope"], "openid profile email offline_access groups");
        let code = uuid::Uuid::new_v4().to_string();
        self.lock().codes.insert(
            code.clone(),
            (
                query["redirect_uri"].clone(),
                query["code_challenge"].clone(),
                query["nonce"].clone(),
                subject.into(),
            ),
        );
        format!("/api/login/callback?code={code}&state={}", query["state"])
    }
}

async fn discovery(State(provider): State<Arc<Provider>>) -> Response {
    if provider.lock().down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let at = |path: &str| format!("{}{path}", provider.issuer);
    Json(json!({
        "issuer": provider.issuer,
        "authorization_endpoint": at("/authorize?tenant=1"),
        "token_endpoint": at("/token"),
        "jwks_uri": at("/keys"),
        "scopes_supported": ["openid", "profile", "email", "groups", "offline_access"],
        "token_endpoint_auth_methods_supported": ["client_secret_post"],
    }))
    .into_response()
}

async fn keys(State(provider): State<Arc<Provider>>) -> Json<Value> {
    let state = provider.lock();
    let point = state.key.public_key().as_ref();
    Json(
        json!({"keys": [{"kty": "EC", "crv": "P-256", "kid": "now", "use": "sig",
        "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
        "y": URL_SAFE_NO_PAD.encode(&point[33..])}]}),
    )
}

async fn token(
    State(provider): State<Arc<Provider>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let response = answer(&mut provider.lock(), &provider.issuer, &form);
    let hold = provider.lock().hold.clone();
    if let Some(hold) = hold
        && form["grant_type"] == "refresh_token"
    {
        provider.lock().held += 1;
        hold.notified().await;
    }
    response
}

fn answer(state: &mut ProviderState, issuer: &str, form: &HashMap<String, String>) -> Response {
    let refuse = |error| (StatusCode::BAD_REQUEST, Json(json!({"error": error}))).into_response();
    if state.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if form["client_id"] != "cms" || form["client_secret"] != SECRET {
        return refuse("invalid_client");
    }
    let (subject, nonce) = if form["grant_type"] == "refresh_token" {
        let Some(subject) = state.refresh_tokens.remove(&form["refresh_token"]) else {
            return refuse("invalid_grant");
        };
        (subject, None)
    } else {
        let Some((redirect_uri, challenge, nonce, subject)) = state.codes.remove(&form["code"])
        else {
            return refuse("invalid_grant");
        };
        let verified = URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"])) == challenge;
        if !verified || form["redirect_uri"] != redirect_uri {
            return refuse("invalid_grant");
        }
        (subject, Some(nonce))
    };
    let Some(person) = state.people.get(&subject) else {
        return refuse("invalid_grant");
    };
    let mut claims = person.clone();
    claims["iss"] = json!(issuer);
    claims["aud"] = json!("cms");
    claims["sub"] = json!(subject);
    claims["iat"] = json!(now());
    claims["exp"] = json!(now() + 300);
    if let Some(nonce) = nonce {
        claims["nonce"] = json!(nonce);
    }
    if let Some(lie) = state.lie {
        lie(&mut claims);
    }
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let signed = format!(
        "{}.{}",
        part(&json!({"alg": "ES256", "kid": "now"})),
        part(&claims)
    );
    let signature = state
        .forger
        .as_ref()
        .unwrap_or(&state.key)
        .sign(&SystemRandom::new(), signed.as_bytes())
        .unwrap();
    let id_token = format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature));
    let refresh_token = uuid::Uuid::new_v4().to_string();
    state.refresh_tokens.insert(refresh_token.clone(), subject);
    Json(json!({"id_token": id_token, "refresh_token": refresh_token,
        "access_token": "unused", "token_type": "Bearer"}))
    .into_response()
}

struct Cms {
    app: Router,
    state: AppState,
    db: TestDatabase,
    provider: Arc<Provider>,
    _dir: tempfile::TempDir,
}

fn settings(issuer: &str) -> impl Fn(&str) -> Option<String> {
    let issuer = issuer.to_owned();
    move |name| {
        Some(match name {
            "BADDIE_ORIGIN" => ORIGIN.into(),
            "BADDIE_OIDC_ISSUER" => issuer.clone(),
            "BADDIE_OIDC_CLIENT_ID" => "cms".into(),
            "BADDIE_OIDC_CLIENT_SECRET" => SECRET.into(),
            "BADDIE_OIDC_ADMINS" => "cms-admins".into(),
            "BADDIE_OIDC_REVIEWERS" => "cms-reviewers, desk".into(),
            "BADDIE_OIDC_EDITORS" => "cms-editors".into(),
            _ => return None,
        })
    }
}

fn open(db: &TestDatabase, sso: Option<Sso>) -> AppState {
    let media = Arc::new(object_store::memory::InMemory::new());
    AppState::open_with_sso(&db.url, Some(PASSWORD.into()), false, media, sso)
        .unwrap()
        .with_mcp(true)
}

impl Cms {
    async fn start() -> Self {
        let provider = Provider::start().await;
        let db = TestDatabase::new();
        let sso = Sso::new(settings(&provider.issuer)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let state = open(&db, sso);
        Self {
            app: router(state.clone(), dir.path()),
            state,
            db,
            provider,
            _dir: dir,
        }
    }

    async fn call(&self, method: &str, uri: &str, cookie: &str, body: Option<Value>) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "localhost:3000")
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
            .unwrap();
        self.app.clone().oneshot(request).await.unwrap()
    }

    async fn get(&self, uri: &str, cookie: &str) -> Response {
        self.call("GET", uri, cookie, None).await
    }

    /// Starts a sign-in: the provider's address and this browser's attempt cookie.
    async fn begin(&self) -> (String, String) {
        let response = self.get("/api/login", "").await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        (
            location(&response),
            cookie(&response, "baddie_sign_on").unwrap(),
        )
    }

    /// Signs in as `subject`: the session cookie, or the code of the message shown.
    async fn sign_in(&self, subject: &str) -> Result<String, String> {
        let (authorize, attempt) = self.begin().await;
        let back = self.provider.approve(&authorize, subject);
        outcome(&self.get(&back, &attempt).await)
    }

    async fn local_admin(&self) -> String {
        let body = json!({"username": "admin", "password": PASSWORD});
        let response = self.call("POST", "/api/login", "", Some(body)).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        cookie(&response, "baddie_session").unwrap()
    }

    /// The member the session belongs to.
    async fn access(&self, session: &str) -> Result<Value, StatusCode> {
        let response = self.get("/api/admin/overview", session).await;
        match response.status() {
            StatusCode::OK => Ok(body(response).await["access"].take()),
            status => Err(status),
        }
    }
}

impl Cms {
    fn sql(&self, statement: &str) {
        let mut conn = self.db.admin.get_conn().unwrap();
        conn.query_drop(format!("USE `{}`", self.db.name)).unwrap();
        conn.query_drop(statement).unwrap();
    }

    /// How many agents a version from before single sign-on would let in: it checks only
    /// that the token has not expired.
    fn agents_open_to_older_versions(&self) -> i64 {
        let mut conn = self.db.admin.get_conn().unwrap();
        conn.query_drop(format!("USE `{}`", self.db.name)).unwrap();
        conn.query_first("SELECT COUNT(*) FROM agent_tokens WHERE expires_at>UNIX_TIMESTAMP()")
            .unwrap()
            .unwrap()
    }

    /// Lets an hour pass, and the server ask the provider about its members.
    async fn an_hour_later(&self) -> usize {
        self.sql("UPDATE accounts SET check_at=1 WHERE check_at IS NOT NULL");
        self.state.confirm_due_members().await.unwrap()
    }

    /// Connects an agent that acts as the session's member.
    async fn connect_agent(&self, session: &str) -> String {
        let token = json!({"name": "Agent", "write": true, "days": 90});
        let response = self
            .call("POST", "/api/admin/agents", session, Some(token))
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        body(response).await["token"].as_str().unwrap().into()
    }

    async fn agent_works(&self, token: &str) -> bool {
        let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let request = Request::post("/mcp")
            .header(header::HOST, "localhost:3000")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-11-25")
            .body(Body::from(ping.to_string()))
            .unwrap();
        match self.app.clone().oneshot(request).await.unwrap().status() {
            StatusCode::OK => true,
            StatusCode::UNAUTHORIZED => false,
            status => panic!("{status}"),
        }
    }

    async fn organization(&self, admin: &str) -> Value {
        body(self.get("/api/admin/organization", admin).await).await
    }

    async fn save_organization(&self, admin: &str, value: Value) -> Response {
        self.call("PUT", "/api/admin/organization", admin, Some(value))
            .await
    }
}

async fn body(response: Response) -> Value {
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

fn location(response: &Response) -> String {
    response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .into()
}

/// The `name=value` pair the response sets, unless it clears the cookie.
fn cookie(response: &Response, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .find(|pair| pair.starts_with(&format!("{name}=")) && !pair.ends_with('='))
        .map(str::to_owned)
}

fn outcome(response: &Response) -> Result<String, String> {
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let to = location(response);
    match to.strip_prefix("/admin?auth_error=") {
        Some(error) => {
            assert!(cookie(response, "baddie_session").is_none());
            Err(error.into())
        }
        None => {
            assert_eq!(to, "/admin");
            Ok(cookie(response, "baddie_session").unwrap())
        }
    }
}

fn anna(groups: &[&str]) -> Value {
    json!({"name": "Anna Holm", "preferred_username": "anna@example.com", "groups": groups})
}

#[tokio::test]
async fn people_sign_in_through_the_provider_with_the_role_their_groups_give() {
    let cms = Cms::start().await;
    let config = body(cms.get("/api/auth/config", "").await).await;
    assert_eq!(
        config,
        json!({"method": "password", "single_sign_on": "Sign in with your work account"})
    );
    for (groups, role) in [
        (&["staff", "cms-editors"][..], "editor"),
        (&["cms-editors", "desk"], "reviewer"),
        (&["desk", "cms-admins"], "admin"),
    ] {
        cms.provider.person("a1", anna(groups));
        let session = cms.sign_in("a1").await.unwrap();
        let access = cms.access(&session).await.unwrap();
        assert_eq!(access["id"], "anna@example.com");
        assert_eq!(access["role"], role);
    }
    let organization = cms
        .get("/api/admin/organization", &cms.local_admin().await)
        .await;
    let members = body(organization).await["members"].take();
    assert_eq!(members.as_array().unwrap().len(), 2, "{members}");
    assert_eq!(members[1]["name"], "Anna Holm");

    // The provider knows them, but nothing says they may enter.
    for groups in [&["staff"][..], &[]] {
        cms.provider.person("b2", anna(groups));
        assert_eq!(cms.sign_in("b2").await.unwrap_err(), "access");
    }
}

#[tokio::test]
async fn a_name_or_address_never_opens_an_existing_account() {
    let cms = Cms::start().await;
    let named = |name: &str| json!({"preferred_username": name, "groups": ["cms-editors"]});
    for (subject, name, id) in [
        ("x1", "admin", "admin-2"),
        ("x2", "ADMIN", "ADMIN-3"),
        ("x3", "anna@example.com", "anna@example.com"),
        ("x4", "anna@example.com", "anna@example.com-2"),
        ("x5", "bad\u{0}name", "x5"),
    ] {
        cms.provider.person(subject, named(name));
        let session = cms.sign_in(subject).await.unwrap();
        let access = cms.access(&session).await.unwrap();
        assert_eq!(
            (&access["id"], &access["role"]),
            (&json!(id), &json!("editor"))
        );
    }
    // A new address changes nothing about whose account it is.
    cms.provider.person("x3", named("admin"));
    let session = cms.sign_in("x3").await.unwrap();
    assert_eq!(
        cms.access(&session).await.unwrap()["id"],
        "anna@example.com"
    );
    // Members without a password cannot use the password form, nor learn why.
    for password in ["", "test-password"] {
        let body = json!({"username": "anna@example.com", "password": password});
        let response = cms.call("POST", "/api/login", "", Some(body)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn replayed_and_borrowed_sign_ins_fail() {
    let cms = Cms::start().await;
    cms.provider.person("a1", anna(&["cms-admins"]));
    let (authorize, attempt) = cms.begin().await;
    let back = cms.provider.approve(&authorize, "a1");

    // Another browser has no attempt, or its own: this link signs nobody else in.
    let (_, other) = cms.begin().await;
    for cookie in ["", "baddie_sign_on=", &other] {
        let response = cms.get(&back, cookie).await;
        assert_eq!(outcome(&response).unwrap_err(), "attempt");
    }
    // The refusals above spent nothing, so the right browser still gets in, once.
    let response = cms.get(&back, &attempt).await;
    assert!(outcome(&response).is_ok());
    let cookies = response.headers().get_all(header::SET_COOKIE);
    assert!(cookies.iter().any(|cookie| {
        let cookie = cookie.to_str().unwrap();
        cookie.starts_with("baddie_sign_on=;") && cookie.contains("Max-Age=0")
    }));
    assert_eq!(
        outcome(&cms.get(&back, &attempt).await).unwrap_err(),
        "attempt"
    );

    // A fresh code from someone else's sign-in, put into this browser's attempt.
    let (mine, attempt) = cms.begin().await;
    let (theirs, _) = cms.begin().await;
    let stolen = cms.provider.approve(&theirs, "a1");
    let code = stolen.split('&').next().unwrap();
    let state = cms.provider.approve(&mine, "a1");
    let state = state.split('&').nth(1).unwrap();
    let response = cms.get(&format!("{code}&{state}"), &attempt).await;
    assert_eq!(outcome(&response).unwrap_err(), "attempt");

    // The provider's own refusal, and an answer that names another provider.
    let (_, attempt) = cms.begin().await;
    for extra in ["error=access_denied", "code=x&iss=https://evil.example"] {
        let (authorize, attempt) = cms.begin().await;
        let back = cms.provider.approve(&authorize, "a1");
        let state = back.split('&').nth(1).unwrap();
        let response = cms
            .get(&format!("/api/login/callback?{state}&{extra}"), &attempt)
            .await;
        assert_eq!(outcome(&response).unwrap_err(), "attempt");
    }
    let response = cms.get("/api/login/callback", &attempt).await;
    assert_eq!(outcome(&response).unwrap_err(), "attempt");
}

#[tokio::test]
async fn forged_and_expired_id_tokens_fail() {
    let cms = Cms::start().await;
    cms.provider.person("a1", anna(&["cms-admins"]));
    let lies: [Lie; 5] = [
        |claims| claims["exp"] = json!(now() - 120),
        |claims| claims["iss"] = json!("https://evil.example"),
        |claims| claims["aud"] = json!("another-app"),
        |claims| claims["nonce"] = json!("from an earlier sign-in"),
        |claims| claims["sub"] = Value::Null,
    ];
    for lie in lies {
        cms.provider.lock().lie = Some(lie);
        assert_eq!(cms.sign_in("a1").await.unwrap_err(), "provider");
    }
    cms.provider.lock().lie = None;
    cms.provider.lock().forger = Some(new_key());
    assert_eq!(cms.sign_in("a1").await.unwrap_err(), "provider");
    // The provider may move to that key at any time by publishing it.
    {
        let mut state = cms.provider.lock();
        state.key = state.forger.take().unwrap();
    }
    assert!(cms.sign_in("a1").await.is_ok());
}

#[tokio::test]
async fn local_accounts_still_work_when_the_provider_does_not() {
    let cms = Cms::start().await;
    cms.provider.lock().down = true;
    let response = cms.get("/api/login", "").await;
    assert_eq!(outcome(&response).unwrap_err(), "provider");
    let admin = cms.local_admin().await;
    assert_eq!(cms.access(&admin).await.unwrap()["role"], "admin");

    // A sign-in that was under way when the provider went down.
    let cms = Cms::start().await;
    let (authorize, attempt) = cms.begin().await;
    let back = cms.provider.approve(&authorize, "a1");
    cms.provider.lock().down = true;
    let response = cms.get(&back, &attempt).await;
    assert_eq!(outcome(&response).unwrap_err(), "provider");
}

#[tokio::test]
async fn a_password_reset_turns_a_single_sign_on_member_into_a_local_one() {
    let cms = Cms::start().await;
    cms.provider.person("a1", anna(&["cms-editors"]));
    let session = cms.sign_in("a1").await.unwrap();
    let (url, id) = (cms.db.url.clone(), "anna@example.com");
    tokio::task::spawn_blocking(move || baddiecore::reset_admin(&url, id, "recovered-now"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cms.access(&session).await, Err(StatusCode::UNAUTHORIZED));
    let body = json!({"username": id, "password": "recovered-now"});
    let response = cms.call("POST", "/api/login", "", Some(body)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // The same person's single sign-on is now someone new, not this administrator.
    let session = cms.sign_in("a1").await.unwrap();
    let access = cms.access(&session).await.unwrap();
    assert_eq!(access["id"], "anna@example.com-2");
    assert_eq!(access["role"], "editor");
}

#[tokio::test]
async fn groups_may_follow_the_provider_or_stay_with_administrators() {
    let cms = Cms::start().await;
    let admin = cms.local_admin().await;
    cms.provider
        .person("a1", anna(&["cms-editors", "news-desk"]));
    let session = cms.sign_in("a1").await.unwrap();
    assert_eq!(cms.access(&session).await.unwrap()["paths"], json!([]));

    let mut org = cms.organization(&admin).await;
    org["groups"] = json!([
        {"id": "news", "name": "News", "paths": ["/news"], "provider_group": "news-desk"},
        {"id": "jobs", "name": "Jobs", "paths": ["/jobs"], "provider_group": "hr"},
        {"id": "events", "name": "Events", "paths": ["/events"]},
    ]);
    org["members"][1]["groups"] = json!(["events", "jobs"]);
    org["members"][1]["paths"] = json!(["/about"]);
    assert_eq!(
        cms.save_organization(&admin, org).await.status(),
        StatusCode::OK
    );
    assert_eq!(cms.an_hour_later().await, 1);
    let paths = cms.access(&session).await.unwrap()["paths"].take();
    assert_eq!(paths, json!(["/about", "/news", "/events"]));

    // Nothing changed, so an administrator's open form is still current.
    let before = cms.organization(&admin).await["revision"].take();
    assert_eq!(cms.an_hour_later().await, 1);
    assert_eq!(cms.organization(&admin).await["revision"], before);

    cms.provider.person("a1", anna(&["cms-reviewers"]));
    assert_eq!(cms.an_hour_later().await, 1);
    let access = cms.access(&session).await.unwrap();
    assert_eq!(access["role"], "reviewer");
    assert_eq!(access["paths"], json!(["/about", "/events"]));
}

#[tokio::test]
async fn leaving_ends_sessions_and_agents_within_the_hour() {
    let cms = Cms::start().await;
    let admin = cms.local_admin().await;
    cms.provider.person("a1", anna(&["cms-editors"]));
    let session = cms.sign_in("a1").await.unwrap();
    let agent = cms.connect_agent(&session).await;
    for _ in 0..3 {
        assert_eq!(cms.an_hour_later().await, 1);
        assert!(cms.agent_works(&agent).await && cms.access(&session).await.is_ok());
    }
    // Between checks nobody is asked about.
    assert_eq!(cms.state.confirm_due_members().await, Ok(0));

    let left: [fn(&Cms); 2] = [
        // The account was closed.
        |cms| drop(cms.provider.lock().people.remove("a1")),
        // The account exists, but lost its CMS group.
        |cms| cms.provider.person("a1", anna(&["staff"])),
    ];
    for leave in left {
        cms.provider.person("a1", anna(&["cms-editors"]));
        let session = cms.sign_in("a1").await.unwrap();
        // The agent from before works again, without connecting it anew.
        assert!(cms.agent_works(&agent).await);
        leave(&cms);
        assert!(cms.access(&session).await.is_ok());
        assert_eq!(cms.an_hour_later().await, 0);
        assert_eq!(cms.access(&session).await, Err(StatusCode::UNAUTHORIZED));
        assert!(!cms.agent_works(&agent).await);
        assert_eq!(cms.agents_open_to_older_versions(), 0);
        // Connecting another agent clears expired ones away, but not paused ones.
        cms.connect_agent(&admin).await;
        cms.sql("DELETE FROM agent_tokens WHERE member_id='admin'");
        let org = cms.organization(&admin).await;
        assert_eq!(
            org["single_sign_on"],
            json!([{"id": "anna@example.com", "confirmed_at": null}])
        );
    }

    // A refused sign-in ends what is open elsewhere at once.
    cms.provider.person("a1", anna(&["cms-editors"]));
    let session = cms.sign_in("a1").await.unwrap();
    cms.provider.person("a1", anna(&["staff"]));
    assert_eq!(cms.sign_in("a1").await.unwrap_err(), "access");
    assert_eq!(cms.access(&session).await, Err(StatusCode::UNAUTHORIZED));
    assert!(!cms.agent_works(&agent).await);
    // Local accounts were never the provider's business.
    assert!(cms.access(&admin).await.is_ok());
}

#[tokio::test]
async fn an_outage_interrupts_nobody_for_twelve_hours() {
    let cms = Cms::start().await;
    cms.provider.person("a1", anna(&["cms-editors"]));
    let session = cms.sign_in("a1").await.unwrap();
    let agent = cms.connect_agent(&session).await;
    cms.provider.lock().down = true;
    assert_eq!(cms.an_hour_later().await, 0);
    assert!(cms.access(&session).await.is_ok() && cms.agent_works(&agent).await);
    // A provider that answers with nonsense is not one that refuses.
    cms.provider.lock().down = false;
    cms.provider.lock().lie = Some(|claims| claims["sub"] = json!("someone else"));
    assert_eq!(cms.an_hour_later().await, 0);
    assert!(cms.access(&session).await.is_ok());
    // Its next refresh token still counts, so one bad answer does not end access.
    cms.provider.lock().lie = None;
    assert_eq!(cms.an_hour_later().await, 1);

    // Without a usable ID token the role is unknown, so the 12 hours keep running.
    cms.sql("UPDATE accounts SET verified_at=UNIX_TIMESTAMP()-6*3600 WHERE issuer IS NOT NULL");
    cms.provider.lock().forger = Some(new_key());
    assert_eq!(cms.an_hour_later().await, 0);
    let org = cms.organization(&cms.local_admin().await).await;
    let confirmed_at = org["single_sign_on"][0]["confirmed_at"].as_i64().unwrap();
    assert!((now() - confirmed_at - 6 * 3600).abs() < 60);

    cms.sql("UPDATE accounts SET verified_at=UNIX_TIMESTAMP()-12*3600+60 WHERE issuer IS NOT NULL");
    assert!(cms.access(&session).await.is_ok() && cms.agent_works(&agent).await);
    cms.sql("UPDATE accounts SET verified_at=UNIX_TIMESTAMP()-12*3600-60 WHERE issuer IS NOT NULL");
    assert_eq!(cms.access(&session).await, Err(StatusCode::UNAUTHORIZED));
    assert!(!cms.agent_works(&agent).await);
    assert_eq!(cms.state.confirm_due_members().await, Ok(0));
    assert_eq!(cms.agents_open_to_older_versions(), 0);

    // Once the provider answers again, the agent goes on without a new sign-in.
    cms.provider.lock().forger = None;
    assert_eq!(cms.an_hour_later().await, 1);
    assert!(cms.agent_works(&agent).await);
}

/// The provider refuses a refresh token that was used before, so asking twice ends access.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn servers_that_share_a_database_ask_about_each_member_once() {
    let cms = Cms::start().await;
    for n in 0..10 {
        let subject = format!("a{n}");
        cms.provider.person(&subject, anna(&["cms-editors"]));
        cms.sign_in(&subject).await.unwrap();
    }
    let other = open(&cms.db, Sso::new(settings(&cms.provider.issuer)).unwrap());
    for _ in 0..2 {
        cms.sql("UPDATE accounts SET check_at=1 WHERE check_at IS NOT NULL");
        let (one, two) = tokio::join!(cms.state.confirm_due_members(), other.confirm_due_members());
        assert_eq!(one.unwrap() + two.unwrap(), 10);
    }
}

#[tokio::test]
async fn an_old_answer_changes_nothing_after_a_new_sign_in_or_a_removal() {
    let cms = Cms::start().await;
    let admin = cms.local_admin().await;
    let hold = Arc::new(tokio::sync::Notify::new());
    cms.provider.lock().hold = Some(hold.clone());
    // Starts a check, up to where the provider has decided but not yet answered.
    let ask = |cms: &Cms| {
        cms.sql("UPDATE accounts SET check_at=1 WHERE check_at IS NOT NULL");
        let state = cms.state.clone();
        tokio::spawn(async move { state.confirm_due_members().await })
    };
    let decided = async |answers| {
        while cms.provider.lock().held < answers {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };

    // Refused, but meanwhile the person signs in with a restored account.
    cms.provider.person("a1", anna(&["cms-editors"]));
    cms.sign_in("a1").await.unwrap();
    cms.provider.lock().people.clear();
    let asking = ask(&cms);
    decided(1).await;
    cms.provider.person("a1", anna(&["cms-editors"]));
    let session = cms.sign_in("a1").await.unwrap();
    hold.notify_one();
    asking.await.unwrap().unwrap();
    assert!(cms.access(&session).await.is_ok());

    // Confirmed, but meanwhile an administrator removed the member.
    let asking = ask(&cms);
    decided(2).await;
    let mut org = cms.organization(&admin).await;
    org["members"].as_array_mut().unwrap().remove(1);
    assert_eq!(
        cms.save_organization(&admin, org).await.status(),
        StatusCode::OK
    );
    hold.notify_one();
    asking.await.unwrap().unwrap();
    let org = cms.organization(&admin).await;
    assert_eq!(org["members"].as_array().unwrap().len(), 1);
    assert_eq!(org["single_sign_on"], json!([]));
    assert_eq!(cms.access(&session).await, Err(StatusCode::UNAUTHORIZED));
}

#[tokio::test]
async fn an_administrator_with_a_password_always_remains() {
    let cms = Cms::start().await;
    cms.provider.person("a1", anna(&["cms-admins"]));
    let session = cms.sign_in("a1").await.unwrap();
    let org = cms.organization(&session).await;
    for change in [
        |org: &mut Value| drop(org["members"].as_array_mut().unwrap().remove(0)),
        |org: &mut Value| org["members"][0]["role"] = json!("editor"),
    ] {
        let mut org = org.clone();
        change(&mut org);
        let response = cms.save_organization(&session, org).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    cms.local_admin().await;
}

#[tokio::test]
async fn turning_single_sign_on_off_ends_its_sessions() {
    let cms = Cms::start().await;
    cms.provider.person("a1", anna(&["cms-editors"]));
    let session = cms.sign_in("a1").await.unwrap();
    let agent = cms.connect_agent(&session).await;
    // A restart with the same provider keeps everyone signed in.
    let sso = Sso::new(settings(&cms.provider.issuer)).unwrap();
    open(&cms.db, sso);
    assert!(cms.access(&session).await.is_ok());
    open(&cms.db, None);
    assert_eq!(cms.access(&session).await, Err(StatusCode::UNAUTHORIZED));
    assert!(!cms.agent_works(&agent).await);
    assert_eq!(cms.agents_open_to_older_versions(), 0);
    let off = router(open(&cms.db, None), cms._dir.path());
    let request = Request::get("/api/login").body(Body::empty()).unwrap();
    let response = off.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[test]
fn settings_that_cannot_work_stop_the_server() {
    let with = |changes: &[(&'static str, &'static str)]| {
        let base = settings("https://id.example");
        let changes: HashMap<_, _> = changes.iter().copied().collect();
        Sso::new(move |name| match changes.get(name) {
            Some(value) => Some(value.to_string()),
            None => base(name),
        })
        .map(|sso| sso.is_some())
    };
    assert_eq!(Sso::new(|_| None).map(|sso| sso.is_some()), Ok(false));
    let empty = Sso::new(|_| Some(" ".into()));
    assert_eq!(empty.map(|sso| sso.is_some()), Ok(false));
    assert_eq!(with(&[]), Ok(true));
    assert_eq!(
        with(&[("BADDIE_OIDC_ADMINS", ""), ("BADDIE_OIDC_REVIEWERS", "")]),
        Ok(true)
    );
    for bad in [
        &[("BADDIE_OIDC_ISSUER", "")][..],
        &[("BADDIE_OIDC_CLIENT_ID", "")],
        &[("BADDIE_OIDC_CLIENT_SECRET", "")],
        &[("BADDIE_OIDC_ISSUER", "http://id.example")],
        &[("BADDIE_OIDC_ISSUER", "http://localhost.evil.example")],
        &[("BADDIE_OIDC_ISSUER", "id.example")],
        &[("BADDIE_ORIGIN", "")],
        &[("BADDIE_ORIGIN", "http://cms.example")],
        &[
            ("BADDIE_OIDC_ADMINS", ""),
            ("BADDIE_OIDC_REVIEWERS", " , "),
            ("BADDIE_OIDC_EDITORS", ""),
        ],
    ] {
        assert!(with(bad).is_err(), "{bad:?}");
    }
}
