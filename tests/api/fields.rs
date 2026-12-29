//! Field values: rich text, links, media, structured fields and defaults.
use super::*;

#[tokio::test]
async fn richtext_validates_settings_required_content_and_preserves_published_icons_and_yaml() {
    use baddiecore::serialization::{pull, push};
    let app = setup().await;
    let data = bootstrap(&app).await;
    let mut component_type = data
        .component_types
        .into_iter()
        .find(|c| c.id == "hero")
        .unwrap();
    let body = component_type
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap();
    body.kind = FieldKind::Richtext;
    body.required = true;
    body.richtext = Some(
        serde_json::from_value(json!({
            "features": ["bold", "link", "ordered_list"],
            "icons": [{"id":"star", "label":"Star", "src":"/assets/star.svg"}]
        }))
        .unwrap(),
    );
    // Existing plain text survives opting in without a data migration.
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&component_type)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let mut page = data.pages.into_iter().find(|p| p.id == "home").unwrap();
    for invalid in [
        json!({"type":"doc", "content":[{"type":"paragraph"}]}),
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"text", "text":"Copy", "marks":[{"type":"italic"}]}]}]}),
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[{"type":"icon", "attrs":{"id":"unknown"}}]}]}),
    ] {
        page.components[0]
            .fields
            .insert("body".into(), invalid.to_string().into());
        assert_eq!(
            call(
                &app.app,
                "PUT",
                "/api/admin/pages/home",
                Some(&app.cookie),
                Some(&page)
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
    }
    let document = json!({"type":"doc", "content":[{"type":"orderedList", "attrs":{"start":4,"type":null}, "content":[{"type":"listItem", "content":[{"type":"paragraph", "content":[
        {"type":"text", "text":"Read more", "marks":[{"type":"bold"},{"type":"link", "attrs":{"href":"/about","target":"_blank","rel":"noopener noreferrer nofollow","class":null,"title":null}}]},
        {"type":"icon", "attrs":{"id":"star"}}
    ]}]}]}]}).to_string();
    page.components[0]
        .fields
        .insert("body".into(), document.clone().into());
    let saved: Page = read(
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(&page),
        )
        .await,
    )
    .await;
    assert_eq!(saved.components[0].fields["body"], document);
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision":saved.revision}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    let mut disabled = component_type.clone();
    disabled
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap()
        .richtext
        .as_mut()
        .unwrap()
        .features
        .clear();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&disabled)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    let mut missing_icon = component_type.clone();
    missing_icon
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap()
        .richtext
        .as_mut()
        .unwrap()
        .icons
        .clear();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&missing_icon)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    component_type
        .fields
        .iter_mut()
        .find(|f| f.name == "body")
        .unwrap()
        .richtext
        .as_mut()
        .unwrap()
        .icons[0]
        .src = "/assets/new-star.svg".into();
    assert_eq!(
        call(
            &app.app,
            "PUT",
            "/api/admin/component-types/hero",
            Some(&app.cookie),
            Some(&component_type)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let live: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert_eq!(live.page.components[0].fields["body"], document);
    assert_eq!(
        live.component_types
            .iter()
            .find(|c| c.id == "hero")
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name == "body")
            .unwrap()
            .richtext
            .as_ref()
            .unwrap()
            .icons[0]
            .src,
        "/assets/star.svg"
    );
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    push(&pool, dir.path(), false, false).unwrap();
    // Definitions travel through Git; editorial documents travel in packages.
    let target = setup().await;
    let target_pool = Pool::new(Opts::from_url(&target.db.url).unwrap()).unwrap();
    push(&target_pool, dir.path(), false, false).unwrap();
    let after = bootstrap(&target).await;
    assert_eq!(
        after
            .component_types
            .into_iter()
            .find(|c| c.id == "hero")
            .unwrap(),
        component_type
    );
    let response = raw_call(
        &target.app,
        "POST",
        "/api/admin/package",
        &target.cookie,
        export_package(&app, "/").await,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = bootstrap(&target).await;
    assert_eq!(
        after
            .pages
            .into_iter()
            .find(|p| p.id == "home")
            .unwrap()
            .components[0]
            .fields["body"],
        document
    );
}

#[tokio::test]
async fn only_media_fields_take_a_display_size() {
    let app = setup().await;
    let define = |kind: &str, size: Value| {
        json!({"id":"","name":"Banner","description":"","renderer":"external","fields":[
            {"name":"field","label":"Field","kind":kind,"required":false,"display_size":size}]})
    };
    for (kind, size, expected) in [
        ("media", json!({"width":800}), StatusCode::CREATED),
        (
            "media",
            json!({"width":800,"height":450}),
            StatusCode::CREATED,
        ),
        ("text", json!({"width":800}), StatusCode::BAD_REQUEST),
        ("media", json!({"width":0}), StatusCode::BAD_REQUEST),
        (
            "media",
            json!({"width":800,"height":10001}),
            StatusCode::BAD_REQUEST,
        ),
        ("media", json!({"height":450}), StatusCode::BAD_REQUEST),
    ] {
        let body = define(kind, size.clone());
        let status = send(&app, "POST", "/api/admin/component-types", Some(&body)).await;
        assert_eq!(status, expected, "{kind} {size}");
    }
}

#[tokio::test]
async fn structured_fields_validate_on_every_write_path_and_page_links_follow_moves() {
    let app = headless_setup().await;
    let register = |component_type: Value| {
        let app = app.app.clone();
        async move {
            key_call(
                &app,
                "PUT",
                "/api/headless/component-types/faq",
                COMPONENT_KEY,
                Some(&component_type),
            )
            .await
        }
    };
    let text_option = json!([{"value":"a", "label":"A"}]);
    let nested_group = json!({"name":"sub", "label":"Sub", "kind":"group", "required":false,
        "fields":[{"name":"x", "label":"X", "kind":"text", "required":false}]});
    for (path, value) in [
        ("/fields/1/required", json!(true)),
        ("/fields/4/options", json!([])),
        ("/fields/4/options/1/value", json!("calm")),
        ("/fields/0/options", text_option),
        ("/fields/5/fields", json!([])),
        ("/fields/5/fields/2", nested_group),
    ] {
        let mut invalid = faq_component_type();
        set(&mut invalid, path, value);
        let response = register(invalid).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    }
    assert_eq!(
        register(faq_component_type()).await.status(),
        StatusCode::CREATED
    );
    let mut homepage = template(&app, "homepage").await.unwrap();
    homepage.regions[0]
        .allowed_component_types
        .push("faq".parse().unwrap());
    assert_eq!(
        send(
            &app,
            "PUT",
            "/api/admin/templates/homepage",
            Some(&serde_json::to_value(&homepage).unwrap())
        )
        .await,
        StatusCode::OK
    );
    let about = create_test_page(&app, "/about").await;
    let fields = json!({"heading":"Spørgsmål", "open":true, "limit":3, "updated":"2024-02-29",
        "tone":"warm", "items":[
            {"question":"Hvad koster det?", "answer":"Intet.", "more":about.id.as_str()},
            {"question":"Hvor er I?"}]});
    let home = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    let mut page = serde_json::to_value(&home).unwrap();
    page["components"].as_array_mut().unwrap().push(json!({
        "id":"faq-1", "type_id":"faq", "region":"main", "fields":fields}));
    let save = |page: Value| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            call(
                &app,
                "PUT",
                "/api/admin/pages/home",
                Some(&cookie),
                Some(&page),
            )
            .await
        }
    };
    for (path, value, error) in [
        ("/open", json!("true"), "field open must be true or false"),
        ("/limit", json!("3"), "field limit must be a number"),
        ("/heading", json!(3), "field heading must be a string"),
        (
            "/updated",
            json!("2023-02-29"),
            "field updated must be a date",
        ),
        (
            "/tone",
            json!("hot"),
            "field tone must be one of its options",
        ),
        ("/items", json!([]), "field items is required"),
        (
            "/items",
            json!("one per line"),
            "field items must be a list",
        ),
        (
            "/items/1/question",
            json!(" "),
            "field items entry 2 question is required",
        ),
        (
            "/items/0/more",
            json!("no-such-page"),
            "field items entry 1 more must reference an existing page",
        ),
        (
            "/items/1/extra",
            json!("x"),
            "unknown field: items entry 2 extra",
        ),
    ] {
        let mut invalid = page.clone();
        set(&mut invalid["components"][2]["fields"], path, value);
        let response = save(invalid).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
        let body: Value = read(response).await;
        assert!(body["error"].as_str().unwrap().contains(error), "{body}");
    }
    // Objects are reserved for per-language values, so none parse yet.
    let mut localized = page.clone();
    localized["components"][2]["fields"]["heading"] = json!({"da":"Spørgsmål"});
    assert_eq!(save(localized).await.status(), StatusCode::BAD_REQUEST);

    let response = save(page.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let saved: Value = read(response).await;
    assert_eq!(saved["components"][2]["fields"], fields);

    // A linked page cannot be deleted while a draft links to it.
    let uri = format!("/api/admin/pages/{}", about.id.as_str());
    let response = call(&app.app, "DELETE", &uri, Some(&app.cookie), None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = read(response).await;
    assert_eq!(body["error"], "page is still linked from /");

    // Removing an option the draft uses is refused like any breaking schema change.
    let mut narrowed = faq_component_type();
    narrowed["fields"][4]["options"] = json!([{"value":"calm", "label":"Calm"}]);
    assert_eq!(register(narrowed).await.status(), StatusCode::BAD_REQUEST);

    let publish = |id: String, revision: i64| {
        let app = &app;
        async move {
            let uri = format!("/api/admin/pages/{id}/publish");
            send(app, "POST", &uri, Some(&json!({"revision": revision}))).await
        }
    };
    assert_eq!(
        publish("home".into(), saved["revision"].as_i64().unwrap()).await,
        StatusCode::OK
    );
    let links = |key: Option<&'static str>| {
        let app = app.app.clone();
        async move {
            let response = match key {
                Some(key) => key_call(&app, "GET", "/api/headless/content?slug=/", key, None).await,
                None => call(&app, "GET", "/api/content?slug=/", None, None::<&Value>).await,
            };
            assert_eq!(response.status(), StatusCode::OK);
            let content: Value = read(response).await;
            content["links"].clone()
        }
    };
    // An unpublished target is left out, so renderers show plain text.
    assert_eq!(links(None).await, json!([]));
    assert_eq!(
        publish(about.id.to_string(), about.revision).await,
        StatusCode::OK
    );
    let link = |slug: &str| json!([{"id":about.id.as_str(), "slug":slug, "title":"/about", "audience":"public"}]);
    assert_eq!(links(None).await, link("/about"));
    // Moving and republishing the target updates the link without republishing home.
    let mut moved = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == about.id)
        .unwrap();
    moved.slug = path("/om-os");
    let moved: Page = read(
        call(
            &app.app,
            "PUT",
            &uri,
            Some(&app.cookie),
            Some(&serde_json::to_value(&moved).unwrap()),
        )
        .await,
    )
    .await;
    assert_eq!(links(None).await, link("/about"));
    assert_eq!(
        publish(about.id.to_string(), moved.revision).await,
        StatusCode::OK
    );
    assert_eq!(links(None).await, link("/om-os"));
    assert_eq!(links(Some(CONTENT_KEY)).await, link("/om-os"));
    let content: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert_eq!(content.page.components[2].fields["heading"], "Spørgsmål");

    // Packages validate the same rules: a link to a page the target lacks fails.
    let package = export_package(&app, "/").await;
    let broken = repack(&package, |files| {
        files.get_mut("pages/home.yaml").unwrap()["data"]["components"][2]["fields"]["items"][0]
            ["more"] = json!("no-such-page");
    });
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, broken).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = read(response).await;
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("items entry 1 more"),
        "{body}"
    );
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, package).await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(response).await;
    assert_eq!(result["unchanged"], json!(["/", "/om-os"]));

    // Git push validates drafts against the pushed definitions and rolls back.
    use baddiecore::serialization::{pull, push};
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    let faq_file = dir.path().join("component-types/faq.yaml");
    let yaml = std::fs::read_to_string(&faq_file).unwrap();
    assert!(yaml.contains("kind: group"), "{yaml}");
    edit_yaml(&faq_file, |v| v["fields"][2]["kind"] = json!("text"));
    let error = push(&pool, dir.path(), false, false).unwrap_err();
    assert!(
        error.to_string().contains("field limit must be a string"),
        "{error}"
    );
    let faq = bootstrap(&app)
        .await
        .component_types
        .into_iter()
        .find(|c| c.id == "faq")
        .unwrap();
    assert_eq!(faq.fields[2].kind, FieldKind::Number);
}

