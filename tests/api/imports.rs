//! Imports from files and from a Sitecore export.
use super::*;

/// A package of two linked pages and an image that the first one shows.
fn media_package(file: &std::path::Path, title: &str, image: &[u8]) {
    let page = |id: &str, slug: &str, title: &str, fields: Value| {
        json!({"schema_version":2,"kind":"page","data":{"id":id,"title":title,"slug":slug,
            "template_id":"homepage","components":[
                {"id":"hero","type_id":"hero","region":"main","fields":fields}]}})
    };
    let first = page(
        "first",
        "/first",
        title,
        json!({"title":"First","image":IMPORTED_IMAGE}),
    );
    let second = page("second", "/second", "Second", json!({"title":"Second"}));
    let media = json!({"schema_version":2,"kind":"media","data":{
        "id":IMPORTED_IMAGE,"filename":"cover.png","alt":"A cover","folder":" Covers "}});
    let mut zip = zip::ZipWriter::new(std::fs::File::create(file).unwrap());
    let mut add = |name: &str, bytes: &[u8]| {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, bytes).unwrap();
    };
    for (name, value) in [
        ("pages/first.yaml".to_owned(), first),
        ("pages/second.yaml".to_owned(), second),
        (format!("media/{IMPORTED_IMAGE}.yaml"), media),
    ] {
        add(&name, serde_yaml_ng::to_string(&value).unwrap().as_bytes());
    }
    add(&format!("media/{IMPORTED_IMAGE}"), image);
    zip.finish().unwrap();
}

#[tokio::test]
async fn file_imports_bring_media_and_keep_later_edits() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let file = dir.path().join("site.zip");
    let name = file.to_str().unwrap();
    let stored_image = store.join(IMPORTED_IMAGE);
    let title = async |id: &str| find_page(&app, id).await.title;
    media_package(&file, "First", PNG);

    // Without --apply the import only reports.
    let before = serde_json::to_value(bootstrap(&app).await).unwrap();
    let (ok, text) = package_cli(&app, &store, &["import", name]);
    assert!(ok, "{text}");
    assert!(text.contains("added     page /first") && text.contains("3 added"));
    assert_eq!(serde_json::to_value(bootstrap(&app).await).unwrap(), before);
    assert!(!stored_image.exists());

    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(ok, "{text}");
    assert_eq!(std::fs::read(&stored_image).unwrap(), PNG);
    let page = find_page(&app, "first").await;
    assert_eq!((page.revision, page.published_revision), (1, None));
    let library = bootstrap(&app).await.media;
    assert_eq!(library[0].folder, "Covers");
    assert_eq!(library[0].media.alt, "A cover");
    assert_eq!(library[0].media.size, PNG.len() as i64);
    let (_, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(text.contains("0 added, 0 modified, 3 unchanged"), "{text}");

    // An editor changes one page; the source then changes the other, then both.
    let mut edited = find_page(&app, "second").await;
    edited.title = "Edited here".into();
    admin_call(
        &app,
        "PUT",
        "/api/admin/pages/second",
        Some(serde_json::to_value(&edited).unwrap()),
    )
    .await;
    // Pulling definitions into a new folder forgets Git's record, not the import's.
    baddiecore::serialization::pull(
        &Pool::new(Opts::from_url(&app.db.url).unwrap()).unwrap(),
        &dir.path().join("git"),
        false,
    )
    .unwrap();
    media_package(&file, "First again", PNG);
    let (_, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(
        text.contains("0 added, 1 modified, 1 unchanged, 1 kept"),
        "{text}"
    );
    assert_eq!(title("first").await, "First again");
    assert_eq!(title("second").await, "Edited here");
    let (_, text) = package_cli(&app, &store, &["import", name, "--apply", "--force"]);
    assert!(text.contains("1 modified"), "{text}");
    assert_eq!(title("second").await, "Second");

    // Browsers keep media for good, so an ID never gets other bytes.
    media_package(&file, "Third", &[PNG, b"longer"].concat());
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok && text.contains("cover.png"), "{text}");
    assert_eq!(title("first").await, "First again");
    assert_eq!(std::fs::read(&stored_image).unwrap(), PNG);

    // An export carries the media to an installation that lacks it.
    let copy = dir.path().join("copy.zip");
    let copy = copy.to_str().unwrap();
    let (ok, text) = package_cli(&app, &store, &["export", "/first", copy]);
    assert!(ok, "{text}");
    let other = setup().await;
    let other_store = dir.path().join("other");
    let (ok, text) = package_cli(&other, &other_store, &["import", copy, "--apply"]);
    assert!(ok, "{text}");
    assert_eq!(find_page(&other, "first").await.title, "First again");
    assert_eq!(
        std::fs::read(other_store.join(IMPORTED_IMAGE)).unwrap(),
        PNG
    );

    // The browser import cannot store media, so it says where to go.
    let body = std::fs::read(copy).unwrap();
    let response = raw_call(&app.app, "POST", "/api/admin/package", &app.cookie, body).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error: Value = read(response).await;
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("baddiecore import")
    );
}

