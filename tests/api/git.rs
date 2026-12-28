//! The `pull` and `push` commands, which keep definitions and content in Git.
use super::*;

#[tokio::test]
async fn cli_pull_push_round_trip_definitions_and_dry_run_rolls_back() {
    use std::process::Command;
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let run = |command: &str, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_baddiecore"))
            .arg(command)
            .arg(dir.path())
            .args(flags)
            .env("DATABASE_URL", &app.db.url)
            .output()
            .unwrap()
    };
    let ok = |command: &str, flags: &[&str]| {
        let result = run(command, flags);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    ok("pull", &[]);
    assert!(!dir.path().join("pages").exists());
    let template_path = dir.path().join("templates/homepage.yaml");
    let original = std::fs::read(&template_path).unwrap();
    ok("pull", &[]);
    assert_eq!(std::fs::read(&template_path).unwrap(), original);
    edit_yaml(&template_path, |v| {
        v["description"] = json!("Reviewed in git")
    });
    ok("push", &["--dry-run"]);
    assert_ne!(
        bootstrap(&app).await.templates[0].description,
        "Reviewed in git"
    );
    ok("push", &[]);
    assert_eq!(
        bootstrap(&app).await.templates[0].description,
        "Reviewed in git"
    );
    // Content pages never travel through Git; they use packages.
    assert!(!run("pull", &["--pages"]).status.success());
    assert!(!dir.path().join("pages").exists());
}

#[tokio::test]
async fn imports_validate_existing_drafts_and_preserve_live_snapshots() {
    use baddiecore::serialization::{pull, push};
    let app = setup().await;
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        call(
            &app.app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&app.cookie),
            Some(&json!({"revision": 1}))
        )
        .await
        .status(),
        StatusCode::OK
    );
    pull(&pool, dir.path(), false).unwrap();
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    let component_type_path = dir.path().join("component-types/hero.yaml");
    let field = |required| json!({"name":"new_field","label":"New field","kind":"text","required":required});
    edit_yaml(&component_type_path, |v| {
        v["fields"].as_array_mut().unwrap().push(field(true))
    });
    // A required field would break the home draft, so nothing changes.
    assert!(push(&pool, dir.path(), false, false).is_err());
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    edit_yaml(&component_type_path, |v| {
        *v["fields"].as_array_mut().unwrap().last_mut().unwrap() = field(false)
    });
    push(&pool, dir.path(), false, true).unwrap();
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    push(&pool, dir.path(), false, false).unwrap();
    let data = bootstrap(&app).await;
    let hero = data
        .component_types
        .iter()
        .find(|c| c.id == "hero")
        .unwrap();
    assert!(hero.fields.iter().any(|f| f.name == "new_field"));
    assert_eq!(
        (data.pages[0].revision, data.pages[0].published_revision),
        (1, Some(1))
    );
    let live: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert!(
        !live
            .component_types
            .iter()
            .find(|c| c.id == "hero")
            .unwrap()
            .fields
            .iter()
            .any(|f| f.name == "new_field")
    );
    // Definitions reach another initialized instance; its pages are untouched.
    let other = setup().await;
    let other_pool = Pool::new(Opts::from_url(&other.db.url).unwrap()).unwrap();
    let pages = bootstrap(&other).await.pages;
    push(&other_pool, dir.path(), false, false).unwrap();
    let imported = bootstrap(&other).await;
    assert_eq!(imported.pages, pages);
    let hero = imported
        .component_types
        .iter()
        .find(|c| c.id == "hero")
        .unwrap();
    assert!(hero.fields.iter().any(|f| f.name == "new_field"));
}

