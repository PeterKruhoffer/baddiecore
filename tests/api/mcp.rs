//! `/mcp`: how agents sign in, and what their tools may do.
use super::*;

/// Gives `member` a password and returns its session.
async fn sign_in_as(app: &TestApp, member: &str) -> String {
    let uri = format!("/api/admin/members/{member}/password");
    let status = send(
        app,
        "PUT",
        &uri,
        Some(&json!({"password": "a-new-password"})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    login(&app.app, member, "a-new-password").await.unwrap()
}

async fn tool_names(app: &TestApp, token: &str) -> Vec<String> {
    let (_, body) = mcp(app, token, "tools/list", json!({})).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn form(app: &TestApp, uri: &str, fields: &[(&str, &str)]) -> (StatusCode, Value) {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let request = Request::post(uri)
        .header(header::HOST, "example.test")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    let response = app.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = body_bytes(response).await;
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn agents_sign_in_through_the_browser_as_one_member() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let app = mcp_setup().await;
    members(&app).await;
    let editor = sign_in_as(&app, "editor").await;

    // An app starts from the URL alone: 401, then the documents it points to.
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let response = call(&app.app, "POST", "/mcp", None, Some(&request)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let resource = "/.well-known/oauth-protected-resource/mcp";
    assert_eq!(
        response.headers()[header::WWW_AUTHENTICATE],
        format!("Bearer resource_metadata=\"http://example.test{resource}\"")
    );
    let found: Value = read(call(&app.app, "GET", resource, None, None::<&Value>).await).await;
    assert_eq!(found["resource"], "http://example.test/mcp");
    assert_eq!(found["authorization_servers"][0], "http://example.test");
    let uri = "/.well-known/oauth-authorization-server";
    let found: Value = read(call(&app.app, "GET", uri, None, None::<&Value>).await).await;
    assert_eq!(
        found["authorization_endpoint"],
        "http://example.test/admin/connect"
    );

    let registration = json!({"client_name": "Agent", "redirect_uris": ["http://localhost:1/cb"]});
    let response = call(
        &app.app,
        "POST",
        "/api/oauth/register",
        None,
        Some(&registration),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let client: Value = read(response).await;
    let client_id = client["client_id"].as_str().unwrap();

    let verifier = "a-verifier-of-at-least-forty-three-characters-0";
    let approval = json!({
        "approve": true, "write": false, "client_id": client_id, "response_type": "code",
        "redirect_uri": "http://localhost:5000/cb", "state": "s&1", "code_challenge_method": "S256",
        "code_challenge": URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
        "resource": "http://example.test/mcp",
    });
    let approve = |cookie: Option<String>, change: Value| {
        let mut body = approval.clone();
        for (key, value) in change.as_object().unwrap() {
            body[key] = value.clone();
        }
        let app = &app;
        async move {
            let uri = "/api/admin/agents/approve";
            call(&app.app, "POST", uri, cookie.as_deref(), Some(&body)).await
        }
    };
    let answer = |response: axum::response::Response| async {
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = read(response).await;
        let url = url::Url::parse(body["redirect_url"].as_str().unwrap()).unwrap();
        assert!(url.as_str().starts_with("http://localhost:5000/cb?"));
        url.query_pairs()
            .into_owned()
            .collect::<std::collections::HashMap<String, String>>()
    };
    assert_eq!(
        approve(None, json!({})).await.status(),
        StatusCode::UNAUTHORIZED
    );
    for wrong in [
        json!({"redirect_uri": "http://localhost:5000/other"}),
        json!({"redirect_uri": "https://evil.example/cb"}),
        json!({"resource": "https://other.example/mcp"}),
        json!({"code_challenge_method": "plain"}),
        json!({"client_id": "made-up"}),
    ] {
        let status = approve(Some(editor.clone()), wrong.clone()).await.status();
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    }
    let denied = answer(approve(Some(editor.clone()), json!({"approve": false})).await).await;
    assert_eq!(denied["error"], "access_denied");
    assert!(!denied.contains_key("code"));

    let trade = |code: String, verifier: &'static str, redirect: &'static str| {
        let app = &app;
        async move {
            let fields = [
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", client_id),
                ("redirect_uri", redirect),
                ("code_verifier", verifier),
            ];
            form(app, "/api/oauth/token", &fields).await
        }
    };
    let redirect = "http://localhost:5000/cb";
    // A wrong verifier or address fails, and uses the code up.
    for (bad_verifier, bad_redirect) in [
        ("another-verifier-of-forty-three-characters-000", redirect),
        (verifier, "http://localhost:1/cb"),
    ] {
        let sent = answer(approve(Some(editor.clone()), json!({})).await).await;
        let code = sent["code"].clone();
        let (status, body) = trade(code.clone(), bad_verifier, bad_redirect).await;
        assert_eq!(
            (status, &body["error"]),
            (StatusCode::BAD_REQUEST, &json!("invalid_grant"))
        );
        let (status, _) = trade(code, verifier, redirect).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let sent = answer(approve(Some(editor.clone()), json!({})).await).await;
    assert_eq!(
        (sent["state"].as_str(), sent["iss"].as_str()),
        ("s&1", "http://example.test")
    );
    let (status, body) = trade(sent["code"].clone(), verifier, redirect).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["scope"], "read");
    let token = body["access_token"].as_str().unwrap().to_owned();
    let (status, _) = trade(sent["code"].clone(), verifier, redirect).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The agent is the editor, read-only: it sees no write tools and cannot call one.
    let site = tool(&app, &token, "get_site", json!({})).await.unwrap();
    assert_eq!(site["you"]["id"], "editor");
    let names = tool_names(&app, &token).await;
    assert!(names.contains(&"get_page".into()) && !names.contains(&"set_fields".into()));
    let page = json!({"title": "X", "slug": "/news/x", "template_id": "homepage"});
    let error = tool(&app, &token, "create_page", page).await.unwrap_err();
    assert!(error.contains("read-only"), "{error}");
    // Agent tokens and admin sessions do not stand in for one another.
    let uri = "/api/admin/bootstrap";
    assert_eq!(
        key_call(&app.app, "GET", uri, &token, None).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let response = call(&app.app, "POST", "/mcp", Some(&editor), Some(&request)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // The app signs itself out.
    assert_eq!(
        form(&app, "/api/oauth/revoke", &[("token", &token)])
            .await
            .0,
        StatusCode::OK
    );
    let (status, _) = mcp(&app, &token, "tools/list", json!({})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn agents_are_listed_and_disconnected_by_their_member_or_an_admin() {
    let app = mcp_setup().await;
    let mut org = members(&app).await;
    let editor = sign_in_as(&app, "editor").await;
    let agents = |cookie: String| {
        let app = &app;
        async move {
            let uri = "/api/admin/agents";
            let body: Value =
                read(call(&app.app, "GET", uri, Some(&cookie), None::<&Value>).await).await;
            assert_eq!(body["url"], "http://example.test/mcp");
            body["agents"].as_array().unwrap().clone()
        }
    };
    let works = |token: String| {
        let app = &app;
        async move { mcp(app, &token, "tools/list", json!({})).await.0 == StatusCode::OK }
    };
    let admin_token = agent_token(&app, &app.cookie, true).await;
    let editor_token = agent_token(&app, &editor, true).await;
    let too_long = json!({"name": "CI", "write": true, "days": 91});
    assert_eq!(
        send(&app, "POST", "/api/admin/agents", Some(&too_long)).await,
        StatusCode::BAD_REQUEST
    );
    let own = agents(editor.clone()).await;
    assert_eq!(own.len(), 1);
    assert_eq!(own[0]["member_id"], "editor");
    let all = agents(app.cookie.clone()).await;
    assert_eq!(all.len(), 2);
    let admins = all.iter().find(|a| a["member_id"] == "admin").unwrap();
    let uri = format!("/api/admin/agents/{}", admins["id"].as_str().unwrap());
    let response = call(&app.app, "DELETE", &uri, Some(&editor), None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(works(admin_token.clone()).await);
    let uri = format!("/api/admin/agents/{}", own[0]["id"].as_str().unwrap());
    assert_eq!(
        send(&app, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
    assert!(!works(editor_token).await);

    // A role change applies to the next call.
    let token = agent_token(&app, &editor, true).await;
    assert!(
        !tool_names(&app, &token)
            .await
            .contains(&"save_template".into())
    );
    org["members"][1]["role"] = json!("admin");
    org = admin_call(&app, "PUT", "/api/admin/organization", Some(org)).await;
    assert!(
        tool_names(&app, &token)
            .await
            .contains(&"save_template".into())
    );

    // A new password, or leaving the organization, disconnects the member's agents.
    sign_in_as(&app, "editor").await;
    assert!(!works(token).await);
    let editor = login(&app.app, "editor", "a-new-password").await.unwrap();
    let token = agent_token(&app, &editor, true).await;
    org["members"].as_array_mut().unwrap().remove(1);
    admin_call(&app, "PUT", "/api/admin/organization", Some(org)).await;
    assert!(!works(token).await);
    assert!(works(admin_token).await);
}

#[tokio::test]
async fn agents_draft_and_submit_only_within_their_grants_and_never_publish() {
    let app = mcp_setup().await;
    members(&app).await;
    create_test_page(&app, "/private").await;
    let editor = sign_in_as(&app, "editor").await;
    let token = agent_token(&app, &editor, true).await;
    let run = |name: &'static str, arguments: Value| tool(&app, &token, name, arguments);

    let new = json!({"title": "Hours", "slug": "/news/hours", "template_id": "homepage"});
    let created = run("create_page", new).await.unwrap();
    let site = run("get_site", json!({})).await.unwrap();
    let pages = site["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1, "pages outside the grants are left out");
    assert_eq!(pages[0]["status"], "never_published");
    for (name, arguments) in [
        ("get_page", json!({"page": "/private"})),
        ("get_history", json!({"page": "/private"})),
        ("preview_link", json!({"page": "/private"})),
        (
            "create_page",
            json!({"title": "X", "slug": "/elsewhere", "template_id": "homepage"}),
        ),
    ] {
        let error = run(name, arguments).await.unwrap_err();
        assert!(error.contains("Permission denied"), "{name}: {error}");
    }

    // Read, change and send the whole page back, with rich text as a document.
    let mut page = run("get_page", json!({"page": "/news/hours"}))
        .await
        .unwrap()["page"]
        .take();
    page["components"] = json!([{"id": "a", "type_id": "text", "region": "main", "fields": {
        "title": "Opening hours",
        "body": {"type": "doc", "content": [{"type": "paragraph", "content": [
            {"type": "text", "text": "Open until "},
            {"type": "text", "text": "five", "marks": [{"type": "bold"}]}]}]}}}]);
    let saved = run("save_page", page.clone()).await.unwrap();
    assert_eq!(saved["revision"], 2);
    let error = run("save_page", page.clone()).await.unwrap_err();
    assert!(error.contains("newer revision"), "{error}");
    // Leaving a list out must not empty it.
    page.as_object_mut().unwrap().remove("aliases");
    let error = run("save_page", page).await.unwrap_err();
    assert!(error.contains("missing required: aliases"), "{error}");

    // The words of one paragraph are found across formatting; other pages are not.
    let found = run("search", json!({"query": "UNTIL five"})).await.unwrap();
    assert_eq!(found["total"], 1);
    assert_eq!(found["results"][0]["component_id"], "a");
    assert_eq!(
        run("search", json!({"query": "private"})).await.unwrap()["total"],
        0
    );

    let fields = |revision: i64, component: Value, fields: Value| json!({"page": "/news/hours", "revision": revision, "component_id": component, "fields": fields});
    let error = run(
        "set_fields",
        fields(1, json!("a"), json!({"title": "Late"})),
    )
    .await;
    assert!(error.unwrap_err().contains("newer revision"));
    let error = run("set_fields", fields(2, json!("b"), json!({}))).await;
    assert!(error.unwrap_err().contains("no component b"));
    let error = run("set_fields", fields(2, json!("a"), json!({"titel": "x"}))).await;
    assert_eq!(error.unwrap_err(), "unknown field: titel");
    let error = run("set_fields", fields(2, json!("a"), json!({"title": null}))).await;
    assert_eq!(error.unwrap_err(), "field title is required");
    let change = fields(2, json!("a"), json!({"title": "New hours", "body": null}));
    assert_eq!(run("set_fields", change).await.unwrap()["revision"], 3);
    let stored = find_page(&app, created["id"].as_str().unwrap()).await;
    assert_eq!(stored.components[0].fields["title"], "New hours");
    assert!(!stored.components[0].fields.contains_key("body"));

    let link = run("preview_link", json!({"page": "/news/hours"}))
        .await
        .unwrap();
    assert!(
        link["url"]
            .as_str()
            .unwrap()
            .starts_with("https://app.example/preview?token=")
    );

    // A submission waits for a person, and its time reaches the reviewer unchanged.
    let mut submission =
        json!({"page": "/news/hours", "revision": 3, "publish_at": "2030-01-01T09:00"});
    let error = run("submit_for_review", submission.clone())
        .await
        .unwrap_err();
    assert!(error.contains("time with a zone"), "{error}");
    submission["publish_at"] = json!("2030-01-01T09:00:00+01:00");
    submission["unpublish_at"] = json!("2030-07-01T09:00:00+02:00");
    submission["message"] = json!("Check the hours");
    let review = run("submit_for_review", submission).await.unwrap();
    assert_eq!(review["message"], "Check the hours");
    assert_eq!(
        (
            &review["status"],
            &review["publish_at"],
            &review["unpublish_at"]
        ),
        (&json!("submitted"), &json!(1893484800), &json!(1909119600))
    );
    assert_eq!(bootstrap(&app).await.reviews[0].submitted_by, "editor");
    let history = run("get_history", json!({"page": "/news/hours"}))
        .await
        .unwrap();
    assert_eq!(history[0]["event"], "submitted");
    let uri = "/api/content?slug=/news/hours";
    let live = call(&app.app, "GET", uri, None, None::<&Value>).await;
    assert_eq!(live.status(), StatusCode::NOT_FOUND);

    // Editors read definitions but cannot change them, whatever a client sends.
    let error = run(
        "save_component_type",
        json!({"name": "X", "description": "", "renderer": "external", "fields": [], "regions": []}),
    );
    assert!(error.await.unwrap_err().contains("Permission denied"));
}

#[tokio::test]
async fn admin_agents_change_definitions_only_from_the_version_they_read() {
    let app = mcp_setup().await;
    let token = agent_token(&app, &app.cookie, true).await;
    let run = |name: &'static str, arguments: Value| tool(&app, &token, name, arguments);

    let mut component_type = faq_component_type();
    component_type["regions"] = json!([]);
    component_type["dry_run"] = json!(true);
    let checked = run("save_component_type", component_type.clone())
        .await
        .unwrap();
    assert_eq!(checked["saved"], false);
    let schema = run("get_schema", json!({})).await.unwrap();
    assert!(
        !schema.to_string().contains("\"faq\""),
        "a dry run saves nothing"
    );
    component_type["dry_run"] = json!(false);
    let first = run("save_component_type", component_type.clone())
        .await
        .unwrap();
    assert_eq!(first["component_type"]["id"], "faq");
    let error = run("save_component_type", component_type.clone())
        .await
        .unwrap_err();
    assert!(error.contains("already exists"), "{error}");

    let schema = run("get_schema", json!({"template_id": "homepage"}))
        .await
        .unwrap();
    let mut template = schema["templates"][0].clone();
    let component_types = schema["component_types"].as_array().unwrap();
    assert!(
        component_types.iter().all(|c| c["id"] != "faq"),
        "only what the template allows"
    );
    template["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(json!("faq"));
    let saved = run("save_template", template.clone()).await.unwrap();
    assert_ne!(saved["revision"], template["revision"]);
    let error = run("save_template", template.clone()).await.unwrap_err();
    assert!(error.contains("newer revision"), "{error}");

    // Every other way of writing a definition changes its revision too.
    let uri = "/api/headless/component-types/faq";
    let mut registered = faq_component_type();
    registered["name"] = json!("Questions");
    let response = key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&registered)).await;
    assert_eq!(response.status(), StatusCode::OK);
    component_type["revision"] = first["revision"].clone();
    let error = run("save_component_type", component_type)
        .await
        .unwrap_err();
    assert!(error.contains("newer revision"), "{error}");

    // The admin's editor is refused too when an agent saved after it loaded.
    let uri = "/api/admin/templates/homepage";
    let put = |revision: String| {
        let mut body = template.clone();
        body["name"] = json!("Renamed");
        let request = Request::put(uri)
            .header(header::COOKIE, &app.cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::IF_MATCH, revision)
            .body(Body::from(body.to_string()))
            .unwrap();
        app.app.clone().oneshot(request)
    };
    let stale = template["revision"].as_str().unwrap().to_owned();
    assert_eq!(put(stale).await.unwrap().status(), StatusCode::CONFLICT);
    let current = bootstrap(&app).await.definition_revisions["templates/homepage"].clone();
    assert_eq!(saved["revision"], current);
    assert_eq!(put(current).await.unwrap().status(), StatusCode::OK);
    let current = bootstrap(&app).await.definition_revisions["templates/homepage"].clone();

    // A dry run finds the draft that a required page field would break.
    template["revision"] = json!(current);
    template["fields"] =
        json!([{"name": "date", "label": "Date", "kind": "date", "required": true}]);
    template["dry_run"] = json!(true);
    let error = run("save_template", template).await.unwrap_err();
    assert_eq!(error, "field date is required");
}

#[tokio::test]
async fn mcp_serves_current_and_older_clients_and_is_off_by_default() {
    let app = mcp_setup().await;
    let token = agent_token(&app, &app.cookie, true).await;
    let post = |headers: &[(&str, &str)], body: &Value| {
        let mut request = Request::post("/mcp")
            .header(header::HOST, "example.test")
            .header(header::AUTHORIZATION, format!("Bearer {token}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Body::from(body.to_string())).unwrap();
        let app = app.app.clone();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = body_bytes(response).await;
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };

    // Older clients: initialize, a notification, then requests.
    let hello = |version: &str| json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": version, "capabilities": {}}});
    for (asked, agreed) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2024-11-05", "2025-11-25"),
    ] {
        let (status, body) = post(&[], &hello(asked)).await;
        assert_eq!((status, &body["id"]), (StatusCode::OK, &json!(0)));
        assert_eq!(body["result"]["protocolVersion"], agreed);
    }
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(
        post(&[("mcp-protocol-version", "2025-11-25")], &note)
            .await
            .0,
        StatusCode::ACCEPTED
    );

    // Current clients name the version in each request, and headers repeat the body.
    let request = |method: &str, version: &str| {
        json!({"jsonrpc": "2.0", "id": "a", "method": method, "params": {
        "name": "get_site", "_meta": {"io.modelcontextprotocol/protocolVersion": version}}})
    };
    let current = "2026-07-28";
    let (status, body) = post(
        &[
            ("mcp-protocol-version", current),
            ("mcp-method", "server/discover"),
        ],
        &request("server/discover", current),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["supportedVersions"][0], current);
    assert_eq!(body["result"]["resultType"], "complete");
    let call_headers = [
        ("mcp-protocol-version", current),
        ("mcp-method", "tools/call"),
    ];
    for (name, status, code) in [
        (Some("get_site"), 200, Value::Null),
        (Some("=?base64?Z2V0X3NpdGU=?="), 200, Value::Null),
        (Some("get_page"), 400, json!(-32020)),
        (None, 400, json!(-32020)),
    ] {
        let mut headers = call_headers.to_vec();
        headers.extend(name.map(|name| ("mcp-name", name)));
        let (found, body) = post(&headers, &request("tools/call", current)).await;
        assert_eq!(
            (found.as_u16(), &body["error"]["code"]),
            (status, &code),
            "{name:?}"
        );
    }
    let (status, body) = post(
        &[
            ("mcp-protocol-version", "2099-01-01"),
            ("mcp-method", "tools/list"),
        ],
        &request("tools/list", "2099-01-01"),
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(-32022))
    );
    let (status, body) = post(
        &[
            ("mcp-protocol-version", current),
            ("mcp-method", "prompts/list"),
        ],
        &request("prompts/list", current),
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::NOT_FOUND, &json!(-32601))
    );

    // Another site's page cannot use a visitor's browser to reach the endpoint.
    let (status, _) = post(&[("origin", "https://evil.example")], &hello("2025-11-25")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = call(&app.app, "GET", "/mcp", None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

    let off = setup().await;
    let response = call(&off.app, "POST", "/mcp", None, Some(&note)).await;
    assert_ne!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(!response.status().is_success());
    let listed = admin_call(&off, "GET", "/api/admin/agents", None).await;
    assert_eq!(listed["url"], Value::Null);
    let body = json!({"name": "CI", "write": true, "days": 30});
    assert_eq!(
        send(&off, "POST", "/api/admin/agents", Some(&body)).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn mcp_tool_definitions_match_the_snapshot() {
    let app = mcp_setup().await;
    let token = agent_token(&app, &app.cookie, true).await;
    let (_, hello) = mcp(&app, &token, "initialize", json!({})).await;
    let (_, list) = mcp(&app, &token, "tools/list", json!({})).await;
    let shown =
        json!({"instructions": hello["result"]["instructions"], "tools": list["result"]["tools"]});
    let shown = serde_json::to_string_pretty(&shown).unwrap() + "\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mcp-tools.json");
    if std::env::var("UPDATE_SNAPSHOT").is_ok() {
        std::fs::write(path, &shown).unwrap();
    }
    assert!(
        std::fs::read_to_string(path).unwrap_or_default() == shown,
        "MCP tool definitions changed; run UPDATE_SNAPSHOT=1 cargo test --test api mcp_tool and review tests/mcp-tools.json"
    );
}

#[tokio::test]
async fn agents_draft_shared_items_and_never_publish_them() {
    let app = mcp_setup().await;
    members(&app).await;
    let admin = agent_token(&app, &app.cookie, true).await;
    let editor = sign_in_as(&app, "editor").await;
    let token = agent_token(&app, &editor, true).await;
    let run = |name: &'static str, arguments: Value| tool(&app, &token, name, arguments);
    let kind = json!({"name":"Teacher", "description":"", "fields":[
        {"name":"bio", "label":"Bio", "kind":"richtext", "required":false},
        {"name":"friends", "label":"Friends", "kind":"items", "required":false, "item_types":["teacher"]}]});
    assert!(
        run("save_item_type", kind.clone())
            .await
            .unwrap_err()
            .contains("Permission denied")
    );
    let saved = tool(&app, &admin, "save_item_type", kind).await.unwrap();
    assert_eq!(saved["item_type"]["id"], "teacher");
    let schema = run("get_schema", json!({})).await.unwrap();
    assert_eq!(schema["item_types"][0]["revision"], saved["revision"]);

    let bio = json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"text", "text":"Teaches tax law"}]}]});
    let created = run(
        "save_item",
        json!({"type_id":"teacher", "name":"Mette", "fields":{"bio":bio}}),
    )
    .await
    .unwrap();
    let id = created["id"].as_str().unwrap();
    let friend = json!({"type_id":"teacher", "name":"Jonas", "fields":{"friends":[id]}});
    run("save_item", friend).await.unwrap();
    let change = json!({"id":id, "revision":1, "type_id":"teacher", "name":"Mette Holm", "fields":{"bio":bio}});
    assert_eq!(
        run("save_item", change.clone()).await.unwrap()["revision"],
        2
    );
    assert!(
        run("save_item", change)
            .await
            .unwrap_err()
            .contains("newer revision")
    );

    let listed = run("list_items", json!({"type_id":"teacher", "query":"holm"}))
        .await
        .unwrap();
    assert_eq!(
        (&listed["total"], &listed["items"][0]["status"]),
        (&json!(1), &json!("not_published"))
    );
    // The words are Mette's; the ID that Jonas holds is not text.
    let found = run("search", json!({"query":"TAX law"})).await.unwrap();
    assert_eq!(
        (&found["total"], &found["results"][0]["item_id"]),
        (&json!(1), &json!(id))
    );
    assert_eq!(
        run("search", json!({"query":id})).await.unwrap()["total"],
        0
    );

    let submission = json!({"id":id, "revision":2, "message":"New room"});
    let review = run("submit_item_for_review", submission).await.unwrap();
    assert_eq!(
        (&review["status"], &review["message"]),
        (&json!("submitted"), &json!("New room"))
    );
    let read = run("get_item", json!({"id":id})).await.unwrap();
    assert_eq!(
        (
            &read["item"]["published_revision"],
            &read["review"]["revision"],
            &read["live_uses"]["pages"]
        ),
        (&Value::Null, &json!(2), &json!([]))
    );
}