#[tokio::test]
async fn a_failed_file_import_names_every_problem_and_leaves_no_media() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let file = dir.path().join("site.zip");
    let name = file.to_str().unwrap();
    media_package(&file, "First", PNG);
    let package = std::fs::read(&file).unwrap();
    // `package_entries` reads YAML only, so change the pages and add the image again.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        if entry_name.starts_with("pages/") {
            let text = String::from_utf8(bytes).unwrap();
            bytes = text
                .replace("fields:", "fields:\n      typo: x")
                .into_bytes();
        }
        zip.start_file(entry_name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, &bytes).unwrap();
    }
    zip.finish().unwrap();
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok);
    assert!(
        text.contains("page /first: unknown field: typo")
            && text.contains("page /second: unknown field: typo"),
        "{text}"
    );
    assert!(!store.join(IMPORTED_IMAGE).exists());
    assert_eq!(bootstrap(&app).await.pages.len(), 1);

    // A page that is in the way is named too.
    let blocker = create_test_page(&app, "/first").await;
    media_package(&file, "First", PNG);
    let (ok, text) = package_cli(&app, &store, &["import", name, "--apply"]);
    assert!(!ok && text.contains(blocker.id.as_str()), "{text}");
}

/// Copies `tests/sitecore`, the made-up magazine, so that a test can change it.
fn copy_export(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_export(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[tokio::test]
async fn a_sitecore_export_becomes_pages_items_and_media_and_can_come_again() {
    let app = setup().await;
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let run = |args: &[&str]| package_cli(&app, &dir.path().join("store"), args);
    let (export, mapping) = (path("export"), path("mapping.yaml"));
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sitecore");
    copy_export(&sample, export.as_ref());
    let (ok, text) = run(&["sitecore", "map", &export, &mapping, "--language", "da"]);
    assert!(ok, "{text}");

    let first = path("first.zip");
    let (ok, text) = run(&["sitecore", "convert", &export, &mapping, &first]);
    assert!(ok, "{text}");
    assert!(
        text.contains("6 pages, 5 shared items and 2 media files"),
        "{text}"
    );
    // What has no place in the package is named, with where it was.
    let report = std::fs::read_to_string(format!("{first}.report.md")).unwrap();
    for lost in [
        "Brødtekst: https://video.example/42",
        "/sitecore/content/Magasin/Data/Bruges ikke",
        "/nyheder/artikel-2-ny-på-jobbet → /nyheder/artikel-2-ny-paa-jobbet",
        "### page only for visitors who signed in (1)\n\n- /loen-og-karriere/artikel-3-hoejere-loen\n",
    ] {
        assert!(report.contains(lost), "{lost}: {report}");
    }
    assert!(text.contains("WARNING: not every visitor"), "{text}");
    assert!(!run(&["sitecore", "convert", &export, &mapping, &first]).0);

    let (ok, text) = run(&["import", &first, "--apply"]);
    assert!(ok, "{text}");
    let data = bootstrap(&app).await;
    let at = |slug: &str| {
        let found = data.pages.iter().find(|page| page.slug == slug);
        serde_json::to_value(found.unwrap()).unwrap()
    };
    // The start page takes the place of the starter page, which nobody had edited.
    let home = at("/");
    assert_eq!(
        (&home["id"], &home["title"]),
        (&json!("home"), &json!("Magasinet"))
    );
    assert_eq!(home["seo"]["description"], "Nyt om løn & ledelse");
    assert_eq!(at("/loen-og-karriere")["aliases"], json!(["/loen"]));
    // Its rules kept out visitors who had not signed in.
    let kept_out = at("/loen-og-karriere/artikel-3-hoejere-loen");
    assert_eq!(
        (&home["audience"], &kept_out["audience"]),
        (&json!("public"), &json!("members"))
    );
    let article = at("/loen-og-karriere/artikel-1-bedre-ledelse");
    assert_eq!(home["fields"]["tophistorie"], article["id"]);
    assert_eq!(article["title"], "Artikel 1: Højere løn & bedre ledelse");
    let fields = &article["fields"];
    assert_eq!(fields["manchet"], "Først en linje.\nSå en til.");
    assert_eq!(fields["udgivet"], "2026-01-03");
    assert_eq!(
        (&fields["laesetid"], &fields["laast"]),
        (&json!(2), &json!(true))
    );
    let next = at("/nyheder/artikel-2-ny-paa-jobbet");
    assert_eq!(fields["relaterede"], json!([next["id"]]));
    let text = fields["broedtekst"].as_str().unwrap();
    assert!(
        text.contains(r#""href":"/nyheder/artikel-2-ny-paa-jobbet""#),
        "{text}"
    );
    // The link names the page, so it follows when that page moves.
    assert!(
        text.contains(&format!(r#""page":{}"#, next["id"])),
        "{text}"
    );
    let item = |id: &Value| {
        let found = data.items.iter().find(|item| *id == item.id.as_str());
        found.unwrap().name.clone()
    };
    assert_eq!(item(&fields["skribent"]), "Åse Lund");
    assert_eq!(item(&fields["emner"][1]), "Arbejdsmiljø");
    // Both boxes sit in columns, which come from the template's standard values.
    let components = article["components"].as_array().unwrap();
    let shown: Vec<_> = components
        .iter()
        .map(|c| {
            (
                c["type_id"].as_str().unwrap(),
                c["region"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("faktaboks", "venstre"),
            ("citat", "hoejre"),
            ("kolonner", "main")
        ]
    );
    assert_eq!(components[0]["parent"], components[2]["id"]);
    assert_eq!(
        components[0]["fields"]["laes_mere"],
        "https://statistik.example/tal?aar=2026"
    );
    assert_eq!(components[1]["fields"]["farve"], "blå");
    assert_eq!(data.media.len(), 2);

    // Later, Sitecore has a new title for one article and an editor here has another.
    let mut edited = find_page(&app, next["id"].as_str().unwrap()).await;
    edited.title = "Rettet her".into();
    let uri = format!("/api/admin/pages/{}", edited.id);
    admin_call(&app, "PUT", &uri, Some(json!(edited))).await;
    let file = dir
        .path()
        .join("export/content/Magasin/Forside/Løn og karriere/Artikel 1 Bedre ledelse.yml");
    let old = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, old.replace("Højere løn & bedre", "Endnu bedre")).unwrap();
    let second = path("second.zip");
    assert!(run(&["sitecore", "convert", &export, &mapping, &second]).0);
    let (ok, text) = run(&["import", &second, "--apply"]);
    assert!(ok, "{text}");
    assert!(text.contains("0 added, 1 modified"), "{text}");
    assert!(text.contains("1 kept"), "{text}");
    let title = async |page: &Value| find_page(&app, page["id"].as_str().unwrap()).await.title;
    assert_eq!(title(&article).await, "Artikel 1: Endnu bedre ledelse");
    assert_eq!(title(&next).await, "Rettet her");
}
