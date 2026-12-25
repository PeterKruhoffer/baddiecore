//! Uploaded images and PDFs. MySQL holds their metadata; the bytes live in an object
//! store (a local folder, S3 or Azure Blob) under the media ID. Images are stored as WebP. Bytes never
//! change after upload, so public responses are cacheable forever. A PDF can be for members;
//! see protected.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    future::Future,
    sync::Arc,
    time::Duration,
};

use axum::{
    Extension,
    body::{Body, Bytes},
    extract::{Path as AxumPath, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use mysql::prelude::Queryable;
use object_store::{
    GetResult, ObjectStore, ObjectStoreExt, ObjectStoreScheme, aws::AmazonS3Builder,
    azure::MicrosoftAzureBuilder, local::LocalFileSystem, path::Path as Key, prefix::PrefixStore,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::{Semaphore, SemaphorePermit};
use url::Url;
use uuid::Uuid;

use crate::{
    ApiError, AppState, Audience, ComponentType, ComponentTypeId, Content, FieldKind, Item,
    ItemType, ItemTypeId, Json, Page, Result, SitePath, Template, TemplateId, auth, cache,
    db::{Locked, data_of, db_error, json, load_all, load_matching, parse},
    image,
    item_admin::ItemReview,
    items::ItemContent,
    protected, richtext, schedule, trash, workflow,
};

/// Where uploaded bytes live, keyed by media ID.
pub type Store = Arc<dyn ObjectStore>;

/// Opens the store `BADDIE_MEDIA_STORE` names. Unset means the `media` folder in
/// the working directory. Otherwise `file:///absolute/dir`, `s3://bucket[/prefix]`
/// or `az://container[/prefix]`; credentials and endpoints come from the
/// provider's own `AWS_*` or `AZURE_*` variables. Installs ring as the process's
/// rustls provider unless one is already installed; a host that builds its own
/// S3 or Azure store must install a provider before building it.
pub fn open_store(setting: Option<&str>) -> std::result::Result<Store, String> {
    let Some(setting) = setting else {
        return local(std::path::Path::new("media"));
    };
    let invalid = || "BADDIE_MEDIA_STORE must be a file://, s3:// or az:// URL".to_owned();
    let url = Url::parse(setting).map_err(|_unsupported| invalid())?;
    let (scheme, prefix) = ObjectStoreScheme::parse(&url).map_err(|_unsupported| invalid())?;
    let failed = |e: object_store::Error| format!("BADDIE_MEDIA_STORE: {e}");
    // The S3 and Azure clients' TLS has no built-in crypto provider. An Err means
    // the host already installed one, which then serves.
    let _ = rustls::crypto::ring::default_provider().install_default();
    match scheme {
        ObjectStoreScheme::Local => local(&url.to_file_path().map_err(|_unsupported| invalid())?),
        ObjectStoreScheme::AmazonS3 => prefixed(
            AmazonS3Builder::from_env()
                .with_url(setting)
                .build()
                .map_err(failed)?,
            prefix,
        ),
        ObjectStoreScheme::MicrosoftAzure => prefixed(
            MicrosoftAzureBuilder::from_env()
                .with_url(setting)
                .build()
                .map_err(failed)?,
            prefix,
        ),
        _ => Err(invalid()),
    }
}

fn local(dir: &std::path::Path) -> std::result::Result<Store, String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("could not create media folder {}: {e}", dir.display()))?;
    LocalFileSystem::new_with_prefix(dir)
        .map(|store| Arc::new(store) as Store)
        .map_err(|e| format!("could not open media folder {}: {e}", dir.display()))
}

fn prefixed(store: impl ObjectStore, prefix: Key) -> std::result::Result<Store, String> {
    Ok(if prefix.as_ref().is_empty() {
        Arc::new(store)
    } else {
        Arc::new(PrefixStore::new(store, prefix))
    })
}

/// Where the bytes that anyone may load are.
pub(crate) fn public_key(id: &MediaId) -> Key {
    Key::from(id.as_str())
}

/// How long an upload, a deletion or the start of a download may wait for the store.
/// The bucket clients try again within it, but would go on for three minutes by themselves.
const STORE_LIMIT: Duration = Duration::from_secs(60);

pub(crate) async fn answered<T>(
    work: impl Future<Output = object_store::Result<T>>,
) -> object_store::Result<T> {
    tokio::time::timeout(STORE_LIMIT, work)
        .await
        .unwrap_or_else(|late| {
            Err(object_store::Error::Generic {
                store: "media",
                source: late.into(),
            })
        })
}

pub(crate) fn store_error(error: object_store::Error) -> ApiError {
    store_error_message(&error.to_string())
}

fn store_error_message(message: &str) -> ApiError {
    eprintln!("media store failed: {message}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "media storage failed".into(),
    )
}

/// Where the copy of an image for `width` is, beside the original: a folder store cannot have
/// a file and a folder of the same name.
fn copy_key(id: &MediaId, width: u32) -> Key {
    Key::from(format!("{}-{width}", id.as_str()))
}

/// Deletes bytes no row points at, with the copies made of them. A failure leaves an
/// unreachable orphan, so it is logged rather than returned.
pub(crate) async fn forget(store: &Store, id: &MediaId) {
    // The original first: `make_copy` looks for it after it stored a copy.
    delete_bytes(store, &public_key(id)).await;
    delete_bytes(store, &protected::key(id)).await;
    for width in image::WIDTHS {
        delete_bytes(store, &copy_key(id, width)).await;
    }
}

async fn delete_bytes(store: &Store, key: &Key) {
    match answered(store.delete(key)).await {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => {}
        Err(error) => eprintln!("could not delete media bytes {key}: {error}"),
    }
}

pub(crate) async fn put(store: &Store, key: &Key, bytes: Bytes) -> Result<()> {
    answered(store.put(key, bytes.into()))
        .await
        .map(|_stored| ())
        .map_err(store_error)
}

pub(crate) async fn read(store: &Store, key: &Key) -> Result<Bytes> {
    let object = answered(store.get(key)).await.map_err(store_error)?;
    object.bytes().await.map_err(store_error)
}

/// How many bytes the store holds under `key`, if any.
pub(crate) async fn stored_size(store: &Store, key: &Key) -> Result<Option<u64>> {
    match answered(store.head(key)).await {
        Ok(meta) => Ok(Some(meta.size)),
        Err(object_store::Error::NotFound { .. }) => Ok(None),
        Err(error) => Err(store_error(error)),
    }
}

/// Largest accepted upload. The upload route has its own body limit.
pub(crate) const MAX_BYTES: usize = 10 * 1024 * 1024;

/// Identifies an uploaded media item. The server creates IDs; incoming and
/// stored values become a `MediaId` only through `parse`, which deserialization uses too.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(try_from = "String", into = "String")]
pub struct MediaId(String);

impl TryFrom<String> for MediaId {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        Self::parse(&value).ok_or("invalid media id")
    }
}

