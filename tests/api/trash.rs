//! Deleted pages and shared items, and bringing them back.
use super::*;

#[tokio::test]
async fn a_deleted_page_frees_its_address_and_comes_back_as_a_draft_with_its_history() {
    let app = setup().await;
    let mut page = create_test_page(&app, "/campaign").await;
    page.aliases = vec![path("/offer"), path("/deal")];
    let url = format!("/api/admin/pages/{}", page.id);
    let trashed = format!("/api/admin/trash/pages/{}", page.id);
    let (_, saved) = ask(&app, "PUT", &url, json!(page)).await;
    let revision = json!({"revision": saved["revision"]});
    for action in ["submit", "publish"] {
        let (status, _) = ask(&app, "POST", &format!("{url}/{action}"), revision.clone()).await;
        assert_eq!(status, StatusCode::OK, "{action}");
    }
    let tomorrow = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 86_400;
    let schedule = json!({"revision": saved["revision"], "publish_at": tomorrow});
    let (status, _) = ask(&app, "PUT", &format!("{url}/schedule"), schedule).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = ask(&app, "DELETE", &url, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for slug in ["/campaign", "/offer"] {
        let (status, _) = ask(
            &app,
            "GET",
            &format!("/api/content?slug={slug}"),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{slug}");
    }
    let (_, trash) = ask(&app, "GET", "/api/admin/trash", Value::Null).await;
    assert_eq!(trash["pages"][0]["slug"], "/campaign");
    assert_eq!(trash["pages"][0]["was_live"], true);
    assert_eq!(trash["pages"][0]["deleted_by"], "admin");

    // Its address is free at once, so another page can take it, and one of its aliases.
    let mut next = create_test_page(&app, "/campaign").await;
    next.aliases = vec![path("/offer")];
    let next_url = format!("/api/admin/pages/{}", next.id);
    let (status, _) = ask(&app, "PUT", &next_url, json!(next)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, plan) = ask(&app, "GET", &trashed, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["taken"], json!(["/campaign"]));
    let restore = format!("{trashed}/restore");
    let (status, _) = ask(&app, "POST", &restore, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let left_out = &plan["left_out"];
    let (status, done) = ask(
        &app,
        "POST",
        &restore,
        json!({"slug":"/winter", "left_out":left_out}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(
        done["left_out"],
        json!(["/campaign: alias /offer, which is now in use"])
    );

    let site = bootstrap(&app).await;
    let restored = site.pages.iter().find(|p| p.id == page.id).unwrap();
    assert_eq!(restored.slug, "/winter");
    assert_eq!(restored.aliases, [path("/deal")]);
    assert_eq!(restored.published_revision, None);
    assert!(restored.revision > saved["revision"].as_i64().unwrap());
    // Nothing goes live again by itself.
    assert!(site.schedules.is_empty());
    assert!(site.reviews.is_empty());
    let (_, history) = ask(&app, "GET", &format!("{url}/history"), Value::Null).await;
    let events: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["event"].as_str().unwrap())
        .collect();
    assert_eq!(events, ["restored", "deleted", "published", "submitted"]);
    let version = format!("{url}/history/{}", history[2]["id"]);
    let (status, _) = ask(&app, "GET", &version, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    let (_, trash) = ask(&app, "GET", "/api/admin/trash", Value::Null).await;
    assert_eq!(trash["pages"], json!([]));
}

#[tokio::test]
async fn a_section_comes_back_together_and_names_what_is_gone_for_good() {
    let app = setup().await;
    let mut parent = create_test_page(&app, "/campaign").await;
    let child = create_test_page(&app, "/campaign/terms").await;
    let gone = create_test_page(&app, "/gone").await;
    parent.components =
        serde_json::from_value(json!([{"id":"c", "type_id":"cards", "region":"main",
        "fields":{"title":"Read more", "cards":[
            {"title":"Terms", "link":child.id}, {"title":"Gone", "link":gone.id}]}}]))
        .unwrap();
    let page = |id: &baddiecore::PageId| format!("/api/admin/pages/{id}");
    let trash = |id: &baddiecore::PageId| format!("/api/admin/trash/pages/{id}");
    let delete = async |url: String| ask(&app, "DELETE", &url, Value::Null).await.0;
    ask(&app, "PUT", &page(&parent.id), json!(parent)).await;
    assert_eq!(delete(page(&child.id)).await, StatusCode::CONFLICT);
    // The parent's draft links to both, so it has to go first, and has a page below it.
    ask(&app, "PUT", &page(&child.id), {
        let mut moved = json!(child);
        moved["slug"] = json!("/terms");
        moved
    })
    .await;
    assert_eq!(delete(page(&parent.id)).await, StatusCode::NO_CONTENT);
    ask(&app, "PUT", &page(&child.id), {
        let mut back = json!(child);
        back["revision"] = json!(2);
        back
    })
    .await;
    assert_eq!(delete(page(&child.id)).await, StatusCode::NO_CONTENT);
    assert_eq!(delete(page(&gone.id)).await, StatusCode::NO_CONTENT);
    assert_eq!(delete(trash(&gone.id)).await, StatusCode::NO_CONTENT);
    assert_eq!(delete(trash(&gone.id)).await, StatusCode::NOT_FOUND);

    // A definition that the trash needs stays, because without it nothing could come back.
    let home = "/api/admin/pages/home".to_owned();
    assert_eq!(delete(home).await, StatusCode::NO_CONTENT);
    let (status, error) = ask(&app, "DELETE", "/api/admin/templates/homepage", Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let error = error["error"].as_str().unwrap();
    assert!(error.contains("page /campaign in the trash"), "{error}");

    let (_, alone) = ask(&app, "GET", &trash(&parent.id), Value::Null).await;
    assert_eq!(alone["left_out"].as_array().unwrap().len(), 2);
    let input = json!({"slug":"/winter", "descendants":true, "left_out":[
        "/campaign, Cards, Cards entry 2: Link links to a page that is gone"]});
    let (status, done) = ask(
        &app,
        "POST",
        &format!("{}/restore", trash(&parent.id)),
        input,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(
        done["left_out"],
        json!(["/campaign, Cards, Cards entry 2: Link links to a page that is gone"])
    );
    let pages = bootstrap(&app).await.pages;
    let restored = json!(pages.iter().find(|p| p.id == parent.id).unwrap());
    let cards = &restored["components"][0]["fields"]["cards"];
    assert_eq!(cards[0]["link"], json!(child.id));
    assert_eq!(cards[1], json!({"title":"Gone"}));
    assert!(
        pages
            .iter()
            .any(|p| p.id == child.id && p.slug == "/winter/terms")
    );
}

#[tokio::test]
async fn components_that_no_longer_fit_are_left_out_only_once_they_were_named() {
    let app = setup().await;
    let types = "/api/admin/component-types";
    let columns = json!({"name":"Columns", "description":"", "renderer":"external", "fields":[],
        "regions":[{"name":"left", "allowed_component_types":["text"], "max_components":9}]});
    let (_, columns) = ask(&app, "POST", types, columns).await;
    let region = |name: &str, allowed: Value, max: u32| json!({"name":name, "allowed_component_types":allowed, "max_components":max});
    let all = json!(["hero", "text", columns["id"]]);
    let regions = json!([region("main", all.clone(), 9), region("side", all, 9)]);
    let template = json!({"name":"Article", "description":"", "regions":regions});
    let (_, mut template) = ask(&app, "POST", "/api/admin/templates", template).await;
    let template_url = format!("/api/admin/templates/{}", template["id"].as_str().unwrap());

    let new = json!({"title":"Q", "slug":"/q", "template_id":template["id"]});
    let (_, mut page) = ask(&app, "POST", "/api/admin/pages", new).await;
    let url = format!("/api/admin/pages/{}", page["id"].as_str().unwrap());
    let text = |id: &str, region: &str, parent: Value| json!({"id":id, "type_id":"text", "region":region, "parent":parent, "fields":{"title":id, "body":"Words"}});
    page["components"] = json!([
        // Listed before the component it is in.
        text("inside", "left", json!("columns")),
        {"id":"hero", "type_id":"hero", "region":"main", "fields":{"title":"Hello"}},
        text("first", "main", Value::Null),
        text("second", "main", Value::Null),
        {"id":"columns", "type_id":columns["id"], "region":"main", "fields":{}},
        text("aside", "side", Value::Null),
    ]);
    let (status, saved) = ask(&app, "PUT", &url, page).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        ask(&app, "DELETE", &url, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );

    let trashed = url.replace("/admin/pages/", "/admin/trash/pages/");
    let restore = format!("{trashed}/restore");
    template["regions"] = json!([
        region("main", json!(["text"]), 9),
        region("side", json!(["text"]), 9)
    ]);
    let (status, _) = ask(&app, "PUT", &template_url, template.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let (_, seen) = ask(&app, "GET", &trashed, Value::Null).await;
    assert_eq!(
        seen["left_out"],
        json!([
            "Q, Text “inside Words”: it is inside a component that is left out",
            "Q, Hero “Hello”: the region main no longer allows it",
            "Q, Columns: the region main no longer allows it",
        ])
    );

    // The template changes again while the dialog is open, so more would be lost than it named.
    template["regions"] = json!([region("main", json!(["text"]), 1)]);
    ask(&app, "PUT", &template_url, template).await;
    for left_out in [json!([]), seen["left_out"].clone()] {
        let (status, error) = ask(&app, "POST", &restore, json!({"left_out":left_out})).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(error["error"].as_str().unwrap().contains("aside Words"));
    }
    let (status, plan) = ask(&app, "GET", &trashed, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    let left_out = plan["left_out"].as_array().unwrap();
    assert_eq!(left_out.len(), 5);
    assert_eq!(
        left_out[2],
        "Q, Text “second Words”: the region main now takes at most 1"
    );
    assert_eq!(
        left_out[4],
        "Q, Text “aside Words”: the region side no longer exists"
    );
    let (status, done) = ask(&app, "POST", &restore, json!({"left_out":left_out})).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let pages = bootstrap(&app).await.pages;
    let restored = pages.iter().find(|page| page.slug == "/q").unwrap();
    let ids: Vec<&str> = restored.components.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["first"]);
}

#[tokio::test]
async fn deleted_shared_items_and_their_media_wait_in_the_trash() {
    let app = setup().await;
    let media: Value = read(upload(&app.app, &app.cookie, "m.png", PNG.to_vec()).await).await;
    let kind = json!({"name":"Teacher", "description":"", "fields":[
        {"name":"photo", "label":"Photo", "kind":"media", "required":false},
        {"name":"level", "label":"Level", "kind":"select", "required":false,
            "options":[{"value":"a", "label":"A"}, {"value":"b", "label":"B"}]}]});
    ask(&app, "POST", "/api/admin/item-types", kind.clone()).await;
    let new =
        json!({"type_id":"teacher", "name":"Mette", "fields":{"photo":media["id"], "level":"b"}});
    let (_, item) = ask(&app, "POST", "/api/admin/items", new).await;
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    ask(
        &app,
        "POST",
        &format!("{url}/publish"),
        json!({"revision":1}),
    )
    .await;
    let (status, _) = ask(&app, "DELETE", &url, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let media_url = format!("/api/admin/media/{}", media["id"].as_str().unwrap());
    let (status, error) = ask(&app, "DELETE", &media_url, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"],
        "media is still used by item Mette in the trash"
    );
    let (status, _) = ask(&app, "DELETE", "/api/admin/item-types/teacher", Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let mut narrowed = kind;
    narrowed["id"] = json!("teacher");
    narrowed["fields"][1]["options"]
        .as_array_mut()
        .unwrap()
        .pop();
    let (status, _) = ask(&app, "PUT", "/api/admin/item-types/teacher", narrowed).await;
    assert_eq!(status, StatusCode::OK);

    let trashed = url.replace("/admin/items/", "/admin/trash/items/");
    let (status, done) = ask(&app, "POST", &format!("{trashed}/restore"), Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(
        done["left_out"],
        json!(["Mette: Level has a choice that no longer exists"])
    );
    assert_eq!(done["item"]["fields"], json!({"photo":media["id"]}));
    assert_eq!(done["item"]["published_revision"], Value::Null);
    let (_, history) = ask(&app, "GET", &format!("{url}/history"), Value::Null).await;
    assert_eq!(history[0]["event"], "restored");
    assert_eq!(history[1]["event"], "deleted");

    ask(&app, "DELETE", &url, Value::Null).await;
    let (status, _) = ask(&app, "DELETE", &trashed, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = ask(&app, "DELETE", &media_url, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}
