//! Submitting a page for review, and deciding on it.
use super::*;

#[tokio::test]
async fn reviews_bind_submission_content_schema_and_transitions() {
    let app = setup().await;
    members(&app).await;
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/story").await;
    let submit_url = format!("/api/admin/pages/{}/submit", page.id);
    let review_url = format!("/api/admin/reviews/{}", page.id);
    let page_url = format!("/api/admin/pages/{}", page.id);
    let submit = |revision| json!({"revision":revision});
    let decision = |review: &Value, approve, feedback| json!({"revision":review["content"]["page"]["revision"],"submission_id":review["submission_id"],"approve":approve,"feedback":feedback});
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    assert_eq!(review["status"], "submitted");
    // Lists get a submission's heading; opening it reads the rest.
    let get = async |uri: &str, member: &str| {
        let response = call(&scoped, "GET", uri, Some(member), None::<&Value>).await;
        (response.status(), read::<Value>(response).await)
    };
    let (_, overview) = get("/api/admin/overview", "reviewer").await;
    let mut listed = review.clone();
    listed["content"] = json!({"page": {"title": page.title, "slug": page.slug, "seo": page.seo, "revision": page.revision}});
    assert_eq!(overview["reviews"], json!([listed]));
    assert_eq!(
        get(&review_url, "editor").await,
        (StatusCode::OK, review.clone())
    );
    let (status, _) = get("/api/admin/reviews/home", "reviewer").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get("/api/admin/reviews/home", "editor").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("editor"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, false, "  "))
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let rejected: Value = read(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, false, "Please add detail")),
        )
        .await,
    )
    .await;
    assert_eq!(rejected["status"], "changes_requested");
    assert_eq!(rejected["feedback"], "Please add detail");
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    page.title = "Changed after submission".into();
    page = read(call(&scoped, "PUT", &page_url, Some("editor"), Some(&page)).await).await;
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    let mut template = bootstrap(&app).await.templates[0].clone();
    template.name = "Changed schema".into();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/templates/homepage",
            Some(&app.cookie),
            Some(&template)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let replacement: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    // Same page revision, different schema/submission. An old tab must not approve it.
    assert_ne!(review["submission_id"], replacement["submission_id"]);
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    let approved: Value = read(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&replacement, true, "Ready")),
        )
        .await,
    )
    .await;
    assert_eq!(approved["status"], "approved");
    let public: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(public.page.title, "Changed after submission");
    assert_eq!(public.template.name, "Changed schema");
    assert_eq!(public.page.published_revision, Some(page.revision));
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&replacement, true, ""))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    // Existing published pages follow the same review process; edits stay private.
    page.published_revision = public.page.published_revision;
    page.title = "Second edition".into();
    let page: Page = read(call(&scoped, "PUT", &page_url, Some("editor"), Some(&page)).await).await;
    let review: Value = read(
        call(
            &scoped,
            "POST",
            &submit_url,
            Some("editor"),
            Some(&submit(page.revision)),
        )
        .await,
    )
    .await;
    let before: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(before, public);
    assert_eq!(
        call(
            &scoped,
            "POST",
            &review_url,
            Some("reviewer"),
            Some(&decision(&review, true, ""))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let after: Content = read(
        call(
            &app.app,
            "GET",
            "/api/content?slug=/news/story",
            None,
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(after.page.title, "Second edition");
}

#[tokio::test]
async fn alt_text_and_saves_without_a_change_do_not_invalidate_a_pending_review() {
    let app = setup().await;
    let media: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "hero.png", PNG.to_vec()).await).await;
    let mut home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    home.components[0]
        .fields
        .insert("image".into(), media.id.as_str().into());
    let home: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&home),
        )
        .await,
    )
    .await;
    let submitted: Value = read(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/submit",
            Some(&app.cookie),
            Some(&json!({"revision": home.revision})),
        )
        .await,
    )
    .await;
    let unchanged = serde_json::to_value(&home).unwrap();
    let url = "/api/admin/pages/home";
    assert_eq!(
        admin_call(&app, "PUT", url, Some(unchanged.clone())).await,
        unchanged
    );
    let uri = format!("/api/admin/media/{}", media.id.as_str());
    assert_eq!(
        send(
            &app,
            "PUT",
            &uri,
            Some(&json!({"alt": "A new description"}))
        )
        .await,
        StatusCode::OK
    );
    let approved = call(
        &app.app,
        "POST",
        "/api/admin/reviews/home",
        Some(&app.cookie),
        Some(&json!({"revision": home.revision, "submission_id": submitted["submission_id"], "approve": true, "feedback": ""})),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
}