impl From<MediaId> for String {
    fn from(id: MediaId) -> Self {
        id.0
    }
}

impl MediaId {
    fn new() -> Self {
        Self(Uuid::new_v4().to_string())
    }

    /// Accepts only the canonical hyphenated UUID form the server issues.
    pub fn parse(value: &str) -> Option<Self> {
        Uuid::try_parse(value)
            .ok()
            .filter(|id| id.to_string() == value)
            .map(|_| Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Media {
    pub id: MediaId,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub alt: String,
    pub uploaded_by: String,
    /// Unix seconds.
    pub created_at: i64,
    /// In pixels, as browsers show the image. Missing for PDFs, and for images that
    /// `measure_images` has not reached or cannot read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Who may open it. Published content keeps the one from when it went live, so answers
    /// get the current one from `protected::refresh`.
    #[serde(default, skip_serializing_if = "Audience::is_public")]
    pub audience: Audience,
}

impl Media {
    /// Whether media fields and the social image may hold it. File fields hold the rest.
    pub fn is_image(&self) -> bool {
        self.content_type.starts_with("image/")
    }

    /// Its public path. A PDF's ends in its filename, which browsers save it under.
    pub fn path(&self) -> String {
        let mut url = Url::parse("http://media/media").expect("a constant URL is valid");
        if let Ok(mut path) = url.path_segments_mut() {
            path.push(self.id.as_str());
            if !self.is_image() {
                path.push(&self.filename);
            }
        }
        url.path().to_owned()
    }
}

pub(crate) const PDF: &str = "application/pdf";

/// How many leading bytes `sniff` reads, so serving needs only the start of a file.
pub(crate) const SNIFF_BYTES: usize = 4096;

/// The content type of a supported file, judged by its first `SNIFF_BYTES` only.
/// A PDF must open with its header, though readers also accept junk before it:
/// such a file could be another format too.
pub(crate) fn sniff(bytes: &[u8]) -> Option<&'static str> {
    let bytes = &bytes[..bytes.len().min(SNIFF_BYTES)];
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if is_avif(bytes) {
        Some("image/avif")
    } else if bytes.starts_with(b"%PDF-") {
        Some(PDF)
    } else {
        None
    }
}

/// AVIF files open with an ISO-BMFF `ftyp` box listing an AVIF brand.
fn is_avif(bytes: &[u8]) -> bool {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let header = &bytes[..size.clamp(16, bytes.len())];
    // Major brand at 8..12, minor version at 12..16, compatible brands after.
    let major = header[8..12].as_chunks::<4>().0;
    let (compatible, _) = header[16..].as_chunks::<4>();
    major
        .iter()
        .chain(compatible)
        .any(|brand| brand == b"avif" || brand == b"avis")
}

/// Media IDs that `page` references: its social image, and the values of its
/// components and of `page_fields`, its template's page fields.
pub(crate) fn referenced(
    page: &Page,
    page_fields: &[crate::Field],
    component_types: &HashMap<ComponentTypeId, ComponentType>,
) -> Vec<MediaId> {
    let mut found: Vec<MediaId> = page.seo.image.clone().into_iter().collect();
    found.extend(referenced_values(page_fields, &page.fields));
    for component in &page.components {
        if let Some(component_type) = component_types.get(&component.type_id) {
            found.extend(referenced_values(&component_type.fields, &component.fields));
        }
    }
    found
}

/// Media IDs that `values` reference, group entries included.
pub(crate) fn referenced_values(fields: &[crate::Field], values: &crate::Fields) -> Vec<MediaId> {
    let mut found = Vec::new();
    crate::definitions::visit_values(fields, values, &mut |field, value| {
        if let Some(value) = value.as_str() {
            found.extend(in_value(field, value));
        }
    });
    found
}

/// Media IDs that one string value references: what a media or file field holds,
/// and what a URL field or a rich-text link points to under `/media/`. Values
/// that are not media IDs are skipped; validation reports them.
pub(crate) fn in_value(field: &crate::Field, value: &str) -> Vec<MediaId> {
    match field.kind {
        FieldKind::Media | FieldKind::File => MediaId::parse(value.trim()).into_iter().collect(),
        FieldKind::Url => linked(value.trim()).into_iter().collect(),
        // Any other spelling of the address has a backslash.
        FieldKind::Richtext if !value.contains("/media/") && !value.contains('\\') => Vec::new(),
        FieldKind::Richtext => richtext::links(value)
            .iter()
            .filter_map(|href| linked(href))
            .collect(),
        _ => Vec::new(),
    }
}

/// The media ID in a `/media/{id}` address, with or without a filename, query or fragment.
fn linked(href: &str) -> Option<MediaId> {
    href.strip_prefix("/media/")?
        .split(['/', '?', '#'])
        .next()
        .and_then(MediaId::parse)
}

/// Folder names belong to the admin library, never to published snapshots.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryItem {
    #[serde(flatten)]
    pub media: Media,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Whether someone let everyone open this PDF. A server from before audiences drops this
    /// together with the audience when it edits the file. The file then says neither, and no
    /// job may put it back at its public address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) opened: bool,
}

/// A media file in a content package. Its bytes sit beside it, under its ID.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct MediaDraft {
    pub(crate) id: MediaId,
    pub(crate) filename: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) alt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) folder: String,
    /// Always exported. Missing in packages from before protected files, whose files then
    /// keep the one they have.
    // YAML would otherwise write groups with a tag instead of as in JSON.
    #[serde(
        with = "serde_yaml_ng::with::singleton_map_recursive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) audience: Option<Audience>,
}