#[tokio::test]
async fn a_default_is_a_value_that_its_field_can_take() {
    let app = setup().await;
    let options = json!([{"value":"news", "label":"News"}]);
    for (kind, default, status) in [
        ("date", json!("today"), StatusCode::CREATED),
        ("date", json!("2026-12-24"), StatusCode::BAD_REQUEST),
        ("date", json!(5), StatusCode::BAD_REQUEST),
        ("text", json!("today"), StatusCode::CREATED),
        ("text", json!(true), StatusCode::BAD_REQUEST),
        ("url", json!("/contact"), StatusCode::CREATED),
        ("url", json!("javascript:alert(1)"), StatusCode::BAD_REQUEST),
        ("number", json!(3.5), StatusCode::CREATED),
        ("number", json!("3"), StatusCode::BAD_REQUEST),
        ("boolean", json!(true), StatusCode::CREATED),
        ("select", json!("news"), StatusCode::CREATED),
        ("select", json!("sport"), StatusCode::BAD_REQUEST),
        ("page", json!("home"), StatusCode::BAD_REQUEST),
        ("richtext", json!("Text"), StatusCode::BAD_REQUEST),
    ] {
        let mut field = json!({"name":"field", "label":"Field", "kind":kind, "required":false, "default":default});
        if kind == "select" {
            field["options"] = options.clone();
        }
        let template = json!({"name":format!("{kind} {default}"), "description":"", "regions":[], "fields":[field]});
        let response = call(
            &app.app,
            "POST",
            "/api/admin/templates",
            Some(&app.cookie),
            Some(&template),
        )
        .await;
        assert_eq!(response.status(), status, "{kind} {default}");
        if status == StatusCode::CREATED {
            assert_eq!(
                read::<Value>(response).await["fields"][0]["default"],
                default
            );
        }
    }
}