#[tokio::test]
async fn reviewers_preview_the_exact_submission_and_the_live_version_it_replaces() {
    let app = headless_setup().await;
    let (types, items) = ("/api/admin/item-types", "/api/admin/items");
    let fact = create_id(
        &app,
        types,
        json!({"name":"Fact", "description":"", "fields":[]}),
    )
    .await;
    let template = create_id(&app, "/api/admin/templates", json!({"name":"Story", "description":"", "regions":[],
        "fields":[{"name":"fact", "label":"Fact", "kind":"item", "required":false, "item_types":[fact]}]})).await;
    let item = create_id(&app, items, json!({"type_id":fact, "name":"Live fact"})).await;
    let page = create_id(
        &app,
        "/api/admin/pages",
        json!({"title":"Live", "slug":"/story", "template_id":template, "fields":{"fact":item}}),
    )
    .await;
    let (page_url, item_url) = (
        format!("/api/admin/pages/{page}"),
        format!("{items}/{item}"),
    );
    let post = |uri: String, body: Value| {
        let app = &app;
        async move { admin_call(app, "POST", &uri, Some(body)).await }
    };
    // Nothing is live yet, so there is no live version to show.
    for uri in [
        format!("{page_url}/preview?live=true"),
        format!("/api/admin/reviews/{page}/preview"),
    ] {
        let body = json!({"submission_id":"s"});
        assert_eq!(
            send(&app, "POST", &uri, Some(&body)).await,
            StatusCode::NOT_FOUND
        );
    }
    for url in [&page_url, &item_url] {
        assert_eq!(
            send(&app, "GET", &format!("{url}/live"), None).await,
            StatusCode::NOT_FOUND
        );
        post(format!("{url}/publish"), json!({"revision":1})).await;
    }
    let edit = |url: String, key: &'static str, value: &'static str| {
        let app = &app;
        async move {
            let mut draft = if key == "title" {
                admin_call(app, "GET", &url, None).await
            } else {
                admin_call(app, "GET", &format!("{url}/live"), None).await["item"].clone()
            };
            draft[key] = json!(value);
            admin_call(app, "PUT", &url, Some(draft)).await
        }
    };
    edit(page_url.clone(), "title", "Submitted").await;
    let review = post(format!("{page_url}/submit"), json!({"revision":2})).await;
    edit(page_url.clone(), "title", "Later edit").await;
    edit(item_url.clone(), "name", "Submitted fact").await;
    let item_review = post(format!("{item_url}/submit"), json!({"revision":2})).await;

    let token = |link: Value| link["token"].as_str().unwrap().to_owned();
    let submitted = |id: &Value| json!({"submission_id":id});
    let review_url = format!("/api/admin/reviews/{page}/preview");
    let review_token = token(post(review_url.clone(), submitted(&review["submission_id"])).await);
    let live_token = token(post(format!("{page_url}/preview?live=true"), json!({})).await);
    let item_token = token(
        post(
            format!("{item_url}/review/preview"),
            json!({"submission_id":item_review["submission_id"], "page_id":page}),
        )
        .await,
    );
    let shown = |token: String| {
        let app = app.app.clone();
        async move {
            let uri = format!("/api/headless/preview?token={token}");
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK);
            let content: Value = read(response).await;
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            (
                text(&content["page"]["title"]),
                text(&content["items"][0]["name"]),
            )
        }
    };
    let pair = |title: &str, fact: &str| (title.to_owned(), fact.to_owned());
    // Approving the page puts it live with the items that are live, not their drafts.
    assert_eq!(
        shown(review_token.clone()).await,
        pair("Submitted", "Live fact")
    );
    assert_eq!(shown(live_token).await, pair("Live", "Live fact"));
    assert_eq!(
        shown(item_token.clone()).await,
        pair("Live", "Submitted fact")
    );
    // An app that loads the item itself, such as a footer, gets the same version.
    for uri in [format!("items/{item}?"), format!("items?type={fact}&")] {
        let uri = format!("/api/headless/{uri}token={item_token}");
        let found: Value = read(key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await).await;
        let found = found.get("item").unwrap_or(&found["items"][0]);
        assert_eq!(found["name"], "Submitted fact");
    }

    // A submission that another replaced never shows as if it were the pending one.
    post(format!("{page_url}/submit"), json!({"revision":3})).await;
    post(format!("{item_url}/submit"), json!({"revision":2})).await;
    for old in [review_token, item_token] {
        let uri = format!("/api/headless/preview?token={old}");
        let response = key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let old = submitted(&review["submission_id"]);
    assert_eq!(
        send(&app, "POST", &review_url, Some(&old)).await,
        StatusCode::CONFLICT
    );

    // A publication from the history still shows as it was, after another replaced it.
    post(format!("{page_url}/publish"), json!({"revision":3})).await;
    let history = admin_call(&app, "GET", &format!("{page_url}/history"), None).await;
    let entry = |event: &str| {
        let entries = history.as_array().unwrap();
        let entry = entries.iter().rfind(|e| e["event"] == event).unwrap();
        format!("{page_url}/history/{}/preview", entry["id"])
    };
    let first = token(post(entry("published"), json!({})).await);
    assert_eq!(shown(first).await, pair("Live", "Live fact"));
    assert_eq!(
        send(&app, "POST", &entry("submitted"), None).await,
        StatusCode::NOT_FOUND
    );
}
