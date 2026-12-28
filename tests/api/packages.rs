//! Packages that carry pages between installations.
use super::*;

#[tokio::test]
async fn packages_move_page_branches_between_installations_as_drafts() {
    let source = setup().await;
    let template: Value = read(
        call(
            &source.app,
            "POST",
            "/api/admin/templates",
            Some(&source.cookie),
            Some(&json!({"name":"Article","description":"","regions":[
                {"name":"main","allowed_component_types":["text"],"max_components":5}]})),
        )
        .await,
    )
    .await;
    let template_id = template["id"].as_str().unwrap().to_owned();
    let response = call(
        &source.app,
        "POST",
        "/api/admin/pages",
        Some(&source.cookie),
        Some(&json!({"title":"News","slug":"/news","template_id":template_id})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let news: Page = read(response).await;
    let story = create_test_page(&source, "/news/story").await;
    create_test_page(&source, "/newspaper").await;
    // Definitions already on the target belong to Git and must not be overwritten.
    let mut homepage = bootstrap(&source)
        .await
        .templates
        .into_iter()
        .find(|t| t.id == "homepage")
        .unwrap();
    homepage.description = "Changed only on the source".into();
    let response = call(
        &source.app,
        "PUT",
        "/api/admin/templates/homepage",
        Some(&source.cookie),
        Some(&homepage),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let package = export_package(&source, "/news").await;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package.clone())).unwrap();
    let names = package_names(&package);
    assert!(names.contains(&format!("pages/{}.yaml", news.id)));
    assert!(names.contains(&format!("pages/{}.yaml", story.id)));
    assert!(names.contains(&format!("templates/{template_id}.yaml")));
    assert!(names.contains(&"component-types/text.yaml".to_owned()));
    assert_eq!(names.iter().filter(|n| n.starts_with("pages/")).count(), 2);
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name(&format!("pages/{}.yaml", news.id)).unwrap(),
        &mut text,
    )
    .unwrap();
    assert!(text.contains("slug: /news") && !text.contains("revision"));

    let target = setup().await;
    let original = bootstrap(&target).await;
    // A different page already owns one of the paths: nothing is installed.
    let blocker = create_test_page(&target, "/news/story").await;
    let before = serde_json::to_value(bootstrap(&target).await).unwrap();
    let response = raw_call(
        &target.app,
        "POST",
        "/api/admin/package",
        &target.cookie,
        package.clone(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        serde_json::to_value(bootstrap(&target).await).unwrap(),
        before
    );
    let response = call(
        &target.app,
        "DELETE",
        &format!("/api/admin/pages/{}", blocker.id),
        Some(&target.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = raw_call(
        &target.app,
        "POST",
        "/api/admin/package",
        &target.cookie,
        package.clone(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(response).await;
    assert_eq!(result["created"], json!(["/news", "/news/story"]));
    assert_eq!(result["templates_added"], 1);
    assert_eq!(result["component_types_added"], 0);
    let installed = bootstrap(&target).await;
    let page = installed.pages.iter().find(|p| p.id == news.id).unwrap();
    assert_eq!((page.revision, page.published_revision), (1, None));
    assert_eq!(page.template_id.as_str(), template_id);
    assert_eq!(installed.templates.len(), original.templates.len() + 1);
    assert_eq!(
        installed
            .templates
            .iter()
            .find(|t| t.id == "homepage")
            .unwrap()
            .description,
        original
            .templates
            .iter()
            .find(|t| t.id == "homepage")
            .unwrap()
            .description
    );

    // Reinstalling is idempotent; changed pages get the target's next revision.
    let result: Value = read(
        raw_call(
            &target.app,
            "POST",
            "/api/admin/package",
            &target.cookie,
            package,
        )
        .await,
    )
    .await;
    assert_eq!(result["unchanged"], json!(["/news", "/news/story"]));
    let mut renamed = news.clone();
    renamed.title = "Latest news".into();
    let response = call(
        &source.app,
        "PUT",
        &format!("/api/admin/pages/{}", news.id),
        Some(&source.cookie),
        Some(&renamed),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(
        raw_call(
            &target.app,
            "POST",
            "/api/admin/package",
            &target.cookie,
            export_package(&source, "/news").await,
        )
        .await,
    )
    .await;
    assert_eq!(result["updated"], json!(["/news"]));
    let page = bootstrap(&target)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == news.id)
        .unwrap();
    assert_eq!((page.title.as_str(), page.revision), ("Latest news", 2));

    // The whole site exports from "/"; empty paths and junk uploads are rejected.
    let site = export_package(&source, "/").await;
    assert_eq!(
        package_names(&site)
            .iter()
            .filter(|n| n.starts_with("pages/"))
            .count(),
        4
    );
    for (method, uri, body) in [
        ("GET", "/api/admin/package?path=/missing", Vec::new()),
        ("POST", "/api/admin/package", b"not a zip".to_vec()),
    ] {
        let response = raw_call(&target.app, method, uri, &target.cookie, body).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[tokio::test]
async fn packages_are_admin_only() {
    let app = setup().await;
    members(&app).await;
    let package = export_package(&app, "/").await;
    let members = member_app(&app);
    for cookie in ["editor", "reviewer"] {
        let response = raw_call(
            &members,
            "GET",
            "/api/admin/package?path=/",
            cookie,
            Vec::new(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        // Junk gets 403, not 400: non-admins are refused before the server unzips anything.
        for body in [package.clone(), b"not a zip".to_vec()] {
            let response = raw_call(&members, "POST", "/api/admin/package", cookie, body).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    let response = raw_call(&members, "POST", "/api/admin/package", "admin", package).await;
    assert_eq!(response.status(), StatusCode::OK);
}