#[tokio::test]
async fn pages_fields_hold_ordered_links_and_name_the_templates_they_offer() {
    let app = headless_setup().await;
    let templates = "/api/admin/templates";
    let definition = |name: &str, fields: Value| json!({"name":name, "description":"", "regions":[], "fields":fields});
    let article = create_id(&app, templates, definition("Article", json!([]))).await;
    let teasers = |accepted: Value| json!([{"name":"teasers", "label":"Teasers", "kind":"pages", "required":true, "templates":accepted}]);
    for fields in [
        teasers(json!(["missing"])),
        json!([{"name":"note", "label":"Note", "kind":"text", "required":false, "templates":[article]}]),
    ] {
        let wrong = definition("Front", fields);
        assert_eq!(
            send(&app, "POST", templates, Some(&wrong)).await,
            StatusCode::BAD_REQUEST
        );
    }
    let front = create_id(
        &app,
        templates,
        definition("Front", teasers(json!([article]))),
    )
    .await;

    let mut ids = Vec::new();
    for slug in ["/a", "/b", "/c"] {
        let page = json!({"title":format!("Title {slug}"), "slug":slug, "template_id":article});
        ids.push(create_id(&app, "/api/admin/pages", page).await);
    }
    let page = |teasers: Value| json!({"title":"Front", "slug":"/front", "template_id":front, "fields":{"teasers":teasers}});
    for wrong in [
        json!([]),
        json!(ids[0]),
        json!(["missing"]),
        json!([ids[0], ids[0]]),
    ] {
        assert_eq!(
            send(&app, "POST", "/api/admin/pages", Some(&page(wrong.clone()))).await,
            StatusCode::BAD_REQUEST,
            "{wrong}"
        );
    }
    let chosen = json!([ids[2], ids[0]]);
    let front_page = create_id(&app, "/api/admin/pages", page(chosen.clone())).await;
    for id in [&ids[0], &ids[2], &front_page] {
        let uri = format!("/api/admin/pages/{id}/publish");
        assert_eq!(
            send(&app, "POST", &uri, Some(&json!({"revision":1}))).await,
            StatusCode::OK
        );
    }

    // Readers get the order that was chosen, and links to the pages in it.
    let uri = format!("/api/headless/query?template={front}");
    let listing: Value = read(key_call(&app.app, "GET", &uri, CONTENT_KEY, None).await).await;
    assert_eq!(listing["pages"][0]["fields"]["teasers"], chosen);
    let mut linked: Vec<_> = listing["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| link["slug"].as_str().unwrap())
        .collect();
    linked.sort();
    assert_eq!(linked, ["/a", "/c"]);

    // An app fetches what those fields name in one request, in the order it asks for.
    let query = |q: String| {
        let app = app.app.clone();
        async move {
            let uri = format!("/api/headless/query?{q}");
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            let status = response.status();
            let listing: Value = read(response).await;
            let slugs: Vec<_> = listing["pages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|page| page["slug"].as_str().unwrap().to_owned())
                .collect();
            (status, slugs, listing)
        }
    };
    // `/b` is not live, and naming a page twice returns it once.
    let (a, b, c) = (&ids[0], &ids[1], &ids[2]);
    let (_, slugs, listing) = query(format!("id={c}&id={b}&id=missing&id={a}&id={c}")).await;
    assert_eq!(slugs, ["/c", "/a"]);
    assert_eq!(listing["total"], 2);
    let (_, slugs, _) = query(format!("id={c}&id={a}&sort=slug")).await;
    assert_eq!(slugs, ["/a", "/c"]);
    let (_, slugs, _) = query(format!("id={c}&id={front_page}&template={article}")).await;
    assert_eq!(slugs, ["/c"]);
    let (_, slugs, _) = query(format!("id={c}&id={a}&limit=1&offset=1")).await;
    assert_eq!(slugs, ["/a"]);
    // More than the usual 20 come back without asking for a limit.
    let many = |count: usize| (0..count).map(|n| format!("id=x{n}&")).collect::<String>();
    let (_, slugs, listing) = query(format!("{}id={a}", many(99))).await;
    assert_eq!(
        (slugs, &listing["limit"]),
        (vec!["/a".to_owned()], &json!(100))
    );
    let (status, ..) = query(format!("{}id={a}", many(100))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A chosen page and an offered template stay while something names them.
    for (uri, status) in [
        (format!("/api/admin/pages/{}", ids[2]), StatusCode::CONFLICT),
        (
            format!("/api/admin/pages/{}", ids[1]),
            StatusCode::NO_CONTENT,
        ),
        (format!("{templates}/{article}"), StatusCode::CONFLICT),
    ] {
        assert_eq!(send(&app, "DELETE", &uri, None).await, status, "{uri}");
    }
    // The branch has no article, but its front page offers them.
    let names = package_names(&export_package(&app, "/front").await);
    assert!(
        names.contains(&format!("templates/{article}.yaml")),
        "{names:?}"
    );
}

#[tokio::test]
async fn links_in_rich_text_follow_their_page_everywhere_readers_see_them() {
    let app = headless_setup().await;
    let link = |href: &str, page: &str| {
        json!({"type":"doc", "content":[{"type":"paragraph", "content":[
            {"type":"text", "text":"Read more", "marks":[{"type":"link", "attrs":{"href":href, "page":page}}]}
        ]}]})
        .to_string()
    };
    let about = create_test_page(&app, "/about").await;
    let team = link("/about?from=home#team", about.id.as_str());
    // Links in the cells of a table follow the same rules.
    let in_table = |text: &str| {
        let mut document: Value = serde_json::from_str(text).unwrap();
        let cell = json!({"type":"tableCell", "content":document["content"].take()});
        json!({"type":"doc", "content":[{"type":"table", "content":[
            {"type":"tableRow", "content":[cell]}
        ]}]})
        .to_string()
    };
    let text = json!([{"name":"text", "label":"Text", "kind":"richtext", "required":false}]);
    admin_call(
        &app,
        "POST",
        "/api/admin/item-types",
        Some(json!({"id":"note", "name":"Note", "description":"", "fields":text})),
    )
    .await;
    let note = create_id(
        &app,
        "/api/admin/items",
        json!({"type_id":"note", "name":"Note", "fields":{"text":in_table(&team)}}),
    )
    .await;
    let publish = |uri: String, revision: i64| {
        let app = &app;
        async move {
            let body = json!({"revision": revision});
            admin_call(app, "POST", &format!("{uri}/publish"), Some(body)).await
        }
    };
    publish(format!("/api/admin/items/{note}"), 1).await;
    let mut home = find_page(&app, "home").await;
    home.components[0]
        .fields
        .insert("body".into(), team.clone().into());
    let home: Page = serde_json::from_value(
        admin_call(&app, "PUT", "/api/admin/pages/home", Some(json!(home))).await,
    )
    .unwrap();
    publish("/api/admin/pages/home".into(), home.revision).await;

    // The address of the one link in a value, or None when it is plain text.
    let href = |value: &Value| -> Option<String> {
        let document: Value = serde_json::from_str(value.as_str().unwrap()).unwrap();
        let mut block = &document["content"][0];
        if block["type"] == "table" {
            block = &block["content"][0]["content"][0]["content"][0];
        }
        assert_eq!(block["content"][0]["text"], "Read more");
        let mark = &block["content"][0]["marks"][0]["attrs"]["href"];
        mark.as_str().map(String::from)
    };
    let get = |uri: String| {
        let app = app.app.clone();
        async move {
            let response = key_call(&app, "GET", &uri, CONTENT_KEY, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            read::<Value>(response).await
        }
    };
    let on_home = |content: Value| href(&content["page"]["components"][0]["fields"]["body"]);
    let seen = || async {
        let public = call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await;
        let item = get(format!("/api/headless/items/{note}")).await;
        let items = get("/api/headless/items?type=note".into()).await;
        [
            on_home(read(public).await),
            on_home(get("/api/headless/content?slug=/".into()).await),
            href(&item["item"]["fields"]["text"]),
            href(&items["items"][0]["fields"]["text"]),
        ]
    };
    let all = |href: &Option<String>| std::array::from_fn::<_, 4, _>(|_| href.clone());
    let previews = || async {
        let mut found = Vec::new();
        for query in ["", "?edit=true"] {
            let uri = format!("/api/admin/pages/home/preview{query}");
            let token = admin_call(&app, "POST", &uri, None).await["token"].clone();
            let uri = format!("/api/headless/preview?token={}", token.as_str().unwrap());
            found.push(on_home(get(uri).await));
        }
        found
    };

    // Readers get plain text while the page is not live. Editors keep seeing the link they made.
    assert_eq!(seen().await, all(&None));
    let written = Some("/about?from=home#team".to_owned());
    assert_eq!(previews().await, [None, written.clone()]);

    publish(format!("/api/admin/pages/{}", about.id), about.revision).await;
    assert_eq!(seen().await, all(&written));

    // The plan for a move knows that these links follow the page, so nobody has to mend them.
    let plan = format!("/api/admin/pages/{}/move?to=/om-os", about.id);
    let plan = admin_call(&app, "GET", &plan, None).await;
    let dependents = plan["dependents"].as_array().unwrap();
    assert_eq!(dependents.len(), 2, "{plan}");
    for dependent in dependents {
        assert_eq!(dependent["picks_page"], true, "{dependent}");
        assert_eq!(dependent["names_path"], false, "{dependent}");
    }

    // Only the page that moves is published again.
    let mut moved = about.clone();
    moved.slug = path("/om-os");
    let uri = format!("/api/admin/pages/{}", about.id);
    let moved: Page =
        serde_json::from_value(admin_call(&app, "PUT", &uri, Some(json!(moved))).await).unwrap();
    assert_eq!(seen().await, all(&written));
    publish(uri, moved.revision).await;
    let now = Some("/om-os?from=home#team".to_owned());
    assert_eq!(seen().await, all(&now));
    assert_eq!(previews().await, [now.clone(), now]);

    // What editors saved, and what a restore brings back, is untouched.
    assert_eq!(
        find_page(&app, "home").await.components[0].fields["body"],
        team
    );
    let history = admin_call(&app, "GET", "/api/admin/pages/home/history", None).await;
    let entry = &history[0]["id"];
    let version = admin_call(
        &app,
        "GET",
        &format!("/api/admin/pages/home/history/{entry}"),
        None,
    )
    .await;
    assert_eq!(on_home(version["content"].clone()), written);
}

#[tokio::test]
async fn a_save_refuses_a_link_to_what_was_deleted_while_the_editor_was_open() {
    let app = setup().await;
    let link = json!({"name":"link", "label":"Link", "kind":"page", "required":false});
    let kind = create_id(
        &app,
        "/api/admin/item-types",
        json!({"name":"Teacher", "description":"", "fields":[link]}),
    )
    .await;
    let people = json!({"name":"people", "label":"People", "kind":"items", "required":false, "item_types":[kind]});
    let template = create_id(
        &app,
        "/api/admin/templates",
        json!({"name":"Course", "description":"", "regions":[], "fields":[link, people]}),
    )
    .await;
    let teacher = |name: &str| json!({"type_id":kind, "name":name, "fields":{}});
    let (_, mut item) = ask(&app, "POST", "/api/admin/items", teacher("Mette")).await;
    let kept = item["id"].clone();
    let gone = create_id(&app, "/api/admin/items", teacher("Lars")).await;
    let target = create_test_page(&app, "/target").await;
    let course = json!({"title":"Law", "slug":"/law", "template_id":template});
    let (_, course) = ask(&app, "POST", "/api/admin/pages", course).await;

    let with = |fields: Value| {
        let mut page = course.clone();
        page["fields"] = fields;
        page
    };
    let page_uri = format!("/api/admin/pages/{}", course["id"].as_str().unwrap());
    let item_uri = format!("/api/admin/items/{}", kept.as_str().unwrap());
    let target_uri = format!("/api/admin/pages/{}", target.id);
    let gone_uri = format!("/api/admin/items/{gone}");
    for uri in [&target_uri, &gone_uri] {
        assert_eq!(
            send(&app, "DELETE", uri, None).await,
            StatusCode::NO_CONTENT
        );
    }
    item["fields"] = json!({"link":target.id});
    for (uri, body, error) in [
        (
            &page_uri,
            with(json!({"link":target.id, "people":[kept]})),
            "field link must reference an existing page",
        ),
        (
            &page_uri,
            with(json!({"people":[kept, gone]})),
            "field people must be existing shared items",
        ),
        (
            &item_uri,
            item,
            "field link must reference an existing page",
        ),
    ] {
        let (status, answer) = ask(&app, "PUT", uri, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert!(
            answer["error"].as_str().unwrap().contains(error),
            "{answer}"
        );
    }
    save(&app, with(json!({"link":course["id"], "people":[kept]}))).await;
}