impl MediaDraft {
    /// Puts the name and folder in the form the library keeps, so that a later import
    /// finds them equal to what it stored.
    pub(crate) fn normalize(&mut self, content_type: &str) -> Result<()> {
        self.filename = library_name(&self.filename, content_type)?;
        self.folder = library_folder(&self.folder)?;
        if content_type != PDF && self.audience.as_ref().is_some_and(|a| !a.is_public()) {
            return Err(protected::only_pdfs());
        }
        Ok(())
    }
}

impl From<&LibraryItem> for MediaDraft {
    fn from(item: &LibraryItem) -> Self {
        Self {
            id: item.media.id.clone(),
            filename: item.media.filename.clone(),
            alt: item.media.alt.clone(),
            folder: item.folder.clone(),
            audience: Some(item.media.audience.clone()),
        }
    }
}

pub(crate) fn find(db: &mut impl Queryable, id: &MediaId) -> Result<Option<Media>> {
    Ok(library_item(db, id)?.map(|item| item.media))
}

pub(crate) fn library_item(db: &mut impl Queryable, id: &MediaId) -> Result<Option<LibraryItem>> {
    let raw: Option<String> = db
        .exec_first("SELECT data FROM media WHERE id=?", (id.as_str(),))
        .map_err(db_error)?;
    raw.map(|raw| parse(&raw)).transpose()
}

