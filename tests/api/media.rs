//! Uploads: images, PDFs, their copies, and which files are still used.
use super::*;

#[tokio::test]
async fn an_upload_that_mysql_kept_keeps_its_file_when_the_answer_is_lost() {
    use std::sync::atomic::Ordering::SeqCst;
    let app = setup().await;
    let mysql = LossyMySql::new(&app.db);
    let cms = router(
        AppState::open(&mysql.url, None, false, app.media.clone()).unwrap(),
        app._dir.path(),
    );
    mysql.lose_commits.store(true, SeqCst);
    let response = upload(&cms, &app.cookie, "kept.png", PNG.to_vec()).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    mysql.lose_commits.store(false, SeqCst);
    // The library lists the file, so its bytes must still be there.
    let media = bootstrap(&app).await.media;
    assert_eq!(media.len(), 1);
    let uri = format!("/media/{}", media[0].media.id.as_str());
    let served = call(&cms, "GET", &uri, None, None::<&Value>).await;
    assert_eq!(served.status(), StatusCode::OK);
}

/// The bucket accepts connections and never answers. Paused time skips the waits.
#[tokio::test]
async fn a_silent_bucket_fails_uploads_and_downloads_within_a_minute() {
    let app = setup().await;
    // `open_store` does this for a real bucket.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bucket = object_store::aws::AmazonS3Builder::new()
        .with_bucket_name("media")
        .with_region("x")
        .with_access_key_id("x")
        .with_secret_access_key("x")
        .with_endpoint(format!("http://{}", silent.local_addr().unwrap()))
        .with_allow_http(true);
    let cms = router(
        AppState::open(
            &app.db.url,
            None,
            false,
            std::sync::Arc::new(bucket.build().unwrap()),
        )
        .unwrap(),
        app._dir.path(),
    );
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let uploaded = upload(&cms, &app.cookie, "logo.png", PNG.to_vec()).await;
    assert_eq!(uploaded.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(started.elapsed().as_secs() <= 61, "{:?}", started.elapsed());
    let started = tokio::time::Instant::now();
    let uri = format!("/media/{}", uuid::Uuid::new_v4());
    let served = call(&cms, "GET", &uri, None, None::<&Value>).await;
    assert_eq!(served.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(started.elapsed().as_secs() <= 61, "{:?}", started.elapsed());
    assert!(bootstrap(&app).await.media.is_empty());
}

/// Downloads stream from the store in chunks; the whole file must still arrive intact.
#[tokio::test]
async fn media_downloads_stream_every_byte_from_a_folder_store() {
    let db = TestDatabase::new();
    let folder = tempfile::tempdir().unwrap();
    let store = baddiecore::media::open_store(Some(&format!("file://{}", folder.path().display())))
        .unwrap();
    let app = router(
        AppState::open(&db.url, Some(PASSWORD.into()), false, store).unwrap(),
        folder.path(),
    );
    let cookie = login(&app, "admin", PASSWORD).await.unwrap();
    // Varied bytes, so a dropped, repeated or reordered chunk changes the result.
    let mut image = b"GIF89a".to_vec();
    image.extend((0..3 * 1024 * 1024 + 7).map(|i: u32| (i % 251) as u8));
    let response = upload(&app, &cookie, "big.gif", image.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let media: baddiecore::media::Media = read(response).await;
    let uri = format!("/media/{}", media.id.as_str());
    let response = call(&app, "GET", &uri, None, None::<&Value>).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        image.len().to_string()
    );
    assert!(body_bytes(response).await == image);
}

#[tokio::test]
async fn media_uploads_are_sniffed_bounded_and_served_immutably() {
    let app = setup().await;
    let response = upload(&app.app, &app.cookie, "logo.png", PNG.to_vec()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let media: baddiecore::media::Media = read(response).await;
    assert_eq!(
        (
            media.filename.as_str(),
            media.content_type.as_str(),
            media.size,
            media.uploaded_by.as_str()
        ),
        ("logo.png", "image/png", PNG.len() as i64, "admin")
    );
    let uri = format!("/media/{}", media.id.as_str());
    for method in ["GET", "HEAD"] {
        let response = call(&app.app, method, &uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let expected: &[u8] = if method == "GET" { PNG } else { b"" };
        assert_eq!(body_bytes(response).await, expected);
    }
    assert_eq!(
        call(
            &app.app,
            "GET",
            "/media/00000000-0000-4000-8000-000000000000",
            None,
            None::<&Value>
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );

    // The file's bytes decide its type, not its name or the request's Content-Type.
    let response = upload(
        &app.app,
        &app.cookie,
        "x.png",
        b"<html><script>alert(1)</script>".to_vec(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        upload(&app.app, &app.cookie, "%20", PNG.to_vec())
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Uploads escape the global 1 MiB request limit but stop at 10 MiB.
    let mut large = b"GIF89a".to_vec();
    large.resize(2 * 1024 * 1024, 0);
    let response = upload(&app.app, &app.cookie, "large.gif", large).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let large: baddiecore::media::Media = read(response).await;
    assert_eq!(large.size, 2 * 1024 * 1024);
    let response = call(
        &app.app,
        "GET",
        &format!("/media/{}", large.id.as_str()),
        None,
        None::<&Value>,
    )
    .await;
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "2097152");
    let served = body_bytes(response).await;
    assert_eq!(
        (served.len(), &served[..6]),
        (2 * 1024 * 1024, &b"GIF89a"[..])
    );
    let mut huge = PNG.to_vec();
    huge.resize(10 * 1024 * 1024 + 1, 0);
    assert_eq!(
        upload(&app.app, &app.cookie, "huge.png", huge)
            .await
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let listed = bootstrap(&app).await.media;
    assert_eq!(listed.len(), 2);
    assert!(
        listed.iter().any(|m| m.media.id == large.id)
            && listed.iter().any(|m| m.media.id == media.id)
    );

    let page = json!({"title":"Media","slug":"/media","template_id":"homepage"});
    assert_eq!(
        send(&app, "POST", "/api/admin/pages", Some(&page)).await,
        StatusCode::BAD_REQUEST
    );
}

/// 1000 by 500 as shown: red on the left, blue on the right, green in the bottom right corner.
/// The camera held it turned, and its colors are in Display P3.
const TURNED_PHOTO: &[u8] = include_bytes!("../images/turned.jpg");

fn contains(file: &[u8], text: &[u8]) -> bool {
    file.windows(text.len()).any(|part| part == text)
}

/// The width, height and RGBA pixels of a WebP file.
fn webp_pixels(file: &[u8]) -> (usize, usize, Vec<u8>) {
    let (mut width, mut height) = (0, 0);
    // SAFETY: libwebp reads `file.len()` bytes and gives width * height * 4 bytes, or null.
    unsafe {
        let pixels =
            libwebp_sys::WebPDecodeRGBA(file.as_ptr(), file.len(), &mut width, &mut height);
        assert!(!pixels.is_null());
        let (width, height) = (width as usize, height as usize);
        let copy = std::slice::from_raw_parts(pixels, width * height * 4).to_vec();
        libwebp_sys::WebPFree(pixels.cast());
        (width, height, copy)
    }
}

#[tokio::test]
async fn an_image_has_smaller_webp_copies_until_it_is_deleted() {
    let app = setup().await;
    let photo = upload(&app.app, &app.cookie, "photo.jpg", TURNED_PHOTO.to_vec()).await;
    let photo: baddiecore::media::Media = read(photo).await;
    assert_eq!((photo.width, photo.height), (Some(1000), Some(500)));
    assert_eq!(
        (photo.filename.as_str(), photo.content_type.as_str()),
        ("photo.webp", "image/webp")
    );
    let uri = format!("/media/{}", photo.id.as_str());
    let get = |uri: String| {
        let app = app.app.clone();
        async move { call(&app, "GET", &uri, None, None::<&Value>).await }
    };

    // Two visitors at once, and one who gets what was stored for them.
    let (first, second) = tokio::join!(get(format!("{uri}?w=640")), get(format!("{uri}?w=640")));
    let mut copies = Vec::new();
    for response in [first, second, get(format!("{uri}?w=640")).await] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/webp");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        copies.push(body_bytes(response).await);
    }
    assert!(copies[0] == copies[1] && copies[0] == copies[2]);
    assert!(contains(&copies[0], b"ICCP"));
    let (width, height, pixels) = webp_pixels(&copies[0]);
    assert_eq!((width, height), (640, 320));
    let strongest = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        (0..3).max_by_key(|color| pixels[at + color]).unwrap()
    };
    assert_eq!([strongest(20, 20), strongest(20, 300)], [0, 0]);
    assert_eq!([strongest(620, 20), strongest(620, 300)], [2, 1]);

    // A copy is never larger than its image.
    let (width, height, _) = webp_pixels(&body_bytes(get(format!("{uri}?w=2400")).await).await);
    assert_eq!((width, height), (1000, 500));
    // The library keeps the photo as WebP too, with its colors and without what the camera wrote.
    let kept = body_bytes(get(uri.clone()).await).await;
    let (width, height, _) = webp_pixels(&kept);
    assert_eq!(
        (width, height, kept.len()),
        (1000, 500, photo.size as usize)
    );
    assert!(contains(&kept, b"ICCP") && !contains(&kept, b"EXIF"));
    let other = get(format!("{uri}?w=641")).await;
    assert_eq!(other.status(), StatusCode::BAD_REQUEST);

    let gone = format!("/api/admin{uri}");
    assert_eq!(
        send(&app, "DELETE", &gone, None).await,
        StatusCode::NO_CONTENT
    );
    for uri in [uri.clone(), format!("{uri}?w=640"), format!("{uri}?w=1600")] {
        assert_eq!(get(uri).await.status(), StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn an_image_that_cannot_be_converted_is_kept_without_metadata() {
    let app = setup().await;
    let serve = |name: &'static str, bytes: Vec<u8>| {
        let (app, cookie) = (app.app.clone(), app.cookie.clone());
        async move {
            let image: baddiecore::media::Media =
                read(upload(&app, &cookie, name, bytes).await).await;
            let uri = format!("/media/{}", image.id.as_str());
            let kept = body_bytes(call(&app, "GET", &uri, None, None::<&Value>).await).await;
            assert_eq!(kept.len(), image.size as usize, "{name}");
            // Asked twice, because the first answer is remembered.
            for _ in 0..2 {
                let uri = format!("{uri}?w=640");
                let copy = call(&app, "GET", &uri, None, None::<&Value>).await;
                assert_eq!(copy.status(), StatusCode::OK, "{name}");
                assert!(body_bytes(copy).await == kept, "{name}");
            }
            (image, kept)
        }
    };
    for (name, bytes) in [("broken.png", PNG), ("moving.gif", b"GIF89a\x02\0\x02\0")] {
        assert!(serve(name, bytes.to_vec()).await.1 == bytes, "{name}");
    }

    // Browsers show a photo with a stray byte between its parts, or with a part whose length is
    // too small. What comes after the damage must go too, and the photo must still show turned.
    for (name, damage) in [
        ("stray.jpg", &b"\xff\xfe\0\x02\0"[..]),
        ("length.jpg", b"\xff\xe2\0\0"),
    ] {
        let mut photo = [b"\xff\xd8", damage, b"\xff\xe1\0\x08secret"].concat();
        photo.extend(&TURNED_PHOTO[2..]);
        let image: baddiecore::media::Media =
            read(upload(&app.app, &app.cookie, name, photo).await).await;
        let uri = format!("/media/{}", image.id.as_str());
        let kept = body_bytes(call(&app.app, "GET", &uri, None, None::<&Value>).await).await;
        assert_eq!(
            (image.width, image.height),
            (Some(1000), Some(500)),
            "{name}"
        );
        assert!(!contains(&kept, b"secret"), "{name}");
        // It is WebP when the damage does not keep it from being read.
        let end = &TURNED_PHOTO[TURNED_PHOTO.len() - 3000..];
        assert!(kept.starts_with(b"RIFF") || contains(&kept, end), "{name}");
    }
    // Nothing but damage. It must still be served, because the library lists it.
    serve("nothing.jpg", b"\xff\xd8\xff\xe1\0\x01rest".to_vec()).await;

    // Parts that claim to be longer than the file, or are cut off, with metadata in or after them.
    let mut png = PNG.to_vec();
    png.extend(
        b"\0\0\0\x01\0\0\0\x01\x08\0\0\0\0\0\0\0\0\0\xff\0\0IDATpicture\0\0\0\x06eXIfsecret",
    );
    let webp = b"RIFF\x2c\0\0\0WEBPVP8 \x07\0\0\0picture\0EXIF\x07\0\0\0secret!";
    // Parts of a picture with a length that takes in the metadata after them.
    let xmp = b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>secret";
    let mut jpeg = b"\xff\xd8\xff\xee\0\x09picture\xff\xdb\0\x35\0\xff\xe1\0\0".to_vec();
    jpeg.extend(xmp);
    // Metadata after the picture, with a marker that is damaged.
    let mut scan = b"\xff\xd8\xff\xda\0\x08\x01\x01\0\0\x3f\0picture\xff\x05\0\x31".to_vec();
    scan.extend(xmp);
    scan.extend(b"\xff\xd9");
    let mut long_png = PNG.to_vec();
    long_png.extend(b"\0\0\0\x01\0\0\0\x01\x08\0\0\0\0\0\0\0\0\0\0\0\x38IDATpicture");
    long_png.extend(
        b"\0\0\0\0iTXtXML:com.adobe.xmp\0\0\0\0\0secret\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
    );
    let long_webp = b"RIFF\x30\0\0\0WEBPVP8 \x24\0\0\0picture\0XMP \x14\0\0\0<x:xmpmeta>secret!!!";
    for (name, bytes) in [
        ("cut.png", png),
        ("cut.webp", webp.to_vec()),
        ("long.jpg", jpeg),
        ("scan.jpg", scan),
        ("long.png", long_png),
        ("long.webp", long_webp.to_vec()),
    ] {
        let (_, kept) = serve(name, bytes).await;
        assert!(
            contains(&kept, b"picture") && !contains(&kept, b"secret"),
            "{name}"
        );
    }

    // Cut off after its size, so it can be measured but not read. It must still be shown turned.
    let mut cut = b"\xff\xd8\xff\xe1\0\x08secret\xff\xfe\0\x08secret".to_vec();
    cut.extend(&TURNED_PHOTO[2..TURNED_PHOTO.len() - 2000]);
    let (image, kept) = serve("cut.jpg", cut).await;
    assert_eq!(
        (image.filename.as_str(), image.width, image.height),
        ("cut.jpg", Some(1000), Some(500))
    );
    assert!(contains(&kept, b"ICC_PROFILE") && !contains(&kept, b"secret"));
    let end = &TURNED_PHOTO[TURNED_PHOTO.len() - 3000..TURNED_PHOTO.len() - 2000];
    assert!(contains(&kept, end));

    // The animation chunk makes it one that is not converted.
    let mut moving = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [
        (b"IHDR", &b"\0\0\0\x01\0\0\0\x01\x08\0\0\0\0"[..]),
        (b"acTL", b"\0\0\0\x01\0\0\0\0"),
        (b"tEXt", b"secret"),
        (b"IEND", b""),
    ] {
        moving.extend((data.len() as u32).to_be_bytes());
        moving.extend(name);
        moving.extend(data);
        moving.extend([0; 4]);
    }
    moving.extend(b"secret after the end");
    let (_, kept) = serve("moving.png", moving).await;
    assert!(contains(&kept, b"acTL") && kept.ends_with(b"IEND\0\0\0\0"));
    assert!(!contains(&kept, b"secret"));
}

#[tokio::test]
async fn an_uploaded_webp_keeps_its_picture_and_loses_its_metadata() {
    let app = setup().await;
    let first: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "a.jpg", TURNED_PHOTO.to_vec()).await).await;
    let uri = |id: &str| format!("/media/{id}");
    let response = call(
        &app.app,
        "GET",
        &uri(first.id.as_str()),
        None,
        None::<&Value>,
    )
    .await;
    let plain = body_bytes(response).await;
    let mut described = plain.clone();
    // VP8X says that there is EXIF, and the chunk has an odd length and so a byte of padding.
    described[20] |= 0x08;
    described.extend(b"EXIF\x07\0\0\0secret!\0");
    let length = described.len() as u32 - 8;
    described[4..8].copy_from_slice(&length.to_le_bytes());
    let second: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "b.webp", described).await).await;
    let response = call(
        &app.app,
        "GET",
        &uri(second.id.as_str()),
        None,
        None::<&Value>,
    )
    .await;
    assert!(body_bytes(response).await == plain);
}

#[tokio::test]
async fn images_from_before_the_cms_measured_them_get_their_size() {
    let app = setup().await;
    upload(&app.app, &app.cookie, "photo.jpg", TURNED_PHOTO.to_vec()).await;
    upload(&app.app, &app.cookie, "broken.png", PNG.to_vec()).await;
    upload(&app.app, &app.cookie, "a.pdf", PDF.to_vec()).await;
    // The CMS did not convert uploads then either.
    let photo = bootstrap(&app).await.media;
    let photo = photo
        .iter()
        .find(|item| item.media.width.is_some())
        .unwrap();
    let photo = photo.media.id.as_str().to_owned();
    app.media
        .put(&photo.as_str().into(), TURNED_PHOTO.to_vec().into())
        .await
        .unwrap();
    let size = "UPDATE media SET data=JSON_REMOVE(data,'$.width','$.height')";
    let mut db = Pool::new(app.db.url.as_str()).unwrap().get_conn().unwrap();
    db.query_drop(size).unwrap();
    let state = AppState::open(&app.db.url, None, false, app.media.clone()).unwrap();
    state.measure_images().await;
    let library = bootstrap(&app).await.media;
    let mut sizes: Vec<_> = library
        .iter()
        .map(|item| {
            (
                item.media.filename.as_str(),
                item.media.width,
                item.media.height,
            )
        })
        .collect();
    sizes.sort_unstable();
    assert_eq!(
        sizes,
        [
            ("a.pdf", None, None),
            ("broken.png", None, None),
            ("photo.webp", Some(1000), Some(500))
        ]
    );
    let uri = format!("/media/{photo}?w=640");
    let copy = call(&app.app, "GET", &uri, None, None::<&Value>).await;
    let (width, height, _) = webp_pixels(&body_bytes(copy).await);
    assert_eq!((width, height), (640, 320));
}

#[tokio::test]
async fn pdfs_download_under_their_filename_and_never_open_on_the_cms_origin() {
    let app = setup().await;
    // The bytes make it a PDF, and its name follows, so visitors save a file that opens.
    let response = upload(&app.app, &app.cookie, "Pris%20liste", PDF.to_vec()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let pdf: baddiecore::media::Media = read(response).await;
    assert_eq!(
        (pdf.filename.as_str(), pdf.content_type.as_str()),
        ("Pris liste.pdf", "application/pdf")
    );
    let bare = format!("/media/{}", pdf.id.as_str());
    assert_eq!(pdf.path(), format!("{bare}/Pris%20liste.pdf"));
    for uri in [&bare, &pdf.path()] {
        let response = call(&app.app, "GET", uri, None, None::<&Value>).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
        assert_eq!(headers[header::CONTENT_DISPOSITION], "attachment");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(body_bytes(response).await, PDF);
    }
    let image: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
    let image_uri = format!("/media/{}", image.id.as_str());
    assert_eq!(image.path(), image_uri);
    let response = call(&app.app, "GET", &image_uri, None, None::<&Value>).await;
    assert!(!response.headers().contains_key(header::CONTENT_DISPOSITION));
    // A link cannot make a PDF save as another type, nor give an image a PDF's name.
    for uri in [format!("{bare}/setup.exe"), format!("{image_uri}/a.pdf")] {
        assert_eq!(
            call(&app.app, "GET", &uri, None, None::<&Value>)
                .await
                .status(),
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn pdfs_fit_file_fields_and_links_and_stay_while_anything_points_to_them() {
    let app = setup().await;
    let pdf: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "report.pdf", PDF.to_vec()).await).await;
    let image: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
    let data = bootstrap(&app).await;
    let mut template = serde_json::to_value(&data.templates[0]).unwrap();
    template["fields"] =
        json!([{"name":"report", "label":"Report", "kind":"file", "required":false}]);
    let uri = format!("/api/admin/templates/{}", data.templates[0].id);
    assert_eq!(
        send(&app, "PUT", &uri, Some(&template)).await,
        StatusCode::OK
    );
    let home = data.pages.into_iter().find(|p| p.id == "home").unwrap();
    let mut home = serde_json::to_value(home).unwrap();
    let link = |href: &str| {
        json!({"type":"doc","content":[{"type":"paragraph","content":[
            {"type":"text","text":"Read it","marks":[{"type":"link","attrs":{"href":href}}]}]}]})
        .to_string()
    };
    let save = async |page: &Value| {
        call(
            &app.app,
            "PUT",
            "/api/admin/pages/home",
            Some(&app.cookie),
            Some(page),
        )
        .await
    };

    // Each place takes only its own kind of file, and links only what exists.
    let gone = "/media/00000000-0000-4000-8000-000000000000/gone.pdf";
    for (at, value, error) in [
        (
            "/fields/report",
            image.id.as_str().to_owned(),
            "field report must reference an uploaded PDF",
        ),
        (
            "/components/0/fields/image",
            pdf.id.as_str().to_owned(),
            "field image must reference an uploaded image",
        ),
        (
            "/seo/image",
            pdf.id.as_str().to_owned(),
            "social image must reference an uploaded image",
        ),
        (
            "/components/0/fields/body",
            link(gone),
            "field body links to a file that is not in the media library",
        ),
        (
            "/components/0/fields/button_url",
            gone.to_owned(),
            "field button_url links to a file that is not in the media library",
        ),
    ] {
        let mut bad = home.clone();
        let (parent, key) = at.rsplit_once('/').unwrap();
        bad.pointer_mut(parent).unwrap()[key] = value.into();
        let response = save(&bad).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{at}");
        assert_eq!(read::<Value>(response).await["error"], error);
    }

    // Any one of them keeps the PDF and lists it with the page.
    let uri = format!("/api/admin/media/{}", pdf.id.as_str());
    for (at, value) in [
        ("/fields/report", pdf.id.as_str().to_owned()),
        (
            "/components/0/fields/body",
            link(&format!("{}#page=2", pdf.path())),
        ),
        (
            "/components/0/fields/button_url",
            format!("/media/{}", pdf.id.as_str()),
        ),
    ] {
        let (parent, key) = at.rsplit_once('/').unwrap();
        let before = home.pointer(at).cloned().unwrap_or_else(|| "".into());
        home.pointer_mut(parent).unwrap()[key] = value.into();
        home = read(save(&home).await).await;
        let publish = json!({"revision": home["revision"]});
        assert_eq!(
            send(
                &app,
                "POST",
                "/api/admin/pages/home/publish",
                Some(&publish)
            )
            .await,
            StatusCode::OK,
            "{at}"
        );
        let content: Content =
            read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
        assert_eq!(content.media, vec![pdf.clone()], "{at}");
        // The live page still links to it after the draft stops.
        home.pointer_mut(parent).unwrap()[key] = before;
        home = read(save(&home).await).await;
        assert_eq!(
            send(&app, "DELETE", &uri, None).await,
            StatusCode::CONFLICT,
            "{at}"
        );
    }
    let publish = json!({"revision": home["revision"]});
    send(
        &app,
        "POST",
        "/api/admin/pages/home/publish",
        Some(&publish),
    )
    .await;

    // A link in a draft counts however its JSON spells the address.
    let (first, rest) = pdf.id.as_str().split_at(1);
    let escaped = format!("\\u{:04x}{rest}", first.as_bytes()[0]);
    let before = home["components"][0]["fields"]["body"].clone();
    home["components"][0]["fields"]["body"] =
        link(&pdf.path()).replace(pdf.id.as_str(), &escaped).into();
    home = read(save(&home).await).await;
    assert_eq!(send(&app, "DELETE", &uri, None).await, StatusCode::CONFLICT);
    home["components"][0]["fields"]["body"] = before;
    save(&home).await;
    assert_eq!(
        send(&app, "DELETE", &uri, None).await,
        StatusCode::NO_CONTENT
    );
}

/// Every version of a page or item keeps its files, each under the path or name it had. Text
/// that MySQL holds decides, whichever server wrote it.
#[tokio::test]
async fn a_file_stays_while_any_version_of_a_page_or_item_uses_it() {
    let app = setup().await;
    let image = async || -> String {
        let media: Value = read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
        media["id"].as_str().unwrap().into()
    };
    let used_by = async |id: &str| -> String {
        let uri = format!("/api/admin/media/{id}");
        let (status, error) = ask(&app, "DELETE", &uri, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT, "{error}");
        let error = error["error"].as_str().unwrap();
        error
            .strip_prefix("media is still used by ")
            .unwrap()
            .into()
    };
    let save = async |url: &str, change: &dyn Fn(&mut Value)| -> Value {
        let mut draft = admin_call(&app, "GET", url, None).await;
        change(&mut draft);
        admin_call(&app, "PUT", url, Some(draft)).await
    };
    let at = |saved: &Value| json!({"revision": saved["revision"]});
    let rejected = |review: &Value, content: &str| {
        json!({"revision": review["content"][content]["revision"], "approve": false,
            "submission_id": review["submission_id"], "feedback": "No"})
    };
    let page = |id: &baddiecore::PageId| format!("/api/admin/pages/{id}");

    let url = page(&create_test_page(&app, "/new").await.id);
    let [live, reviewed, scheduled, draft] =
        [image().await, image().await, image().await, image().await];
    let version = async |path: &str, image: &str| {
        save(&url, &|page| {
            page["slug"] = json!(path);
            page["seo"]["image"] = json!(image);
        })
        .await
    };
    let saved = version("/live", &live).await;
    admin_call(&app, "POST", &format!("{url}/publish"), Some(at(&saved))).await;
    let saved = version("/reviewed", &reviewed).await;
    let review = admin_call(&app, "POST", &format!("{url}/submit"), Some(at(&saved))).await;
    let decision = format!("/api/admin/reviews/{}", review["id"].as_str().unwrap());
    admin_call(&app, "POST", &decision, Some(rejected(&review, "page"))).await;
    let saved = version("/scheduled", &scheduled).await;
    let schedule = json!({"revision": saved["revision"], "publish_at": unix_now() + 3600});
    admin_call(&app, "PUT", &format!("{url}/schedule"), Some(schedule)).await;
    version("/draft", &draft).await;
    for (image, path) in [
        (&live, "/live"),
        (&reviewed, "/reviewed"),
        (&scheduled, "/scheduled"),
        (&draft, "/draft"),
    ] {
        assert_eq!(used_by(image).await, path);
    }

    let photo = json!({"name":"photo", "label":"Photo", "kind":"media", "required":false});
    let kind = json!({"name":"Teacher", "description":"", "fields":[photo]});
    admin_call(&app, "POST", "/api/admin/item-types", Some(kind)).await;
    let [live, reviewed, draft] = [image().await, image().await, image().await];
    let new = json!({"type_id":"teacher", "name":"Live", "fields":{"photo":live}});
    let mut item = admin_call(&app, "POST", "/api/admin/items", Some(new)).await;
    let url = format!("/api/admin/items/{}", item["id"].as_str().unwrap());
    admin_call(&app, "POST", &format!("{url}/publish"), Some(at(&item))).await;
    item["name"] = json!("Reviewed");
    item["fields"]["photo"] = json!(reviewed);
    let mut item = admin_call(&app, "PUT", &url, Some(item)).await;
    let review = admin_call(&app, "POST", &format!("{url}/submit"), Some(at(&item))).await;
    let decision = rejected(&review, "item");
    admin_call(&app, "POST", &format!("{url}/review"), Some(decision)).await;
    item["name"] = json!("Draft");
    item["fields"]["photo"] = json!(draft);
    admin_call(&app, "PUT", &url, Some(item)).await;
    for (image, name) in [(live, "Live"), (reviewed, "Reviewed"), (draft, "Draft")] {
        assert_eq!(used_by(&image).await, format!("item {name}"));
    }

    // Only members see the first page, and only they see the second page's component.
    let link = |ids: &[String]| {
        let links = ids.iter().map(|id| {
            json!({"type":"paragraph", "content":[{"type":"text", "text":"a", "marks":[
                {"type":"link", "attrs":{"href":format!("/media/{id}")}}]}]})
        });
        json!({"type":"doc", "content":links.collect::<Vec<_>>()}).to_string()
    };
    let text = |ids: &[String]| {
        json!([{"id":"a", "type_id":"text", "region":"main",
            "fields":{"title":"Files", "body":link(ids)}}])
    };
    // MySQL cannot index this many files of one page.
    let mut many = Vec::new();
    for _ in 0..150 {
        many.push(image().await);
    }
    for (path, ids, change) in [
        ("/members", &many[..1], json!({"audience":"members"})),
        ("/parts", &many[1..2], json!({"shown_to":"members"})),
        ("/many", &many[2..], json!({})),
    ] {
        let url = page(&create_test_page(&app, path).await.id);
        let saved = save(&url, &|page| {
            page["components"] = text(ids);
            if let Some(audience) = change.get("audience") {
                page["audience"] = audience.clone();
            }
            if let Some(shown_to) = change.get("shown_to") {
                page["components"][0]["shown_to"] = shown_to.clone();
            }
        })
        .await;
        assert_eq!(used_by(ids.last().unwrap()).await, path);
        admin_call(&app, "POST", &format!("{url}/publish"), Some(at(&saved))).await;
        save(&url, &|page| page["components"] = json!([])).await;
        assert_eq!(used_by(ids.last().unwrap()).await, path);
    }

    // A server from before the index saves a draft without telling it.
    let mut sql = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let id = create_test_page(&app, "/older").await.id;
    let older = image().await;
    sql.exec_drop(
        "UPDATE pages SET data=JSON_SET(data,'$.seo.image',?,'$.revision',2) WHERE id=?",
        (&older, &id),
    )
    .unwrap();
    assert_eq!(used_by(&older).await, "/older");

    // A stored text becomes a link when its field does.
    let notes = json!({"name":"Note", "description":"", "renderer":"text",
        "fields":[{"name":"link", "label":"Link", "kind":"text", "required":false}]});
    let mut notes = admin_call(&app, "POST", "/api/admin/component-types", Some(notes)).await;
    let mut template =
        admin_call(&app, "GET", "/api/admin/bootstrap", None).await["templates"][0].take();
    template["regions"][0]["allowed_component_types"]
        .as_array_mut()
        .unwrap()
        .push(notes["id"].clone());
    let uri = format!("/api/admin/templates/{}", template["id"].as_str().unwrap());
    admin_call(&app, "PUT", &uri, Some(template)).await;
    let linked = image().await;
    let url = page(&create_test_page(&app, "/note").await.id);
    save(&url, &|page| {
        page["components"] = json!([{"id":"a", "type_id":notes["id"], "region":"main",
            "fields":{"link":format!("/media/{linked}")}}]);
    })
    .await;
    notes["fields"][0]["kind"] = json!("url");
    let uri = format!(
        "/api/admin/component-types/{}",
        notes["id"].as_str().unwrap()
    );
    admin_call(&app, "PUT", &uri, Some(notes)).await;
    assert_eq!(used_by(&linked).await, "/note");

    let unused = format!("/api/admin/media/{}", image().await);
    let (status, _) = ask(&app, "DELETE", &unused, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// A server from before the index changes a field's type during an upgrade or after a rollback.
/// Its drafts keep their text and revision, but what they use differs.
#[tokio::test]
async fn a_file_stays_after_an_older_server_turns_the_text_that_names_it_into_a_link() {
    let app = setup().await;
    let mut sql = Pool::new(Opts::from_url(&app.db.url).unwrap())
        .unwrap()
        .get_conn()
        .unwrap();
    let mut older_server_makes_it = |table: &str, id: &str, kind: &str| {
        sql.exec_drop(
            format!("UPDATE {table} SET data=JSON_SET(data,'$.fields[0].kind',?) WHERE id=?"),
            (kind, id),
        )
        .unwrap();
        assert_eq!(sql.affected_rows(), 1);
    };
    let field = json!([{"name":"link", "label":"Link", "kind":"text", "required":false}]);
    let regions = json!([{"name":"main", "allowed_component_types":["text"], "max_components":3}]);
    let upgrade = async || drop(AppState::open(&app.db.url, None, false, memory()).unwrap());

    for (case, table) in [
        ("overlap", "templates"),
        ("overlap", "item_types"),
        ("rollback", "templates"),
        ("rollback", "item_types"),
        ("and back", "templates"),
        ("and back", "item_types"),
    ] {
        let media: Value = read(upload(&app.app, &app.cookie, "a.png", PNG.to_vec()).await).await;
        let media = format!("/api/admin/media/{}", media["id"].as_str().unwrap());
        let fields = json!({"link": media.replace("/api/admin", "")});
        let is_page = table == "templates";
        let (types, drafts, type_key) = if is_page {
            ("templates", "pages", "template_id")
        } else {
            ("item-types", "items", "type_id")
        };
        let kind = json!({"name":case, "description":"", "fields":field, "regions":regions});
        let kind = create_id(&app, &format!("/api/admin/{types}"), kind).await;
        let mut draft = json!({"title":case, "name":case, "slug":format!("/{}", kind)});
        draft[type_key] = json!(kind);
        let mut draft =
            admin_call(&app, "POST", &format!("/api/admin/{drafts}"), Some(draft)).await;
        let url = format!("/api/admin/{drafts}/{}", draft["id"].as_str().unwrap());
        draft["fields"] = fields;
        let save = || admin_call(&app, "PUT", &url, Some(draft.clone()));
        if case == "and back" {
            // This server saves the draft while the text is no link, and nobody asks meanwhile.
            older_server_makes_it(table, &kind, "url");
            upgrade().await;
            older_server_makes_it(table, &kind, "text");
            save().await;
        } else {
            save().await;
        }
        older_server_makes_it(table, &kind, "url");
        if case == "rollback" {
            upgrade().await;
        }
        let (status, error) = ask(&app, "DELETE", &media, Value::Null).await;
        assert_eq!(status, StatusCode::CONFLICT, "{case} {table}");
        let user = if is_page {
            format!("/{kind}")
        } else {
            format!("item {case}")
        };
        assert_eq!(error["error"], format!("media is still used by {user}"));

        // Nothing uses the file once the field is text again.
        older_server_makes_it(table, &kind, "text");
        let (status, error) = ask(&app, "DELETE", &media, Value::Null).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{case} {table}: {error}");
    }
}

#[tokio::test]
async fn media_fields_reference_uploads_and_block_deleting_used_media() {
    let app = setup().await;
    members(&app).await;
    let media: baddiecore::media::Media =
        read(upload(&app.app, &app.cookie, "hero.png", PNG.to_vec()).await).await;
    let mut page = bootstrap(&app)
        .await
        .pages
        .into_iter()
        .find(|p| p.id == "home")
        .unwrap();
    for unknown in ["00000000-0000-4000-8000-000000000000", "hero.png"] {
        page.components[0]
            .fields
            .insert("image".into(), unknown.into());
        let (status, error) = ask(&app, "PUT", "/api/admin/pages/home", json!(page)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            error["error"].as_str().unwrap().contains("image"),
            "{error}"
        );
    }
    page.components[0]
        .fields
        .insert("image".into(), media.id.as_str().into());
    page = save(&app, json!(page)).await;

    // A package that references media the target installation lacks is refused.
    let package = export_package(&app, "/").await;
    let other = setup().await;
    let response = raw_call(
        &other.app,
        "POST",
        "/api/admin/package",
        &other.cookie,
        package,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error: Value = read(response).await;
    assert!(
        error["error"].as_str().unwrap().contains("image"),
        "{error}"
    );

    let publish = json!({"revision": page.revision});
    assert_eq!(
        send(
            &app,
            "POST",
            "/api/admin/pages/home/publish",
            Some(&publish)
        )
        .await,
        StatusCode::OK
    );
    let content: Content =
        read(call(&app.app, "GET", "/api/content?slug=/", None, None::<&Value>).await).await;
    assert_eq!(content.media, vec![media.clone()]);

    let uri = format!("/api/admin/media/{}", media.id.as_str());
    let (status, error) = ask(&app, "DELETE", &uri, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"], "media is still used by /");
    // The live snapshot still shows the image after the draft drops it.
    page.components[0].fields.remove("image");
    save(&app, json!(page)).await;
    assert_eq!(send(&app, "DELETE", &uri, None).await, StatusCode::CONFLICT);

    // Editors may upload and describe media, but only administrators delete it.
    let members = member_app(&app);
    let response = upload(
        &members,
        "editor",
        "editor.png&folder=%20Logos%2FOld%20",
        PNG.to_vec(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let uploaded: baddiecore::media::LibraryItem = read(response).await;
    assert_eq!(uploaded.folder, "Logos/Old");
    let uploaded = uploaded.media;
    assert_eq!(uploaded.uploaded_by, "editor");
    let stored = object_store::path::Path::from(uploaded.id.as_str());
    assert!(app.media.head(&stored).await.is_ok());
    let uri = format!("/api/admin/media/{}", uploaded.id.as_str());
    let moved = call(
        &members,
        "PUT",
        &uri,
        Some("editor"),
        Some(&json!({"folder":" Brand "})),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    let response = call(
        &members,
        "PUT",
        &uri,
        Some("editor"),
        Some(&json!({"alt":"A logo"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        read::<baddiecore::media::Media>(response).await.alt,
        "A logo"
    );
    // The home page is outside the editor's paths, and only its live version still uses this one.
    let live = format!("/api/admin/media/{}", media.id.as_str());
    for edit in [json!({"alt": "Changed"}), json!({"folder": "Changed"})] {
        for (member, expected) in [
            ("editor", StatusCode::FORBIDDEN),
            ("reviewer", StatusCode::OK),
        ] {
            let response = call(&members, "PUT", &live, Some(member), Some(&edit)).await;
            assert_eq!(response.status(), expected, "{member} {edit}");
        }
    }
    // Several files move together, and the ones that the member may not change stay.
    let missing = "00000000-0000-4000-8000-000000000000";
    let together = |folder: &str| json!({"media": [media.id.as_str(), uploaded.id.as_str(), missing], "folder": folder});
    let all = "/api/admin/media/move";
    let response = call(
        &members,
        "POST",
        all,
        Some("editor"),
        Some(&together("A/B")),
    )
    .await;
    assert_eq!(
        read::<Value>(response).await,
        json!({"moved": [uploaded.id.as_str()], "kept": [media.id.as_str()]})
    );
    let folder_of = |library: &[baddiecore::media::LibraryItem],
                     id: &baddiecore::media::MediaId| {
        let item = library.iter().find(|item| &item.media.id == id).unwrap();
        item.folder.clone()
    };
    let library = bootstrap(&app).await.media;
    assert_eq!(folder_of(&library, &uploaded.id), "A/B");
    assert_eq!(folder_of(&library, &media.id), "Changed");
    let response = call(
        &members,
        "POST",
        all,
        Some("reviewer"),
        Some(&together(" Brand ")),
    )
    .await;
    let answer: Value = read(response).await;
    assert_eq!(answer["moved"].as_array().unwrap().len(), 2);
    assert_eq!(answer["kept"], json!([]));
    let long = together(&"x".repeat(81));
    let response = call(&members, "POST", all, Some("admin"), Some(&long)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    // A page within the editor's paths does not stop them.
    let mut own = create_test_page(&app, "/other").await;
    own.seo.image = Some(uploaded.id.clone());
    let uri_own = format!("/api/admin/pages/{}", own.id);
    let own: Page = {
        let response = call(&members, "PUT", &uri_own, Some("editor"), Some(&own)).await;
        assert_eq!(response.status(), StatusCode::OK);
        read(response).await
    };
    let edit = json!({"alt": "A logo"});
    let response = call(&members, "PUT", &uri, Some("editor"), Some(&edit)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut own = own;
    own.seo.image = None;
    assert_eq!(
        send(&app, "PUT", &uri_own, Some(&json!(own))).await,
        StatusCode::OK
    );
    let library = bootstrap(&app).await.media;
    let item = library
        .iter()
        .find(|item| item.media.id == uploaded.id)
        .unwrap();
    assert_eq!(item.folder, "Brand");
    assert_eq!(item.media.alt, "A logo");
    assert_eq!(
        call(&members, "DELETE", &uri, Some("editor"), None::<&Value>)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&members, "DELETE", &uri, Some("admin"), None::<&Value>)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&members, "DELETE", &uri, Some("admin"), None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    // Deleting the row also deletes the bytes from the media store.
    assert!(matches!(
        app.media.head(&stored).await,
        Err(object_store::Error::NotFound { .. })
    ));
    let public = format!("/media/{}", uploaded.id.as_str());
    assert_eq!(
        call(&app.app, "GET", &public, None, None::<&Value>)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}
