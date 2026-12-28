//! Signing in: passwords, sessions, throttling, custom providers and the first administrator.
use super::*;

#[tokio::test]
async fn admin_api_rejects_unauthorized_requests() {
    let app = setup().await;
    let response = call(
        &app.app,
        "GET",
        "/api/admin/bootstrap",
        None,
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // The admin's copied diagnostics quote these so a report matches a server log line.
    let id = response.headers()["x-request-id"].to_str().unwrap();
    assert!(uuid::Uuid::parse_str(id).is_ok(), "{id}");
    assert_eq!(
        response.headers()["x-baddiecore-version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let response = call(
        &app.app,
        "POST",
        "/api/admin/pages",
        Some(&app.cookie),
        Some(&json!({"title":"X","slug":"/x","template_id":"homepage"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    // Admin data belongs to one signed-in member; no cache may keep a copy.
    for path in ["/api/admin/bootstrap", "/api/admin/organization"] {
        let response = call(&app.app, "GET", path, Some(&app.cookie), None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "no-store",
            "{path}"
        );
    }
    let upload = Request::post("/api/admin/media?filename=x.png")
        .header(header::COOKIE, &app.cookie)
        .body(Body::from(&b"\x89PNG\r\n\x1a\n...."[..]))
        .unwrap();
    let response = app.app.clone().oneshot(upload).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
}

/// An editor who reads "authentication required" signs in again and loses unsaved text.
#[tokio::test]
async fn a_database_failure_does_not_look_like_a_lost_sign_in() {
    let app = setup().await;
    let mut conn = app.db.admin.get_conn().unwrap();
    let name = &app.db.name;
    conn.query_drop(format!("RENAME TABLE `{name}`.sessions TO `{name}`.away"))
        .unwrap();
    let request = call(
        &app.app,
        "GET",
        "/api/admin/bootstrap",
        Some(&app.cookie),
        None::<&Value>,
    );
    let response = request.await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let error = read::<Value>(response).await["error"].to_string();
    assert!(error.contains("try again"), "{error}");
}

#[tokio::test]
async fn custom_auth_guards_cms_without_affecting_public_content() {
    use baddiecore::auth::{AuthProvider, Authorization, Editor};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    struct CustomAuth {
        allow: AtomicBool,
        calls: AtomicUsize,
    }
    impl AuthProvider for CustomAuth {
        fn routes(&self) -> Router {
            Router::new().route(
                "/api/auth/config",
                axum::routing::get(|| async {
                    axum::Json(json!({"method":"redirect", "label":"Company login"}))
                }),
            )
        }
        fn authorize<'a>(&'a self, _: &'a axum::http::HeaderMap) -> Authorization<'a> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if self.allow.load(Ordering::SeqCst) {
                    Ok(Editor {
                        id: "custom-editor".into(),
                    })
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            })
        }
    }
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(CustomAuth {
        allow: AtomicBool::new(false),
        calls: AtomicUsize::new(0),
    });
    let app = router(
        AppState::open_with_auth(&db.url, provider.clone(), memory()).unwrap(),
        dir.path(),
    );
    assert_eq!(
        call(&app, "GET", "/api/auth/config", None, None::<&Value>)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "GET", "/api/content?slug=/", None, None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        call(&app, "GET", "/api/admin/bootstrap", None, None::<&Value>)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    provider.allow.store(true, Ordering::SeqCst);
    assert_eq!(
        call(&app, "GET", "/api/admin/bootstrap", None, None::<&Value>)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/pages")
                .header(header::HOST, "cms.example")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn cms_origin_policy_uses_the_builtin_providers_transport_configuration() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    for secure in [false, true] {
        let app = router(
            AppState::open(&db.url, Some(PASSWORD.into()), secure, memory()).unwrap(),
            dir.path(),
        );
        let login = call(
            &app,
            "POST",
            "/api/login",
            None,
            Some(&json!({"username":"admin","password":PASSWORD})),
        )
        .await;
        let cookie = login.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        // The prefix stops a sibling subdomain from planting a session.
        assert_eq!(cookie.starts_with("__Host-"), secure, "{cookie}");
        for (origin, allowed) in [
            ("http://cms.example", !secure),
            ("https://cms.example", secure),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/admin/pages/home/publish")
                        .header(header::HOST, "cms.example")
                        .header(header::ORIGIN, origin)
                        .header(header::COOKIE, cookie)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(r#"{"revision":1}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                if allowed {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{origin}, secure={secure}"
            );
        }
    }
}

async fn status_as(app: &Router, cookie: &str) -> StatusCode {
    call(
        app,
        "GET",
        "/api/admin/bootstrap",
        Some(cookie),
        None::<&Value>,
    )
    .await
    .status()
}

#[tokio::test]
async fn local_accounts_sign_in_change_passwords_and_end_sessions() {
    let app = setup().await;
    let org = members(&app).await;
    for (username, password) in [("admin", "wrong-password"), ("nobody", PASSWORD)] {
        assert_eq!(
            login(&app.app, username, password).await,
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    // Members without a password cannot sign in until an administrator sets one.
    assert_eq!(
        login(&app.app, "editor", "editor-password").await,
        Err(StatusCode::UNAUTHORIZED)
    );
    let set = |id: &str, password: &str| {
        let uri = format!("/api/admin/members/{id}/password");
        let body = json!({ "password": password });
        let app = &app;
        async move { send(app, "PUT", &uri, Some(&body)).await }
    };
    assert_eq!(set("editor", "short").await, StatusCode::BAD_REQUEST);
    assert_eq!(
        set("missing", "editor-password").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        set("editor", "editor-password").await,
        StatusCode::NO_CONTENT
    );
    let editor = login(&app.app, "editor", "editor-password").await.unwrap();
    let access: Value = read(
        call(
            &app.app,
            "GET",
            "/api/admin/bootstrap",
            Some(&editor),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(access["access"]["id"], "editor");
    assert_eq!(access["access"]["role"], "editor");
    // Non-admins are refused before the password is validated or hashed.
    for password in ["taken-over", "short"] {
        assert_eq!(
            call(
                &app.app,
                "PUT",
                "/api/admin/members/admin/password",
                Some(&editor),
                Some(&json!({ "password": password })),
            )
            .await
            .status(),
            StatusCode::FORBIDDEN
        );
    }

    // Changing your own password needs the current one and ends other sessions.
    let other_editor = login(&app.app, "editor", "editor-password").await.unwrap();
    let change = |current: &str| {
        let body = json!({"current_password": current, "password": "editor-password-2"});
        let app = &app.app;
        let editor = editor.clone();
        async move {
            call(
                app,
                "POST",
                "/api/account/password",
                Some(&editor),
                Some(&body),
            )
            .await
        }
    };
    assert_eq!(
        change("wrong-password").await.status(),
        StatusCode::FORBIDDEN
    );
    let changed = change("editor-password").await;
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);
    let editor = session_cookie(&changed);
    assert_eq!(
        status_as(&app.app, &other_editor).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::OK);
    assert!(login(&app.app, "editor", "editor-password").await.is_err());

    // An administrator reset ends the member's sessions.
    assert_eq!(
        set("editor", "editor-password-3").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::UNAUTHORIZED);
    let editor = login(&app.app, "editor", "editor-password-3")
        .await
        .unwrap();

    // Expired sessions are rejected.
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    pool.get_conn()
        .unwrap()
        .exec_drop(
            "UPDATE sessions SET expires_at=0 WHERE account_id=?",
            ("editor",),
        )
        .unwrap();
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::UNAUTHORIZED);
    let editor = login(&app.app, "editor", "editor-password-3")
        .await
        .unwrap();

    // Removing a member deletes their password and sessions.
    let mut without_editor = org.clone();
    without_editor["members"] = json!(
        org["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["id"] != "editor")
            .collect::<Vec<_>>()
    );
    assert_eq!(
        send(
            &app,
            "PUT",
            "/api/admin/organization",
            Some(&without_editor)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(status_as(&app.app, &editor).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        login(&app.app, "editor", "editor-password-3").await,
        Err(StatusCode::UNAUTHORIZED)
    );

    let logout = call(
        &app.app,
        "POST",
        "/api/logout",
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        status_as(&app.app, &app.cookie).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn failed_sign_ins_are_throttled_per_account() {
    let app = setup().await;
    for _ in 0..5 {
        assert_eq!(
            login(&app.app, "admin", "wrong-password").await,
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    assert_eq!(
        login(&app.app, "admin", PASSWORD).await,
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    // Other names are unaffected, and one without an account has the same limit.
    for _ in 0..5 {
        assert_eq!(
            login(&app.app, "nobody", "wrong-password").await,
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    assert_eq!(
        login(&app.app, "nobody", "wrong-password").await,
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    assert_eq!(status_as(&app.app, &app.cookie).await, StatusCode::OK);
}

/// Failures sent by anyone else cannot lock out a browser that signed in before.
#[tokio::test]
async fn failed_sign_ins_from_elsewhere_do_not_lock_out_known_browsers() {
    let app = setup().await;
    let sign_in = |password: &str, cookie: Option<&str>| {
        let mut request = Request::post("/api/login")
            .header(header::HOST, "example.test")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        let body = json!({"username":"admin","password":password}).to_string();
        app.app
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap())
    };
    let response = sign_in(PASSWORD, None).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let device = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned())
        .find(|c| c.starts_with("baddie_device="))
        .expect("sign-in marks the browser");
    for _ in 0..5 {
        let response = sign_in("wrong-password", None).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    // Unknown browsers are locked out, as before.
    let response = sign_in(PASSWORD, None).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // The known browser still signs in, and a forged device cookie does not.
    let response = sign_in(PASSWORD, Some(&device)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (nonce, _) = device.split_once('.').unwrap();
    let forged = format!("{nonce}.{}", "A".repeat(43));
    let response = sign_in(PASSWORD, Some(&forged)).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // The known browser still has its own limit.
    for _ in 0..5 {
        let response = sign_in("wrong-password", Some(&device)).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = sign_in(PASSWORD, Some(&device)).await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn concurrent_failed_sign_ins_cannot_exceed_the_limit() {
    let app = setup().await;
    let attempts: Vec<_> = (0..40)
        .map(|_| {
            let app = app.app.clone();
            tokio::spawn(async move { login(&app, "admin", "wrong-password").await })
        })
        .collect();
    let mut results = Vec::new();
    for attempt in attempts {
        results.push(attempt.await.unwrap());
    }
    let count = |status| results.iter().filter(|r| **r == Err(status)).count();
    assert_eq!(count(StatusCode::UNAUTHORIZED), 5);
    assert_eq!(count(StatusCode::TOO_MANY_REQUESTS), 35);
    assert_eq!(
        login(&app.app, "admin", PASSWORD).await,
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
}

#[tokio::test]
async fn startup_needs_an_administrator_and_reset_admin_recovers_access() {
    let db = TestDatabase::new();
    let dir = tempfile::tempdir().unwrap();
    for password in [None, Some(String::new())] {
        assert!(AppState::open(&db.url, password, false, memory()).is_err());
    }
    assert!(baddiecore::reset_admin(&db.url, "alice", "short").is_err());
    baddiecore::reset_admin(&db.url, "alice", "alice-password").unwrap();
    let app = router(
        AppState::open(&db.url, None, false, memory()).unwrap(),
        dir.path(),
    );
    let alice = login(&app, "alice", "alice-password").await.unwrap();
    let org: Value = read(
        call(
            &app,
            "GET",
            "/api/admin/organization",
            Some(&alice),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(org["members"][0]["id"], "alice");
    assert_eq!(org["members"][0]["role"], "admin");

    // Recovery promotes an existing member and ends their sessions.
    let mut demoted = org.clone();
    demoted["members"] = json!([
        org["members"][0],
        {"id":"bob","name":"Bob","role":"editor","paths":[],"groups":[]}
    ]);
    let response = call(
        &app,
        "PUT",
        "/api/admin/organization",
        Some(&alice),
        Some(&demoted),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    baddiecore::reset_admin(&db.url, "bob", "bob-password").unwrap();
    baddiecore::reset_admin(&db.url, "alice", "alice-password-2").unwrap();
    assert_eq!(status_as(&app, &alice).await, StatusCode::UNAUTHORIZED);
    let bob = login(&app, "bob", "bob-password").await.unwrap();
    let access: Value = read(
        call(
            &app,
            "GET",
            "/api/admin/bootstrap",
            Some(&bob),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(access["access"]["role"], "admin");
}