/// Every media item, newest first, without bytes.
pub(crate) fn list(db: &mut impl Queryable) -> Result<Vec<LibraryItem>> {
    let mut media: Vec<LibraryItem> = load_all(db, "media")?;
    media.sort_unstable_by(|a, b| {
        let (a, b) = (&a.media, &b.media);
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(media)
}

#[derive(Deserialize)]
pub(super) struct Upload {
    filename: String,
    #[serde(default)]
    folder: String,
}

/// Any member may upload. The client's Content-Type header is ignored.
pub(super) async fn upload(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Query(input): Query<Upload>,
    bytes: Bytes,
) -> Result<(StatusCode, Json<LibraryItem>)> {
    let content_type = sniff(&bytes).ok_or_else(|| {
        ApiError::bad("only PDFs and PNG, JPEG, GIF, WebP and AVIF images are supported")
    })?;
    let folder = library_folder(&input.folder)?;
    library_name(&input.filename, content_type)?;
    let (content_type, bytes) = if content_type == PDF {
        (PDF, bytes)
    } else {
        let turn = image_turn().await;
        let stored = tokio::task::spawn_blocking(move || {
            // Held here, so that it counts when the client leaves before the work is done.
            let _turn = turn;
            Bytes::from(image::stored(&bytes))
        })
        .await
        .map_err(|error| {
            eprintln!("could not convert an uploaded image: {error}");
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the image could not be converted".into(),
            )
        })?;
        (sniff(&stored).unwrap_or(content_type), stored)
    };
    let filename = library_name(&named_for(&input.filename, content_type), content_type)?;
    // Bytes first, then the row: a failure in between leaves an orphan, never a
    // row without bytes.
    let id = MediaId::new();
    let size = bytes.len() as i64;
    let (width, height) = image::dimensions(&bytes).unzip();
    put(&state.media, &public_key(&id), bytes).await?;
    let created = state
        .run_as(editor, {
            let id = id.clone();
            move |db, access| {
                let item = LibraryItem {
                    media: Media {
                        id,
                        filename,
                        content_type: content_type.into(),
                        size,
                        alt: String::new(),
                        uploaded_by: access.id,
                        created_at: schedule::now(),
                        width,
                        height,
                        audience: Audience::Public,
                    },
                    folder,
                    opened: content_type == PDF,
                };
                db.exec_drop(
                    "INSERT INTO media(id,data) VALUES(?,?)",
                    (item.media.id.as_str(), json(&item)?),
                )
                .map_err(db_error)?;
                Ok((StatusCode::CREATED, Json(item)))
            }
        })
        .await;
    if created.is_err() {
        // MySQL may have saved the row although its answer got lost. Waiting for the lock
        // settles that. When MySQL cannot tell, keep the bytes: an orphan is harmless.
        let row = id.clone();
        if let Ok(None) = state.db.run(move |db| find(db, &row)).await {
            forget(&state.media, &id).await;
        }
    }
    created
}

/// `filename` with the ending of WebP when a PNG or JPEG became one.
fn named_for(filename: &str, content_type: &str) -> String {
    match filename.trim().rsplit_once('.') {
        Some((name, ending))
            if content_type == "image/webp"
                && ["png", "jpg", "jpeg", "jfif"]
                    .iter()
                    .any(|known| ending.eq_ignore_ascii_case(known)) =>
        {
            format!("{name}.webp")
        }
        _ => filename.to_owned(),
    }
}

/// The name the library keeps for an uploaded file.
fn library_name(filename: &str, content_type: &str) -> Result<String> {
    let mut filename = filename.trim().to_owned();
    // Visitors save a PDF under this name, so it must open as one.
    if content_type == PDF && !filename.is_empty() && !is_pdf_name(&filename) {
        filename.push_str(".pdf");
    }
    if filename.is_empty() || filename.chars().count() > 255 {
        return Err(ApiError::bad("filename must have 1 to 255 characters"));
    }
    Ok(filename)
}

fn library_folder(folder: &str) -> Result<String> {
    let folder = folder.trim();
    if folder.chars().count() > 80 || folder.contains(char::is_control) {
        return Err(ApiError::bad(
            "Use up to 80 characters for a folder, with the folders above it",
        ));
    }
    Ok(folder.to_owned())
}

/// Adds a file whose bytes are stored to the library, or updates what editors can change
/// about it. `draft` must be normalized.
pub(crate) fn save(
    db: &mut Locked<'_>,
    draft: MediaDraft,
    content_type: &str,
    size: i64,
    dimensions: Option<(u32, u32)>,
) -> Result<()> {
    let old = library_item(db, &draft.id)?;
    let opened = content_type == PDF
        && match (&draft.audience, &old) {
            (Some(audience), _) => audience.is_public(),
            (None, Some(old)) => old.opened,
            (None, None) => true,
        };
    let audience = draft.audience.unwrap_or_default();
    protected::check_groups(db, &audience)?;
    if old
        .as_ref()
        .is_some_and(|old| old.media.audience != audience)
    {
        cache::clear(db)?;
    }
    let old = old.map(|old| old.media);
    let (width, height) = match &old {
        Some(old) if dimensions.is_none() => (old.width, old.height),
        _ => dimensions.unzip(),
    };
    let (uploaded_by, created_at) = match old {
        Some(old) => (old.uploaded_by, old.created_at),
        None => ("import".into(), schedule::now()),
    };
    let item = LibraryItem {
        media: Media {
            id: draft.id,
            filename: draft.filename,
            content_type: content_type.into(),
            size,
            alt: draft.alt,
            uploaded_by,
            created_at,
            width,
            height,
            audience,
        },
        folder: draft.folder,
        opened,
    };
    db.exec_drop(
        "INSERT INTO media(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
        (item.media.id.as_str(), json(&item)?),
    )
    .map_err(db_error)
}

fn is_pdf_name(filename: &str) -> bool {
    filename.to_ascii_lowercase().ends_with(".pdf")
}

#[derive(Deserialize)]
#[serde(try_from = "MediaUpdate")]
pub(super) enum MediaEdit {
    Description { alt: String },
    Move { folder: String },
    Protect { audience: Audience },
}

#[derive(Deserialize)]
struct MediaUpdate {
    alt: Option<String>,
    folder: Option<String>,
    audience: Option<Audience>,
}

impl TryFrom<MediaUpdate> for MediaEdit {
    type Error = &'static str;

    fn try_from(update: MediaUpdate) -> std::result::Result<Self, Self::Error> {
        match (update.alt, update.folder, update.audience) {
            (Some(alt), None, None) => Ok(Self::Description { alt }),
            (None, Some(folder), None) => Ok(Self::Move { folder }),
            (None, None, Some(audience)) => Ok(Self::Protect { audience }),
            _ => Err("send one of alt, folder and audience"),
        }
    }
}

/// Editors may change a file unless a page outside their paths uses it: its alt
/// text goes live there at the next publication. They may close a PDF, which counts at once, but
/// not open it to anyone new, because nobody reviews that.
pub(super) async fn update(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<MediaEdit>,
) -> Result<Json<LibraryItem>> {
    let id = MediaId::parse(&id).ok_or_else(ApiError::not_found)?;
    let store = state.media.clone();
    let protects = matches!(input, MediaEdit::Protect { .. });
    let file = id.clone();
    let saved = state
        .run_as(editor, move |db, access| {
            let mut media = library_item(db, &id)?.ok_or_else(ApiError::not_found)?;
            if access.role == workflow::Role::Editor
                && !page_users(db, &HashSet::from([&id]))?
                    .iter()
                    .all(|(_, path)| access.allows(path))
            {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "a page outside your paths uses this file; ask a reviewer or administrator to change it".into(),
                ));
            }
            match input {
                MediaEdit::Description { alt } => media.media.alt = alt,
                MediaEdit::Move { folder } => media.folder = library_folder(&folder)?,
                MediaEdit::Protect { audience } => {
                    let opens = !audience.is_within(&media.media.audience)
                        || audience.is_public() && !media.opened;
                    if access.role == workflow::Role::Editor && opens {
                        return Err(ApiError(
                            StatusCode::FORBIDDEN,
                            "only reviewers and administrators can open a PDF to more people; ask one of them".into(),
                        ));
                    }
                    protected::change(db, &store, &media.media, &audience)?;
                    media.opened = audience.is_public();
                    media.media.audience = audience;
                }
            }
            db.exec_drop(
                "UPDATE media SET data=? WHERE id=?",
                (json(&media)?, id.as_str()),
            )
            .map_err(db_error)?;
            Ok(Json(media))
        })
        .await;
    if protects && saved.is_err() {
        protected::undo(&state, file).await;
    }
    saved
}

