//! Uploaded images. MySQL holds their metadata; the bytes live in an object
//! store (a local folder, S3 or Azure Blob) under the media ID. Bytes never
//! change after upload, so public responses are cacheable forever.
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use axum::{
    Extension,
    body::{Body, Bytes},
    extract::{Path as AxumPath, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use mysql::prelude::Queryable;
use object_store::{
    ObjectStore, ObjectStoreExt, ObjectStoreScheme, aws::AmazonS3Builder,
    azure::MicrosoftAzureBuilder, local::LocalFileSystem, path::Path as Key, prefix::PrefixStore,
};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use crate::{
    ApiError, AppState, ComponentType, ComponentTypeId, Content, FieldKind, Item, ItemType,
    ItemTypeId, Json, Page, Result, SitePath, Template, TemplateId, auth,
    db::{db_error, json, load_all, parse},
    item_admin::ItemReview,
    items::ItemContent,
    schedule, workflow,
};

/// Where image bytes live, keyed by media ID.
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

fn key(id: &MediaId) -> Key {
    Key::from(id.as_str())
}

fn store_error(error: object_store::Error) -> ApiError {
    store_error_message(&error.to_string())
}

fn store_error_message(message: &str) -> ApiError {
    eprintln!("media store failed: {message}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "media storage failed".into(),
    )
}

/// Deletes bytes no row points at. A failure leaves an unreachable orphan, so it
/// is logged rather than returned.
async fn forget(store: &Store, id: &MediaId) {
    match store.delete(&key(id)).await {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => {}
        Err(error) => eprintln!("could not delete media bytes {}: {error}", id.as_str()),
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
}

/// How many leading bytes `sniff` reads, so serving needs only the start of a file.
const SNIFF_BYTES: usize = 4096;

/// The content type of a supported image, judged by its first `SNIFF_BYTES` only.
fn sniff(bytes: &[u8]) -> Option<&'static str> {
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

/// Media IDs that `page` references: its social image, and the media fields of
/// its components and of `page_fields`, its template's page fields, group entries included. Values that are not media IDs are skipped;
/// validation reports them.
pub(crate) fn referenced(
    page: &Page,
    page_fields: &[crate::Field],
    component_types: &HashMap<ComponentTypeId, ComponentType>,
) -> Vec<MediaId> {
    let components =
        crate::definitions::values_of_kind(page, page_fields, component_types, FieldKind::Media)
            .into_iter()
            .filter_map(MediaId::parse);
    page.seo
        .image
        .clone()
        .into_iter()
        .chain(components)
        .collect()
}

/// Media IDs in the media fields of `values`, group entries included.
pub(crate) fn referenced_values(fields: &[crate::Field], values: &crate::Fields) -> Vec<MediaId> {
    let mut found = Vec::new();
    crate::definitions::visit_values(fields, values, &mut |field, value| {
        if field.kind == FieldKind::Media {
            found.extend(value.as_str().and_then(MediaId::parse));
        }
    });
    found
}

/// Folder names belong to the admin library, never to published snapshots.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryItem {
    #[serde(flatten)]
    pub media: Media,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
}

pub(crate) fn find(db: &mut impl Queryable, id: &MediaId) -> Result<Option<Media>> {
    Ok(library_item(db, id)?.map(|item| item.media))
}

fn library_item(db: &mut impl Queryable, id: &MediaId) -> Result<Option<LibraryItem>> {
    let raw: Option<String> = db
        .exec_first("SELECT data FROM media WHERE id=?", (id.as_str(),))
        .map_err(db_error)?;
    raw.map(|raw| parse(&raw)).transpose()
}

/// Every media item, newest first, without bytes.
pub(crate) fn list(db: &mut impl Queryable) -> Result<Vec<LibraryItem>> {
    let mut media: Vec<LibraryItem> = load_all(db, "media")?;
    media.sort_by_key(|item| {
        (
            std::cmp::Reverse(item.media.created_at),
            item.media.id.clone(),
        )
    });
    Ok(media)
}

#[derive(Deserialize)]
pub(super) struct Upload {
    filename: String,
}

/// Any member may upload. The client's Content-Type header is ignored.
pub(super) async fn upload(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Query(input): Query<Upload>,
    bytes: Bytes,
) -> Result<(StatusCode, Json<Media>)> {
    let filename = input.filename.trim().to_owned();
    if filename.is_empty() || filename.chars().count() > 255 {
        return Err(ApiError::bad("filename must have 1 to 255 characters"));
    }
    let content_type = sniff(&bytes)
        .ok_or_else(|| ApiError::bad("only PNG, JPEG, GIF, WebP and AVIF images are supported"))?;
    // Bytes first, then the row: a failure in between leaves an orphan, never a
    // row without bytes.
    let id = MediaId::new();
    let size = bytes.len() as i64;
    state
        .media
        .put(&key(&id), bytes.into())
        .await
        .map_err(store_error)?;
    let created = state
        .run_as(editor, {
            let id = id.clone();
            move |db, access| {
                let media = Media {
                    id,
                    filename,
                    content_type: content_type.into(),
                    size,
                    alt: String::new(),
                    uploaded_by: access.id,
                    created_at: schedule::now(),
                };
                db.exec_drop(
                    "INSERT INTO media(id,data) VALUES(?,?)",
                    (media.id.as_str(), json(&media)?),
                )
                .map_err(db_error)?;
                Ok((StatusCode::CREATED, Json(media)))
            }
        })
        .await;
    if created.is_err() {
        forget(&state.media, &id).await;
    }
    created
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum MediaEdit {
    Description { alt: String },
    Move { folder: String },
}

/// Editors may change an image unless a page outside their paths uses it: its alt
/// text goes live there at the next publication.
pub(super) async fn update(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<MediaEdit>,
) -> Result<Json<LibraryItem>> {
    let id = MediaId::parse(&id).ok_or_else(ApiError::not_found)?;
    state
        .run_as(editor, move |db, access| {
            let mut media = library_item(db, &id)?.ok_or_else(ApiError::not_found)?;
            if access.role == workflow::Role::Editor
                && !page_users(db, &id)?.iter().all(|path| access.allows(path))
            {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "a page outside your paths uses this image; ask a reviewer or administrator to change it".into(),
                ));
            }
            match input {
                MediaEdit::Description { alt } => media.media.alt = alt,
                MediaEdit::Move { folder } => {
                    let folder = folder.trim();
                    if folder.chars().count() > 80 || folder.contains(char::is_control) {
                        return Err(ApiError::bad("Use up to 80 characters for a folder name"));
                    }
                    media.folder = folder.to_owned();
                }
            }
            db.exec_drop(
                "UPDATE media SET data=? WHERE id=?",
                (json(&media)?, id.as_str()),
            )
            .map_err(db_error)?;
            Ok(Json(media))
        })
        .await
}

/// Admin only. Refuses while any draft, live page, schedule or review uses the item.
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
                let pages = page_users(db, &id)?.into_iter().map(String::from);
                let users: Vec<String> = pages.chain(item_users(db, &id)?).collect();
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

/// Paths of pages whose draft, published snapshot, scheduled snapshot or review uses `id`.
fn page_users(db: &mut impl Queryable, id: &MediaId) -> Result<BTreeSet<SitePath>> {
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
    for page in load_all::<Page>(db, "pages")? {
        let page_fields = templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        if referenced(&page, page_fields, &component_types).contains(id) {
            users.insert(page.slug);
        }
    }
    let snapshots: Vec<String> = db
        .query("SELECT data FROM snapshots UNION ALL SELECT data FROM scheduled_publications")
        .map_err(db_error)?;
    let mut contents = snapshots
        .iter()
        .map(|raw| parse::<Content>(raw))
        .collect::<Result<Vec<_>>>()?;
    contents.extend(
        load_all::<workflow::Review>(db, "reviews")?
            .into_iter()
            .map(|review| review.content),
    );
    for content in contents {
        if content.media.iter().any(|media| &media.id == id) {
            users.insert(content.page.slug);
        }
    }
    Ok(users)
}

/// Shared items whose draft, live version or review uses `id`, as `item <name>`.
fn item_users(db: &mut impl Queryable, id: &MediaId) -> Result<BTreeSet<String>> {
    let mut users = BTreeSet::new();
    let types: HashMap<ItemTypeId, ItemType> = load_all::<ItemType>(db, "item_types")?
        .into_iter()
        .map(|kind| (kind.id.clone(), kind))
        .collect();
    for item in load_all::<Item>(db, "items")? {
        let fields = types.get(&item.type_id).map_or(&[][..], |t| &t.fields);
        if referenced_values(fields, &item.fields).contains(id) {
            users.insert(format!("item {}", item.name));
        }
    }
    let live: Vec<String> = db
        .query("SELECT data FROM item_snapshots")
        .map_err(db_error)?;
    let mut contents = live
        .iter()
        .map(|raw| parse::<ItemContent>(raw))
        .collect::<Result<Vec<_>>>()?;
    contents.extend(
        load_all::<ItemReview>(db, "item_reviews")?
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

/// Public, and served from the media store alone: image traffic never takes a
/// database slot. The type comes from the bytes, the same check upload made.
/// The bytes stream through as the store yields them, so each download holds
/// one chunk in memory rather than the whole file.
pub(super) async fn serve(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response> {
    let id = MediaId::parse(&id).ok_or_else(ApiError::not_found)?;
    let object = match state.media.get(&key(&id)).await {
        Ok(object) => object,
        Err(object_store::Error::NotFound { .. }) => return Err(ApiError::not_found()),
        Err(error) => return Err(store_error(error)),
    };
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
        sniff(&head).ok_or_else(|| store_error_message("stored media is not a supported image"))?;
    // A store failure after the headers can only cut the response short.
    let rest = chunks.map(move |chunk| {
        chunk.inspect_err(|error| eprintln!("media store failed mid-download: {error}"))
    });
    let body = Body::from_stream(stream::once(async { Ok(Bytes::from(head)) }).chain(rest));
    Ok((
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (header::CONTENT_LENGTH, size.to_string()),
            (
                header::CACHE_CONTROL,
                "public, max-age=31536000, immutable".to_owned(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_supported_images_and_rejects_everything_else() {
        let avif = b"\0\0\0\x1cftypmif1\0\0\0\0mif1avifmiaf";
        for (bytes, expected) in [
            (&b"\x89PNG\r\n\x1a\n...."[..], Some("image/png")),
            (b"\xff\xd8\xff\xe0", Some("image/jpeg")),
            (b"GIF89a....", Some("image/gif")),
            (b"RIFF\0\0\0\0WEBPVP8 ", Some("image/webp")),
            (avif, Some("image/avif")),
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
