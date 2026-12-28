//! Components inside the regions of other components.
use super::*;

fn placed(id: &str, type_id: &str, region: &str, parent: Option<&str>) -> Value {
    let mut component =
        json!({"id": id, "type_id": type_id, "region": region, "fields": {"title": id}});
    if let Some(parent) = parent {
        component["parent"] = json!(parent);
    }
    component
}

fn component_ids(content: &Value) -> Vec<&str> {
    let components = content["page"]["components"].as_array().unwrap();
    components
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect()
}

/// Registers an accordion whose sections hold text, or accordions again, and allows it on
/// the homepage. A section's region has the name of the template's, to catch mix-ups.
async fn allow_accordions(app: &TestApp) {
    let title = json!([{"name": "title", "label": "Title", "kind": "text", "required": true}]);
    let kind = |id: &str, regions: Value| {
        json!({"id": id, "name": id, "description": "", "renderer": "external",
            "fields": title, "regions": regions})
    };
    let sections =
        json!([{"name": "sections", "allowed_component_types": ["section"], "max_components": 3}]);
    let main = json!([{"name": "main", "allowed_component_types": ["text", "accordion"], "max_components": 2}]);
    for (id, regions, expected) in [
        // Types that allow each other: the first is registered again once the second exists.
        ("accordion", sections.clone(), StatusCode::BAD_REQUEST),
        ("accordion", json!([]), StatusCode::CREATED),
        ("section", main, StatusCode::CREATED),
        ("accordion", sections, StatusCode::OK),
    ] {
        let uri = format!("/api/headless/component-types/{id}");
        let response = key_call(
            &app.app,
            "PUT",
            &uri,
            COMPONENT_KEY,
            Some(&kind(id, regions)),
        )
        .await;
        assert_eq!(response.status(), expected, "{id}");
    }
    let mut homepage = serde_json::to_value(template(app, "homepage").await.unwrap()).unwrap();
    homepage["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(json!("accordion"));
    admin_call(app, "PUT", "/api/admin/templates/homepage", Some(homepage)).await;
}

#[tokio::test]
async fn components_nest_by_the_rules_of_their_parents_regions() {
    let app = headless_setup().await;
    allow_accordions(&app).await;
    let mut home = serde_json::to_value(find_page(&app, "home").await).unwrap();
    let mut save = async |components: Vec<Value>| -> Result<(), String> {
        home["components"] = json!(components);
        let uri = "/api/admin/pages/home";
        let response = call(&app.app, "PUT", uri, Some(&app.cookie), Some(&home)).await;
        let status = response.status();
        let body: Value = read(response).await;
        if status == StatusCode::OK {
            assert_eq!(body["components"], home["components"]);
            home = body;
            return Ok(());
        }
        assert_eq!(status, StatusCode::BAD_REQUEST);
        Err(body["error"].as_str().unwrap().to_owned())
    };
    let (acc, one, two) = (
        placed("acc", "accordion", "main", None),
        placed("one", "section", "sections", Some("acc")),
        placed("two", "section", "sections", Some("acc")),
    );
    let text = |id: &str, parent: &str| placed(id, "text", "main", Some(parent));
    // Each section may hold two, whatever the other holds. A child may come before its parent.
    save(vec![
        text("a", "one"),
        text("b", "one"),
        text("c", "two"),
        text("d", "two"),
        two.clone(),
        one.clone(),
        acc.clone(),
    ])
    .await
    .unwrap();
    let section = |id: &str, parent: &str| placed(id, "section", "sections", Some(parent));
    let accordion = |id: &str, parent: &str| placed(id, "accordion", "main", Some(parent));
    let five = vec![
        acc.clone(),
        one.clone(),
        accordion("in", "one"),
        section("deep", "in"),
        text("last", "deep"),
    ];
    save(five.clone()).await.unwrap();
    let with = |more: Value| five.iter().cloned().chain([more]).collect::<Vec<_>>();
    let mut six = five.clone();
    six[4] = accordion("last", "deep");
    six.push(section("six", "last"));
    for (components, message) in [
        (six, "more than 5 levels deep"),
        (
            with(text("x", "gone")),
            "inside gone, which is not on the page",
        ),
        (
            with(placed("x", "text", "sections", Some("acc"))),
            "not allowed in region sections",
        ),
        (
            with(placed("x", "text", "aside", Some("one"))),
            "unknown region: aside",
        ),
        // "sections" is a region of the accordion, not of the page.
        (
            with(placed("x", "section", "sections", None)),
            "unknown region: sections",
        ),
        (
            vec![
                acc.clone(),
                one.clone(),
                text("a", "one"),
                text("b", "one"),
                text("c", "one"),
            ],
            "region main exceeds maximum",
        ),
        (
            vec![accordion("p", "q"), section("q", "p")],
            "or inside itself",
        ),
    ] {
        let error = save(components).await.unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    // A type that others allow, and a region that a draft fills, both stay.
    let deleted = send(&app, "DELETE", "/api/admin/component-types/section", None).await;
    assert_eq!(deleted, StatusCode::CONFLICT);
    let uri = "/api/headless/component-types/section";
    let bare = json!({"id": "section", "name": "section", "description": "", "renderer": "external",
        "fields": [{"name": "title", "label": "Title", "kind": "text", "required": true}]});
    let response = key_call(&app.app, "PUT", uri, COMPONENT_KEY, Some(&bare)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn hiding_a_component_takes_everything_inside_it_off_each_version() {
    let app = headless_setup().await;
    allow_accordions(&app).await;
    let uri = "/api/admin/pages/home";
    let mut home = serde_json::to_value(find_page(&app, "home").await).unwrap();
    home["components"] = json!([
        placed("inner", "text", "main", Some("one")),
        placed("moved", "text", "main", Some("one")),
        placed("one", "section", "sections", Some("acc")),
        placed("acc", "accordion", "main", None),
        placed("after", "text", "main", None),
    ]);
    let mut home = admin_call(&app, "PUT", uri, Some(home)).await;
    let revision = json!({"revision": home["revision"]});
    let publish = "/api/admin/pages/home/publish";
    admin_call(&app, "POST", publish, Some(revision)).await;
    let live = async || -> Value {
        let uri = "/api/headless/content?slug=/";
        read(key_call(&app.app, "GET", uri, CONTENT_KEY, None).await).await
    };
    let content = live().await;
    assert_eq!(content["page"]["components"][0]["parent"], "one");
    assert!(content["page"]["components"][3].get("parent").is_none());
    let types = content["component_types"].as_array().unwrap();
    let section = types.iter().find(|t| t["id"] == "section").unwrap();
    assert_eq!(section["regions"][0]["name"], "main");

    // The draft moves a component out, but the live version still has it in the section.
    home["components"][1]
        .as_object_mut()
        .unwrap()
        .remove("parent");
    let home = admin_call(&app, "PUT", uri, Some(home)).await;
    let mut home = admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/components/acc/unpublish",
        Some(json!({"revision": home["revision"]})),
    )
    .await;
    let content = live().await;
    assert_eq!(component_ids(&content), ["after"]);
    assert_eq!(content["component_types"].as_array().unwrap().len(), 1);

    // Only the accordion is marked, so showing it again brings back what is inside it.
    let hidden = |page: &Value| -> Vec<String> {
        let components = page["components"].as_array().unwrap().iter();
        let hidden = components.filter(|c| c["hidden"] == true);
        hidden.map(|c| c["id"].as_str().unwrap().into()).collect()
    };
    assert_eq!(hidden(&home), ["acc"]);
    let submit = "/api/admin/pages/home/submit";
    let revision = json!({"revision": home["revision"]});
    let review = admin_call(&app, "POST", submit, Some(revision.clone())).await;
    assert_eq!(component_ids(&review["content"]), ["moved", "after"]);
    admin_call(&app, "POST", publish, Some(revision)).await;
    assert_eq!(component_ids(&live().await), ["moved", "after"]);
    home["components"][3]["hidden"] = json!(false);
    let home = admin_call(&app, "PUT", uri, Some(home)).await;
    let revision = json!({"revision": home["revision"]});
    admin_call(&app, "POST", publish, Some(revision)).await;
    assert_eq!(component_ids(&live().await).len(), 5);
}

#[tokio::test]
async fn a_file_that_only_a_nested_component_links_to_is_kept_and_must_exist() {
    let app = headless_setup().await;
    allow_accordions(&app).await;
    let pdf: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "prices.pdf", PDF.to_vec()).await).await;
    let uri = "/api/admin/pages/home";
    let mut home = serde_json::to_value(find_page(&app, "home").await).unwrap();
    let with_link = |href: &str| {
        let mut text = placed("inner", "text", "main", Some("one"));
        text["fields"]["body"] = json!({"type":"doc","content":[{"type":"paragraph","content":[
            {"type":"text","text":"Prices","marks":[{"type":"link","attrs":{"href":href}}]}]}]})
        .to_string()
        .into();
        json!([
            text,
            placed("one", "section", "sections", Some("acc")),
            placed("acc", "accordion", "main", None),
        ])
    };
    home["components"] = with_link("/media/00000000-0000-4000-8000-000000000000/gone.pdf");
    assert_eq!(
        send(&app, "PUT", uri, Some(&home)).await,
        StatusCode::BAD_REQUEST
    );
    home["components"] = with_link(&pdf.path());
    let home = admin_call(&app, "PUT", uri, Some(home)).await;
    let media = format!("/api/admin/media/{}", pdf.id.as_str());
    assert_eq!(
        send(&app, "DELETE", &media, None).await,
        StatusCode::CONFLICT
    );
    let revision = json!({"revision": home["revision"]});
    admin_call(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(revision),
    )
    .await;
    let live = "/api/headless/content?slug=/";
    let content: Content = read(key_call(&app.app, "GET", live, CONTENT_KEY, None).await).await;
    assert_eq!(content.media, vec![pdf]);
}

#[tokio::test]
async fn nested_types_travel_in_packages_git_and_the_agents_schema() {
    use baddiecore::serialization::{pull, push};
    let source = headless_setup().await;
    allow_accordions(&source).await;
    let mut home = serde_json::to_value(find_page(&source, "home").await).unwrap();
    home["components"] = json!([
        placed("acc", "accordion", "main", None),
        placed("one", "section", "sections", Some("acc")),
        placed("inner", "text", "main", Some("one")),
    ]);
    let home = admin_call(&source, "PUT", "/api/admin/pages/home", Some(home)).await;
    let package = export_package(&source, "/").await;
    // No template allows a section; the accordion does.
    assert!(package_names(&package).contains(&"component-types/section.yaml".to_owned()));
    let target = setup().await;
    let mut homepage = package_entries(&package)["templates/homepage.yaml"].clone();
    homepage["data"]["id"] = json!("accordions");
    let package = repack(&package, |entries| {
        entries.remove("templates/homepage.yaml");
        entries.insert("templates/accordions.yaml".into(), homepage);
        entries.get_mut("pages/home.yaml").unwrap()["data"]["template_id"] = json!("accordions");
    });
    let uri = "/api/admin/package";
    let response = raw_call(&target.app, "POST", uri, &target.cookie, package).await;
    assert_eq!(response.status(), StatusCode::OK);
    let installed = serde_json::to_value(find_page(&target, "home").await).unwrap();
    assert_eq!(installed["components"], home["components"]);

    // Types that allow each other are created and deleted together.
    let (a, b) = (setup().await, setup().await);
    allow_types(&a).await;
    let pool = |app: &TestApp| Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    pull(&pool(&a), directory.path(), false).unwrap();
    push(&pool(&b), directory.path(), false, false).unwrap();
    let types = bootstrap(&b).await.component_types;
    let left = types.iter().find(|t| t.id == "left").unwrap();
    assert_eq!(left.regions[0].allowed_component_types[0], "right");
    for name in ["left", "right"] {
        let path = directory
            .path()
            .join(format!("component-types/{name}.yaml"));
        std::fs::remove_file(path).unwrap();
    }
    push(&pool(&b), directory.path(), false, false).unwrap();
    let types = bootstrap(&b).await.component_types;
    assert!(types.iter().all(|t| t.id != "left" && t.id != "right"));

    let app = mcp_setup().await;
    allow_types(&app).await;
    let token = agent_token(&app, &app.cookie, true).await;
    let mut homepage = serde_json::to_value(template(&app, "homepage").await.unwrap()).unwrap();
    homepage["regions"][0]["allowed_component_types"] = json!(["left"]);
    homepage["id"] = json!("small");
    let small = admin_call(&app, "POST", "/api/admin/templates", Some(homepage)).await;
    let query = json!({"template_id": small["id"]});
    let schema = tool(&app, &token, "get_schema", query).await.unwrap();
    let types = schema["component_types"].as_array().unwrap();
    assert_eq!(types.len(), 2, "{types:?}");
}

/// Two component types, each allowed inside the other.
async fn allow_types(app: &TestApp) {
    let mut conn = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    for (id, other) in [("left", "right"), ("right", "left")] {
        let data = json!({"id": id, "name": id, "description": "", "renderer": "external", "fields": [],
            "regions": [{"name": "in", "allowed_component_types": [other], "max_components": 1}]});
        conn.exec_drop(
            "INSERT INTO component_types(id,data) VALUES(?,?)",
            (id, data.to_string()),
        )
        .unwrap();
    }
}