/// Every writer waits while files move, so it has to end within a few seconds.
const MAX_MOVED: usize = 2000;

#[derive(Deserialize)]
pub(super) struct Move {
    media: HashSet<MediaId>,
    folder: String,
}

#[derive(Serialize)]
pub(super) struct Moved {
    moved: Vec<MediaId>,
    /// Those that stay, because the member may not change them.
    kept: Vec<MediaId>,
}

/// Puts files in one folder, except those that `update` would refuse. Files deleted meanwhile
/// are in neither list.
pub(super) async fn move_together(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<Move>,
) -> Result<Json<Moved>> {
    let folder = library_folder(&input.folder)?;
    if input.media.is_empty() || input.media.len() > MAX_MOVED {
        return Err(ApiError::bad(format!("choose 1 to {MAX_MOVED} files")));
    }
    state
        .run_as(editor, move |db, access| {
            let mut refused = HashSet::new();
            if access.role == workflow::Role::Editor {
                for (id, path) in page_users(db, &input.media.iter().collect())? {
                    if !access.allows(&path) {
                        refused.insert(id);
                    }
                }
            }
            let (kept, allowed) = input.media.into_iter().partition(|id| refused.contains(id));
            let allowed: Vec<MediaId> = allowed;
            let mut moved = Vec::with_capacity(allowed.len());
            for id in allowed {
                let Some(mut item) = library_item(db, &id)? else {
                    continue;
                };
                item.folder.clone_from(&folder);
                db.exec_drop(
                    "UPDATE media SET data=? WHERE id=?",
                    (json(&item)?, id.as_str()),
                )
                .map_err(db_error)?;
                moved.push(id);
            }
            Ok(Json(Moved { moved, kept }))
        })
        .await
}

