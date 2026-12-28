//! The versions of a page, and restoring one.
use super::*;

#[tokio::test]
async fn history_records_every_publication_and_review_and_restores_through_the_draft() {
    let app = setup().await;
    members(&app).await;
    let state = AppState::open(&app.db.url, None, false, memory()).unwrap();
    let scoped = member_app(&app);
    let mut page = create_test_page(&app, "/news/story").await;
    let page_url = format!("/api/admin/pages/{}", page.id);
    let history_url = format!("{page_url}/history");
    let publish = |revision: i64| {
        let app = &app;
        let url = format!("{page_url}/publish");
        async move {
            let response = call(
                &app.app,
                "POST",
                &url,
                Some(&app.cookie),
                Some(&json!({"revision": revision})),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Page>(response).await
        }
    };
    let save = |page: Page, who: &'static str| {
        let (scoped, url) = (&scoped, &page_url);
        async move { read::<Page>(call(scoped, "PUT", url, Some(who), Some(&page)).await).await }
    };
    let original_title = page.title.clone();
    page = publish(page.revision).await;
    page.title = "Mistaken copy".into();
    page = save(page, "admin").await;
    page = publish(page.revision).await;

    // Review: changes requested, resubmitted, then approved and published.
    page.title = "Reviewed copy".into();
    page = save(page, "editor").await;
    let submit = || {
        let (scoped, url, revision) = (&scoped, format!("{page_url}/submit"), page.revision);
        async move {
            read::<Value>(
                call(
                    scoped,
                    "POST",
                    &url,
                    Some("editor"),
                    Some(&json!({"revision": revision, "message": " New figures\n"})),
                )
                .await,
            )
            .await
        }
    };
    let decide = |review: Value, approve: bool, feedback: &'static str| {
        let (scoped, url) = (&scoped, format!("/api/admin/reviews/{}", page.id));
        async move {
            assert_eq!(review["message"], "New figures");
            let response = call(scoped, "POST", &url, Some("reviewer"), Some(&json!({"revision": review["content"]["page"]["revision"], "submission_id": review["submission_id"], "approve": approve, "feedback": feedback}))).await;
            assert_eq!(response.status(), StatusCode::OK);
        }
    };
    decide(submit().await, false, "Tighten the intro").await;
    decide(submit().await, true, "").await;

    // Scheduled publication is recorded as the member who scheduled it.
    let publish_at = unix_now() + 2;
    let scheduled = call(
        &app.app,
        "PUT",
        &format!("{page_url}/schedule"),
        Some(&app.cookie),
        Some(&json!({"revision": page.revision, "publish_at": publish_at})),
    )
    .await;
    assert_eq!(scheduled.status(), StatusCode::OK);
    wait_until(publish_at).await;
    assert_eq!(state.publish_due().await, Ok(1));

    let history: Vec<Value> =
        read(call(&scoped, "GET", &history_url, Some("editor"), None::<&Value>).await).await;
    let summary: Vec<(&str, i64, &str, &str, &str)> = history
        .iter()
        .map(|e| {
            (
                e["event"].as_str().unwrap(),
                e["revision"].as_i64().unwrap(),
                e["by"].as_str().unwrap(),
                e["via"].as_str().unwrap_or(""),
                match e["event"].as_str().unwrap() {
                    "submitted" => e["message"].as_str().unwrap(),
                    _ => e["feedback"].as_str().unwrap(),
                },
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("published", 3, "admin", "schedule", ""),
            ("published", 3, "reviewer", "review", ""),
            ("approved", 3, "reviewer", "", ""),
            ("submitted", 3, "editor", "", "New figures"),
            ("changes_requested", 3, "reviewer", "", "Tighten the intro"),
            ("submitted", 3, "editor", "", "New figures"),
            ("published", 2, "admin", "publish", ""),
            ("published", 1, "admin", "publish", ""),
        ]
    );
    assert!(history.iter().all(|e| e["at"].as_i64().unwrap() > 0));

    // The first version keeps the copy it published, not the current draft's.
    let first = history.last().unwrap()["id"].as_i64().unwrap();
    let version: Value = read(
        call(
            &scoped,
            "GET",
            &format!("{history_url}/{first}"),
            Some("editor"),
            None::<&Value>,
        )
        .await,
    )
    .await;
    assert_eq!(version["content"]["page"]["title"], original_title.as_str());
    assert_eq!(version["content"]["page"]["revision"], 1);
    let submission = history[3]["id"].as_i64().unwrap();
    for (entry, status) in [
        (submission.to_string(), StatusCode::NOT_FOUND),
        ("999999".into(), StatusCode::NOT_FOUND),
        ("abc".into(), StatusCode::NOT_FOUND),
    ] {
        let uri = format!("{history_url}/{entry}");
        assert_eq!(
            call(&scoped, "GET", &uri, Some("editor"), None::<&Value>)
                .await
                .status(),
            status,
            "{entry}"
        );
    }

    // Restore goes through a normal draft save and publication.
    let old: Page = serde_json::from_value(version["content"]["page"].clone()).unwrap();
    page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == page.id)
        .unwrap();
    page.title = old.title;
    page.components = old.components;
    page = save(page, "editor").await;
    publish(page.revision).await;
    let live: Content = read(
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
    assert_eq!(live.page.title, original_title);

    // History follows page access, and deleting the page permanently deletes it.
    let mut private = create_test_page(&app, "/private").await;
    go_live(&app, &private).await;
    let private_url = format!("/api/admin/pages/{}/history", private.id);
    let entries = admin_call(&app, "GET", &private_url, None).await;
    let version_url = format!("{private_url}/{}", entries[0]["id"]);
    let preview_url = format!("{version_url}/preview");
    let as_editor = |method: &'static str, uri: &str| {
        let (scoped, uri) = (&scoped, uri.to_owned());
        async move { call(scoped, method, &uri, Some("editor"), None::<&Value>).await }
    };
    for (method, uri) in [
        ("GET", &private_url),
        ("GET", &version_url),
        ("POST", &preview_url),
    ] {
        let status = as_editor(method, uri).await.status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
    // Once the page has moved to their section, what was published outside it stays hidden.
    private = draft(&app, &private).await;
    private.slug = "/news/private".parse().unwrap();
    let (status, _) = ask(
        &app,
        "PUT",
        &format!("/api/admin/pages/{}", private.id),
        serde_json::to_value(&private).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let listed: Value = read(as_editor("GET", &private_url).await).await;
    assert_eq!(listed, json!([]));
    for (method, uri) in [("GET", &version_url), ("POST", &preview_url)] {
        let status = as_editor(method, uri).await.status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
    let response = call(
        &app.app,
        "DELETE",
        &page_url,
        Some(&app.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let purge = page_url.replace("/admin/pages/", "/admin/trash/pages/");
    let (status, _) = ask(&app, "DELETE", &purge, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let rows: Option<i64> = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap()
        .query_first(format!(
            "SELECT COUNT(*) FROM page_history WHERE page_id='{}'",
            page.id
        ))
        .unwrap();
    assert_eq!(rows, Some(0));
}

#[tokio::test]
async fn history_versions_keep_typed_fields_and_seo_resolve_links_now_and_read_legacy_rows() {
    let app = headless_setup().await;
    let response = key_call(
        &app.app,
        "PUT",
        "/api/headless/component-types/faq",
        COMPONENT_KEY,
        Some(&faq_component_type()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut homepage = template(&app, "homepage").await.unwrap();
    homepage.regions[0]
        .allowed_component_types
        .push("faq".parse().unwrap());
    let homepage = serde_json::to_value(&homepage).unwrap();
    let url = "/api/admin/templates/homepage";
    assert_eq!(
        send(&app, "PUT", url, Some(&homepage)).await,
        StatusCode::OK
    );
    let publish = |id: String, revision: i64| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            let uri = format!("/api/admin/pages/{id}/publish");
            let body = json!({"revision": revision});
            let response = call(&app, "POST", &uri, Some(&cookie), Some(&body)).await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Value>(response).await
        }
    };
    let save = |page: Value| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            let uri = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
            let response = call(&app, "PUT", &uri, Some(&cookie), Some(&page)).await;
            assert_eq!(response.status(), StatusCode::OK);
            read::<Value>(response).await
        }
    };
    let about = create_test_page(&app, "/about").await;
    publish(about.id.to_string(), about.revision).await;

    let fields = json!({"heading":"Spørgsmål", "open":true, "limit":3, "updated":"2024-02-29",
        "tone":"warm", "items":[
            {"question":"Hvad koster det?", "answer":"Intet.", "more":about.id.as_str()},
            {"question":"Hvor er I?"}]});
    let seo = json!({"title":"FAQ title", "description":"Old description", "image":null});
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let mut page = serde_json::to_value(&home).unwrap();
    page["components"].as_array_mut().unwrap().push(json!({
        "id":"faq-1", "type_id":"faq", "region":"main", "fields":fields}));
    page["seo"] = seo.clone();
    let page = save(page).await;
    let old_revision = page["revision"].as_i64().unwrap();
    let mut page = publish("home".into(), old_revision).await;

    // The linked page moves and republishes; then the home page drops its FAQ and SEO copy.
    let mut moved = serde_json::to_value(&about).unwrap();
    moved["slug"] = json!("/about-us");
    let moved = save(moved).await;
    publish(about.id.to_string(), moved["revision"].as_i64().unwrap()).await;
    page["components"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "faq-1");
    page["seo"] = json!({"title":"", "description":"New", "image":null});
    let page = save(page).await;
    publish("home".into(), page["revision"].as_i64().unwrap()).await;

    let history: Vec<Value> = read(
        call(
            &app.app,
            "GET",
            "/api/admin/pages/home/history",
            Some(&app.cookie),
            None::<&Value>,
        )
        .await,
    )
    .await;
    let entry = history
        .iter()
        .find(|e| e["event"] == "published" && e["revision"] == old_revision)
        .unwrap()
        .clone();
    let version_url = |id: i64| format!("/api/admin/pages/home/history/{id}");
    let get = |uri: String| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move { read::<Value>(call(&app, "GET", &uri, Some(&cookie), None::<&Value>).await).await }
    };
    let version = get(version_url(entry["id"].as_i64().unwrap())).await;
    let old = &version["content"]["page"];
    let faq = old["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "faq-1")
        .unwrap();
    assert_eq!(faq["fields"], fields);
    assert_eq!(old["seo"], seo);
    // Links resolve to where the target is published now, as on the live site.
    assert_eq!(
        version["content"]["links"],
        json!([{"id": about.id.as_str(), "slug": "/about-us", "title": "/about", "audience": "public"}])
    );

    // Restoring the old title, template, components and SEO saves as a valid draft.
    let mut restored = page.clone();
    for key in ["title", "template_id", "components", "seo"] {
        restored[key] = old[key].clone();
    }
    let restored = save(restored).await;
    assert_eq!(restored["seo"], seo);
    let draft = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let draft = serde_json::to_value(&draft).unwrap();
    let faq_draft = draft["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "faq-1")
        .unwrap();
    assert_eq!(faq_draft["fields"], fields);

    // A row written before SEO and page links existed: no `seo`, no `links`, string fields only.
    let mut legacy = version["content"].clone();
    legacy.as_object_mut().unwrap().remove("links");
    legacy["page"].as_object_mut().unwrap().remove("seo");
    legacy["page"]["components"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "faq-1");
    let mut legacy_entry = entry.clone();
    legacy_entry.as_object_mut().unwrap().remove("id");
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    conn.exec_drop(
        "INSERT INTO page_history(page_id,data,content) VALUES('home',?,?)",
        (legacy_entry.to_string(), legacy.to_string()),
    )
    .unwrap();
    let legacy_id: i64 = conn
        .query_first("SELECT MAX(id) FROM page_history")
        .unwrap()
        .unwrap();
    let version = get(version_url(legacy_id)).await;
    assert_eq!(
        version["content"]["page"]["seo"],
        json!({"title":"", "description":"", "image":null})
    );
    assert_eq!(version["content"]["links"], json!([]));
    assert_eq!(
        version["content"]["page"]["components"],
        legacy["page"]["components"]
    );
}