#[tokio::test]
async fn package_path_swaps_are_atomic_and_bring_missing_definitions() {
    let app = setup().await;
    let first = create_test_page(&app, "/first").await;
    let second = create_test_page(&app, "/second").await;
    let package = export_package(&app, "/").await;
    let first_entry = format!("pages/{}.yaml", first.id);
    let second_entry = format!("pages/{}.yaml", second.id);
    let install = |app: &TestApp, body| {
        let (router, cookie) = (app.app.clone(), app.cookie.clone());
        async move { raw_call(&router, "POST", "/api/admin/package", &cookie, body).await }
    };
    let half = repack(&package, |files| {
        files.get_mut(&first_entry).unwrap()["data"]["slug"] = json!("/second")
    });
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    assert_eq!(install(&app, half).await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    let swapped = repack(&package, |files| {
        files.get_mut(&first_entry).unwrap()["data"]["slug"] = json!("/second");
        files.get_mut(&second_entry).unwrap()["data"]["slug"] = json!("/first");
    });
    assert_eq!(install(&app, swapped).await.status(), StatusCode::OK);
    let pages = bootstrap(&app).await.pages;
    let slug = |id: &str| pages.iter().find(|p| p.id == id).unwrap().slug.clone();
    assert_eq!(
        (slug(first.id.as_str()), slug(second.id.as_str())),
        (path("/second"), path("/first"))
    );

    // New definitions arrive with the pages that use them in another installation.
    let bundled = repack(&package, |files| {
        let mut component_type = files["component-types/text.yaml"].clone();
        component_type["data"]["id"] = json!("package-component");
        files.insert(
            "component-types/package-component.yaml".into(),
            component_type,
        );
        let mut template = files["templates/homepage.yaml"].clone();
        template["data"]["id"] = json!("package-template");
        template["data"]["regions"][0]["allowed_component_types"] = json!(["package-component"]);
        files.insert("templates/package-template.yaml".into(), template);
        files.get_mut(&second_entry).unwrap()["data"]["template_id"] = json!("package-template");
    });
    let other = setup().await;
    let response = install(&other, bundled).await;
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = read(response).await;
    assert_eq!(
        (
            result["component_types_added"].clone(),
            result["templates_added"].clone()
        ),
        (json!(1), json!(1))
    );
    let imported = bootstrap(&other).await;
    let page = imported.pages.iter().find(|p| p.id == second.id).unwrap();
    assert_eq!(page.template_id, "package-template");
    assert_eq!((page.revision, page.published_revision), (1, None));
}

#[tokio::test]
async fn forced_pull_repairs_malformed_exports_and_never_reads_pages() {
    use baddiecore::serialization::{pull, push};
    let app = setup().await;
    let pool = Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    pull(&pool, dir.path(), false).unwrap();
    let hero = dir.path().join("component-types/hero.yaml");
    let original = std::fs::read(&hero).unwrap();
    let obsolete = dir.path().join("component-types/deleted.yaml");
    let notes = dir.path().join("component-types/notes.txt");
    std::fs::write(&hero, "invalid: [").unwrap();
    std::fs::write(&obsolete, "invalid too: [").unwrap();
    std::fs::write(&notes, "keep this").unwrap();
    // Both are file-side changes that pull leaves for push, which rejects them.
    let sync = pull(&pool, dir.path(), false).unwrap();
    assert_eq!(sync.pending.len(), 2);
    assert_eq!(std::fs::read_to_string(&hero).unwrap(), "invalid: [");
    assert!(push(&pool, dir.path(), false, false).is_err());
    pull(&pool, dir.path(), true).unwrap();
    assert_eq!(std::fs::read(&hero).unwrap(), original);
    assert!(!obsolete.exists());
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "keep this");
    assert!(!dir.path().join("pages").exists());
    // This would fail if pull still deserialized pages.
    pool.get_conn()
        .unwrap()
        .query_drop("UPDATE pages SET data='not json'")
        .unwrap();
    pull(&pool, dir.path(), true).unwrap();
}