/// Admin only. Refuses while any draft, live page, schedule or review uses the item, or the trash
/// does, because deleted media cannot come back.
pub(super) async fn delete(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    let id = MediaId::parse(&id).ok_or_else(ApiError::not_found)?;
    state
        .run_as(editor, {
            let id = id.clone();
            move |db, access| {
                access.admin()?;
                find(db, &id)?.ok_or_else(ApiError::not_found)?;
                let pages = page_users(db, &HashSet::from([&id]))?
                    .into_iter()
                    .map(|(_, path)| String::from(path));
                let mut users: Vec<String> = pages.chain(item_users(db, &id)?).collect();
                users.extend(trash::users_of_media(db, id.as_str())?);
                if !users.is_empty() {
                    return Err(ApiError::conflict(format!(
                        "media is still used by {}",
                        users.join(", ")
                    )));
                }
                db.exec_drop("DELETE FROM media WHERE id=?", (id.as_str(),))
                    .map_err(db_error)?;
                Ok(())
            }
        })
        .await?;
    // The row is gone first, so no page can reference bytes that are missing.
    forget(&state.media, &id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The rows of `table` that may reference one of `ids`. The text of a rich-text link may
/// spell any character as an escape, so a row with such escapes counts as well.
fn mentioning<T: DeserializeOwned>(
    db: &mut impl Queryable,
    table: &str,
    ids: &HashSet<&MediaId>,
) -> Result<Vec<T>> {
    let ids: HashSet<&[u8]> = ids.iter().map(|id| id.as_str().as_bytes()).collect();
    let data = data_of(table);
    load_matching(db, &format!("SELECT {data} FROM {table}"), |raw| {
        raw.as_bytes()
            .windows(uuid::fmt::Hyphenated::LENGTH)
            .any(|text| text[8] == b'-' && ids.contains(text))
            || raw.contains("\\u00")
    })
}

/// Which of `ids` a page uses in its draft, published snapshot, scheduled snapshot or review,
/// each with the path of that page.
fn page_users(
    db: &mut impl Queryable,
    ids: &HashSet<&MediaId>,
) -> Result<BTreeSet<(MediaId, SitePath)>> {
    let component_types: HashMap<ComponentTypeId, ComponentType> =
        load_all::<ComponentType>(db, "component_types")?
            .into_iter()
            .map(|component_type| (component_type.id.clone(), component_type))
            .collect();
    let templates: HashMap<TemplateId, Template> = load_all::<Template>(db, "templates")?
        .into_iter()
        .map(|template| (template.id.clone(), template))
        .collect();
    let mut users = BTreeSet::new();
    for page in mentioning::<Page>(db, "pages", ids)? {
        let page_fields = templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        for id in referenced(&page, page_fields, &component_types) {
            if ids.contains(&id) {
                users.insert((id, page.slug.clone()));
            }
        }
    }
    let mut contents: Vec<Content> = mentioning(db, "snapshots", ids)?;
    contents.extend(mentioning(db, "member_snapshots", ids)?);
    contents.extend(mentioning(db, "full_versions", ids)?);
    contents.extend(mentioning(db, "scheduled_publications", ids)?);
    contents.extend(
        mentioning::<workflow::Review>(db, "reviews", ids)?
            .into_iter()
            .map(|review| review.content),
    );
    for content in contents {
        for media in content.media {
            if ids.contains(&media.id) {
                users.insert((media.id, content.page.slug.clone()));
            }
        }
    }
    Ok(users)
}

/// Shared items whose draft, live version or review uses `id`, as `item <name>`.
fn item_users(db: &mut impl Queryable, id: &MediaId) -> Result<BTreeSet<String>> {
    let mut users = BTreeSet::new();
    let ids = &HashSet::from([id]);
    let types: HashMap<ItemTypeId, ItemType> = load_all::<ItemType>(db, "item_types")?
        .into_iter()
        .map(|kind| (kind.id.clone(), kind))
        .collect();
    for item in mentioning::<Item>(db, "items", ids)? {
        let fields = types.get(&item.type_id).map_or(&[][..], |t| &t.fields);
        if referenced_values(fields, &item.fields).contains(id) {
            users.insert(format!("item {}", item.name));
        }
    }
    let mut contents: Vec<ItemContent> = mentioning(db, "item_snapshots", ids)?;
    contents.extend(
        mentioning::<ItemReview>(db, "item_reviews", ids)?
            .into_iter()
            .map(|review| review.content),
    );
    for content in contents {
        if content.media.iter().any(|media| &media.id == id) {
            users.insert(format!("item {}", content.item.name));
        }
    }
    Ok(users)
}

impl AppState {
    /// Records the width and height of images that were uploaded before the CMS did so.
    /// Published pages have them from their next publication on.
    pub async fn measure_images(self) {
        let unmeasured = self
            .db
            .read(|db| {
                db.query("SELECT id FROM media WHERE JSON_VALUE(data,'$.width') IS NULL AND JSON_VALUE(data,'$.content_type') LIKE 'image/%'")
                    .map_err(db_error)
            })
            .await;
        let ids: Vec<String> = match unmeasured {
            Ok(ids) => ids,
            Err(error) => return eprintln!("could not list images to measure: {}", error.1),
        };
        for id in ids.iter().filter_map(|id| MediaId::parse(id)) {
            if let Err(error) = self.measure(id.clone()).await {
                eprintln!("could not measure image {}: {}", id.as_str(), error.1);
            }
        }
    }

    async fn measure(&self, id: MediaId) -> Result<()> {
        // Enough for all but JPEGs with a large preview or profile in front.
        const START: u64 = 64 * 1024;
        let start = answered(self.media.get_range(&public_key(&id), 0..START))
            .await
            .map_err(store_error)?;
        let found = match image::dimensions(&start) {
            None if start.len() as u64 == START => {
                image::dimensions(&read(&self.media, &public_key(&id)).await?)
            }
            found => found,
        };
        let Some((width, height)) = found else {
            return Ok(());
        };
        self.db
            .run(move |db| {
                let Some(mut item) = library_item(db, &id)? else {
                    return Ok(());
                };
                item.media.width = Some(width);
                item.media.height = Some(height);
                db.exec_drop(
                    "UPDATE media SET data=? WHERE id=?",
                    (json(&item)?, id.as_str()),
                )
                .map_err(db_error)
            })
            .await
    }
}

#[derive(Deserialize)]
pub(super) struct Size {
    w: Option<String>,
}

/// The file as the library keeps it, or with `w` a smaller copy of an image, made on first request.
pub(super) async fn serve(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(size): Query<Size>,
) -> Result<Response> {
    let Some(width) = size.w else {
        return respond(&state, &id, None).await;
    };
    let id = MediaId::parse(&id).ok_or_else(ApiError::not_found)?;
    // Fixed widths, so that nobody can fill the store with copies.
    let width = image::WIDTHS
        .into_iter()
        .find(|known| known.to_string() == width)
        .ok_or_else(|| ApiError::bad("w must be 640, 1600 or 2400"))?;
    let copy = copy_key(&id, width);
    let object = match open(&state.media, &copy).await? {
        Some(object) => Some(object),
        None => {
            make_copy(&state.media, &id, width).await?;
            open(&state.media, &copy).await?
        }
    };
    match object {
        Some(object) if object.meta.size > 0 => send_public(object, None).await,
        _ => respond(&state, id.as_str(), None).await,
    }
}

/// Images are read one at a time: a large progressive JPEG takes over 200 MB for that moment.
async fn image_turn() -> SemaphorePermit<'static> {
    static TURN: Semaphore = Semaphore::const_new(1);
    TURN.acquire().await.expect("the semaphore is never closed")
}

/// Stores the copy of an image for `width`, or an empty one when the original serves better,
/// so that it is not tried again.
async fn make_copy(store: &Store, id: &MediaId, width: u32) -> Result<()> {
    let turn = image_turn().await;
    let copy = copy_key(id, width);
    // Another visitor may have asked for the same one first.
    if open(store, &copy).await?.is_some() {
        return Ok(());
    }
    let (store, id) = (store.clone(), id.clone());
    // On its own, so that the work is kept when the visitor leaves, and still counts as the one.
    tokio::spawn(async move {
        let _turn = turn;
        let Some(original) = open(&store, &public_key(&id)).await? else {
            return Err(ApiError::not_found());
        };
        let original = original.bytes().await.map_err(store_error)?;
        let made = tokio::task::spawn_blocking(move || image::smaller(&original, width))
            .await
            .unwrap_or_else(|error| {
                eprintln!("could not make a smaller copy of {}: {error}", id.as_str());
                None
            });
        answered(store.put(&copy, made.unwrap_or_default().into()))
            .await
            .map_err(store_error)?;
        // Deleted meanwhile, the image must not live on in its copy.
        if stored_size(&store, &public_key(&id)).await?.is_none() {
            delete_bytes(&store, &copy).await;
        }
        Ok(())
    })
    .await
    .unwrap_or_else(|error| Err(store_error_message(&error.to_string())))
}

/// A PDF under its filename. The name only tells the browser what to save it as,
/// so it is not compared with the library.
pub(super) async fn serve_named(
    State(state): State<AppState>,
    AxumPath((id, filename)): AxumPath<(String, String)>,
) -> Result<Response> {
    respond(&state, &id, Some(&filename)).await
}

/// Public, and served from the media store alone: media traffic never takes a
/// database slot.
async fn respond(state: &AppState, id: &str, filename: Option<&str>) -> Result<Response> {
    if filename.is_some_and(|name| !is_pdf_name(name)) {
        return Err(ApiError::not_found());
    }
    let id = MediaId::parse(id).ok_or_else(ApiError::not_found)?;
    let object = open(&state.media, &public_key(&id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    send_public(object, filename).await
}

pub(crate) async fn open(store: &Store, key: &Key) -> Result<Option<GetResult>> {
    match answered(store.get(key)).await {
        Ok(object) => Ok(Some(object)),
        Err(object_store::Error::NotFound { .. }) => Ok(None),
        Err(error) => Err(store_error(error)),
    }
}

async fn send_public(object: GetResult, filename: Option<&str>) -> Result<Response> {
    let mut response = send(object).await?;
    let headers = response.headers_mut();
    if filename.is_some() && headers[header::CONTENT_TYPE] != PDF {
        return Err(ApiError::not_found());
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    Ok(response)
}

/// Streams `object`, so each download holds one chunk in memory rather than the whole file.
/// The type comes from the bytes, the same check upload made. Callers say who may keep the answer.
pub(crate) async fn send(object: GetResult) -> Result<Response> {
    let size = object.meta.size;
    let mut chunks = object.into_stream();
    let mut head = Vec::new();
    while head.len() < SNIFF_BYTES {
        match chunks.next().await {
            Some(chunk) => head.extend_from_slice(&chunk.map_err(store_error)?),
            None => break,
        }
    }
    let content_type =
        sniff(&head).ok_or_else(|| store_error_message("stored media is not a supported file"))?;
    // A store failure after the headers can only cut the response short.
    let rest = chunks.map(move |chunk| {
        chunk.inspect_err(|error| eprintln!("media store failed mid-download: {error}"))
    });
    let body = Body::from_stream(stream::once(async { Ok(Bytes::from(head)) }).chain(rest));
    let mut response = (
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (header::CONTENT_LENGTH, size.to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        body,
    )
        .into_response();
    // A PDF can hold scripts and forms, and this may be the admin's own origin,
    // so browsers download it rather than open it here.
    if content_type == PDF {
        response.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        );
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_supported_files_and_rejects_everything_else() {
        let avif = b"\0\0\0\x1cftypmif1\0\0\0\0mif1avifmiaf";
        for (bytes, expected) in [
            (&b"\x89PNG\r\n\x1a\n...."[..], Some("image/png")),
            (b"\xff\xd8\xff\xe0", Some("image/jpeg")),
            (b"GIF89a....", Some("image/gif")),
            (b"RIFF\0\0\0\0WEBPVP8 ", Some("image/webp")),
            (avif, Some("image/avif")),
            (b"%PDF-1.7\n", Some("application/pdf")),
            (b"<script>alert(1)</script>%PDF-1.7\n", None),
            (b"\0\0\0\x18ftypmp42\0\0\0\0isommp42", None),
            (b"<html><script>", None),
            (b"<svg xmlns=", None),
            (b"", None),
        ] {
            assert_eq!(sniff(bytes), expected, "{bytes:?}");
        }
    }

    #[test]
    fn media_ids_are_canonical_uuids() {
        let id = MediaId::new();
        assert_eq!(MediaId::parse(id.as_str()), Some(id.clone()));
        assert_eq!(MediaId::parse(&id.as_str().to_uppercase()), None);
        assert_eq!(MediaId::parse(""), None);
        assert_eq!(MediaId::parse("logo.png"), None);
        assert!(serde_json::from_str::<MediaId>("\"logo.png\"").is_err());
    }
}