#[tokio::test]
async fn deletions_travel_through_git_without_resurrection_or_lost_work() {
    use baddiecore::serialization::{Side, pull, push, status};
    let repo = tempfile::tempdir().unwrap();
    let dir = repo.path();
    let pool = |app: &TestApp| Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap();
    let (alice, bob, prod) = (setup().await, setup().await, setup().await);
    let (alice_db, bob_db, prod_db) = (pool(&alice), pool(&bob), pool(&prod));
    // Pushing requires an export directory that tracks the group.
    assert!(push(&bob_db, dir, false, false).is_err());

    let article: Value = read(
        call(
            &alice.app,
            "POST",
            "/api/admin/templates",
            Some(&alice.cookie),
            Some(&json!({"name":"Article","description":"","regions":[
                {"name":"main","allowed_component_types":["text"],"max_components":5}]})),
        )
        .await,
    )
    .await;
    let article = article["id"].as_str().unwrap().to_owned();
    let article_file = dir.join(format!("templates/{article}.yaml"));
    pull(&alice_db, dir, false).unwrap();
    assert!(article_file.exists() && dir.join("baddiecore.yaml").exists());
    for db in [&bob_db, &prod_db] {
        let sync = push(db, dir, false, false).unwrap();
        assert_eq!(sync.applied.len(), 1, "{:?}", sync.applied);
        assert_eq!(sync.applied[0].action, "added");
    }

    // Alice deletes the template in her CMS; pull deletes its file.
    let uri = format!("/api/admin/templates/{article}");
    assert_eq!(
        send(&alice, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&alice, "DELETE", &uri, None).await,
        StatusCode::NOT_FOUND
    );
    let sync = pull(&alice_db, dir, false).unwrap();
    assert_eq!(sync.applied[0].action, "deleted");
    assert!(!article_file.exists());

    // Bob sees an incoming deletion. Pulling first must not export the template back.
    let changes = status(&bob_db, dir).unwrap();
    assert_eq!(
        (changes[0].side, changes[0].action),
        (Side::Files, "deleted")
    );
    let sync = pull(&bob_db, dir, false).unwrap();
    assert!(sync.applied.is_empty() && !article_file.exists());
    push(&bob_db, dir, false, false).unwrap();
    assert!(template(&bob, &article).await.is_none());
    assert!(status(&bob_db, dir).unwrap().is_empty());

    // Work that exists only in Bob's database survives his push, waiting for his pull.
    let landing: Value = read(
        call(
            &bob.app,
            "POST",
            "/api/admin/templates",
            Some(&bob.cookie),
            Some(&json!({"name":"Landing","description":"","regions":[
                {"name":"main","allowed_component_types":["hero"],"max_components":5}]})),
        )
        .await,
    )
    .await;
    let landing = landing["id"].as_str().unwrap().to_owned();
    let sync = push(&bob_db, dir, false, false).unwrap();
    assert_eq!(sync.pending.len(), 1);
    assert_eq!(sync.pending[0].side, Side::Database);
    assert!(template(&bob, &landing).await.is_some());

    // A template still used by pages is not deleted; the push changes nothing.
    let response = call(
        &prod.app,
        "POST",
        "/api/admin/pages",
        Some(&prod.cookie),
        Some(&json!({"title":"News","slug":"/news","template_id":article})),
    )
    .await;
    let news: Page = read(response).await;
    let error = push(&prod_db, dir, false, false).unwrap_err();
    assert!(
        error
            .0
            .contains(&format!("template {article} is still used by page /news")),
        "{error}"
    );
    assert!(template(&prod, &article).await.is_some());
    let uri = format!("/api/admin/pages/{}", news.id);
    assert_eq!(
        send(&prod, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
    push(&prod_db, dir, false, false).unwrap();
    assert!(template(&prod, &article).await.is_none());

    // Component types in use by templates or pages cannot be deleted through the API either.
    let response = call(
        &alice.app,
        "DELETE",
        "/api/admin/component-types/cards",
        Some(&alice.cookie),
        None::<&Value>,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: Value = read(response).await;
    assert_eq!(
        error["error"],
        "component type cards is still used by template Homepage"
    );
    let mut homepage = template(&alice, "homepage").await.unwrap();
    homepage.regions[0]
        .allowed_component_types
        .retain(|c| c != "cards");
    homepage.description = "Without cards".into();
    let body = serde_json::to_value(&homepage).unwrap();
    assert_eq!(
        send(&alice, "PUT", "/api/admin/templates/homepage", Some(&body)).await,
        StatusCode::OK
    );
    assert_eq!(
        send(&alice, "DELETE", "/api/admin/component-types/cards", None).await,
        StatusCode::NO_CONTENT
    );
    pull(&alice_db, dir, false).unwrap();
    assert!(!dir.join("component-types/cards.yaml").exists());

    // Bob also edited the homepage, so it conflicts; neither command guesses.
    let mut mine = template(&bob, "homepage").await.unwrap();
    mine.description = "Bob's version".into();
    let body = serde_json::to_value(&mine).unwrap();
    send(&bob, "PUT", "/api/admin/templates/homepage", Some(&body)).await;
    let before = std::fs::read(dir.join("templates/homepage.yaml")).unwrap();
    assert!(push(&bob_db, dir, false, false).is_err());
    assert!(pull(&bob_db, dir, false).is_err());
    assert_eq!(
        std::fs::read(dir.join("templates/homepage.yaml")).unwrap(),
        before
    );
    assert!(
        bootstrap(&bob)
            .await
            .component_types
            .iter()
            .any(|c| c.id == "cards")
    );
    // Forcing makes Bob's database mirror the files, discarding his homepage edit and his
    // unpulled template. A dry run shows that first.
    let sync = push(&bob_db, dir, true, true).unwrap();
    assert!(
        sync.applied
            .iter()
            .any(|c| c.action == "deleted" && c.path.contains(&landing))
    );
    let sync = push(&bob_db, dir, true, false).unwrap();
    assert!(sync.pending.is_empty());
    assert!(template(&bob, &landing).await.is_none());
    assert_eq!(
        template(&bob, "homepage").await.unwrap().description,
        "Without cards"
    );
    assert!(
        !bootstrap(&bob)
            .await
            .component_types
            .iter()
            .any(|c| c.id == "cards")
    );

    // A new developer's seeded starter items follow the repository instead of returning.
    let carol = setup().await;
    let carol_db = pool(&carol);
    pull(&carol_db, dir, false).unwrap();
    assert!(!dir.join("component-types/cards.yaml").exists());
    push(&carol_db, dir, false, false).unwrap();
    assert!(
        !bootstrap(&carol)
            .await
            .component_types
            .iter()
            .any(|c| c.id == "cards")
    );
    assert!(status(&carol_db, dir).unwrap().is_empty());
}
