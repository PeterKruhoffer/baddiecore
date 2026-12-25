//! Portable zip packages of page drafts, for moving content between installations.
//!
//! A package uses the same layout as a `pull` export: `pages/`, the `items/` those pages
//! reach, and the `templates/`, `component-types/` and `item-types/` they all use. Installing
//! merges pages and items as drafts and only adds definitions the target lacks; existing
//! definitions stay under Git's control.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::{Cursor, Read, Seek, Write},
};

use axum::{
    Extension,
    body::Bytes,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use zip::{CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{
    ApiError, AppState, Field, Json, Result, SitePath, auth,
    db::{StoredData, load_data},
    definitions,
    media::{self, MediaId},
    serialization::{
        self, DefinitionPolicy, Items, MAX_FILE_SIZE, Merged, export_files, export_path,
    },
    uses, workflow,
};

const MAX_ENTRIES: usize = 10_000;
const MAX_UNPACKED_SIZE: u64 = 64 * 1024 * 1024;

#[derive(Deserialize)]
pub(crate) struct ExportQuery {
    path: String,
}

/// Download the page at `path` and every page below it as a zip package.
pub(crate) async fn export(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Query(query): Query<ExportQuery>,
) -> Result<Response> {
    let path: SitePath = query.path.parse().map_err(ApiError::bad)?;
    let filename = package_filename(path.as_str());
    let data = state
        .read_as(editor, move |db, access| {
            access.admin()?;
            select(load_data(db, true)?, &path)
        })
        .await?;
    // Encode and compress outside the lock so other editors do not wait on it.
    let bytes = state
        .db
        .unlocked(move |_| {
            let files = export_files(&data).map_err(|e| ApiError::bad(e.0))?;
            zip_files(&files)
        })
        .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        bytes,
    )
        .into_response())
}

/// The pages at and below `path`, with the definitions and items they use.
pub(crate) fn select(mut data: StoredData, path: &SitePath) -> Result<StoredData> {
    data.pages
        .retain(|page| page.slug == *path || page.slug.is_descendant_of(path));
    if data.pages.is_empty() {
        return Err(ApiError::bad("no pages at or below this path"));
    }
    // Items that no page references, such as a footer, belong to the whole site.
    if *path != SitePath::root() {
        keep_reached_items(&mut data);
    }
    keep_used_definitions(&mut data);
    Ok(data)
}

/// Drops items that `data.pages` do not reach, directly or through other items.
fn keep_reached_items(data: &mut StoredData) {
    let component_types: HashMap<_, _> = data
        .component_types
        .iter()
        .map(|c| (c.id.clone(), c.clone()))
        .collect();
    let mut next = BTreeSet::new();
    for page in &data.pages {
        let template = data.templates.iter().find(|t| t.id == page.template_id);
        let page_fields = template.map_or(&[][..], |t| &t.fields);
        next.extend(uses::of_page(page, page_fields, &component_types));
    }
    let mut reached = BTreeSet::new();
    while let Some(id) = next.pop_first() {
        let item = data.items.iter().find(|item| item.id == id.as_str());
        if !reached.insert(id) {
            continue;
        }
        if let Some(item) = item
            && let Some(kind) = data.item_types.iter().find(|t| t.id == item.type_id)
        {
            uses::collect(&kind.fields, &item.fields, &mut next);
        }
    }
    data.items.retain(|item| reached.contains(item.id.as_str()));
}

/// Drops the definitions that nothing in `data` uses: no page or item directly, and no field
/// or region of a definition that is used.
fn keep_used_definitions(data: &mut StoredData) {
    let mut templates: HashSet<_> = data.pages.iter().map(|p| p.template_id.clone()).collect();
    let placed = data.pages.iter().flat_map(|p| &p.components);
    let mut component_types: HashSet<_> = placed.map(|c| c.type_id.clone()).collect();
    let mut item_types: HashSet<_> = data.items.iter().map(|i| i.type_id.clone()).collect();
    loop {
        let found = (templates.len(), component_types.len(), item_types.len());
        let used = data.templates.iter().filter(|t| templates.contains(&t.id));
        let regions = used.clone().flat_map(|t| &t.regions);
        component_types = definitions::with_nested_types(
            regions
                .flat_map(|r| &r.allowed_component_types)
                .chain(&component_types),
            &data.component_types,
        );
        let of_component_types = data
            .component_types
            .iter()
            .filter(|c| component_types.contains(&c.id))
            .map(|c| &c.fields);
        let of_item_types = data
            .item_types
            .iter()
            .filter(|t| item_types.contains(&t.id))
            .map(|t| &t.fields);
        let fields: Vec<&Field> = used
            .map(|t| &t.fields)
            .chain(of_component_types)
            .chain(of_item_types)
            .flat_map(|fields| definitions::with_entry_fields(fields))
            .collect();
        templates.extend(fields.iter().flat_map(|f| f.templates.iter().cloned()));
        item_types.extend(fields.iter().flat_map(|f| f.item_types.iter().cloned()));
        if found == (templates.len(), component_types.len(), item_types.len()) {
            break;
        }
    }
    data.templates.retain(|t| templates.contains(&t.id));
    data.component_types
        .retain(|c| component_types.contains(&c.id));
    data.item_types.retain(|t| item_types.contains(&t.id));
}

/// Install a zip package. Pages and items become drafts; nothing is published.
pub(crate) async fn install(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    body: Bytes,
) -> Result<Json<Merged>> {
    // Unpack only after the admin check, so others cannot make the server inflate archives.
    // Unpacking happens outside the lock so other editors do not wait on it.
    let checked = editor.clone();
    // Editorial work, so it counts against the editorial limit, not public reads.
    let items = state
        .db
        .unlocked(move |db| {
            workflow::access(db, checked)?.admin()?;
            let items = unzip(&body).map_err(|e| ApiError::bad(e.0))?;
            if items.pages() == 0 {
                return Err(ApiError::bad("package contains no pages"));
            }
            Ok(items)
        })
        .await?;
    state
        .run_as(editor, move |db, access| {
            // Recheck under the lock, so access revoked while unpacking still applies.
            access.admin()?;
            Ok(Json(serialization::merge_items(
                db,
                items,
                DefinitionPolicy::AddMissing,
            )?))
        })
        .await
}

fn package_filename(path: &str) -> String {
    let name: String = path
        .trim_matches('/')
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if name.is_empty() {
        "baddiecore-site.zip".into()
    } else {
        format!("baddiecore-{name}.zip")
    }
}

/// The media that the pages and items in `data` reference, links included.
pub(crate) fn used_media(data: &StoredData) -> HashSet<MediaId> {
    let component_types: HashMap<_, _> = data
        .component_types
        .iter()
        .map(|c| (c.id.clone(), c.clone()))
        .collect();
    let mut used = HashSet::new();
    for page in &data.pages {
        let template = data.templates.iter().find(|t| t.id == page.template_id);
        let page_fields = template.map_or(&[][..], |t| &t.fields);
        used.extend(media::referenced(page, page_fields, &component_types));
    }
    for item in &data.items {
        if let Some(kind) = data.item_types.iter().find(|t| t.id == item.type_id) {
            used.extend(media::referenced_values(&kind.fields, &item.fields));
        }
    }
    used
}

fn failed(error: ZipError) -> ApiError {
    eprintln!("could not write package: {error}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "could not write package".into(),
    )
}

pub(crate) fn write<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    files: &[serialization::ExportFile<'_>],
) -> Result<()> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (group, id, bytes) in files {
        zip.start_file(export_path(group, id), options)
            .map_err(failed)?;
        zip.write_all(bytes).map_err(|e| failed(e.into()))?;
    }
    Ok(())
}

/// Adds a file's bytes, which are compressed already.
pub(crate) fn write_media<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    id: &MediaId,
    bytes: &[u8],
) -> Result<()> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file(format!("media/{}", id.as_str()), options)
        .map_err(failed)?;
    zip.write_all(bytes).map_err(|e| failed(e.into()))
}

fn zip_files(files: &[serialization::ExportFile<'_>]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    write(&mut zip, files)?;
    Ok(zip.finish().map_err(failed)?.into_inner())
}

/// What a package from the browser may hold. Operators' own files have no such limits.
pub(crate) struct Limits {
    entries: usize,
    unpacked: u64,
}

fn unzip(bytes: &[u8]) -> std::result::Result<Items, serialization::Error> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| serialization::Error(format!("not a valid zip file: {e}")))?;
    let limits = Limits {
        entries: MAX_ENTRIES,
        unpacked: MAX_UNPACKED_SIZE,
    };
    let refused = || {
        serialization::Error(
            "this package holds media; install it with baddiecore import on the server".into(),
        )
    };
    let items = read(&mut archive, Some(limits), |_, _, _, _| Err(refused()))?;
    if !items.media.is_empty() {
        return Err(refused());
    }
    Ok(items)
}

/// Parses every YAML file of a package, and hands `media` the index, ID, size and bytes
/// of each media file.
pub(crate) fn read<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    limits: Option<Limits>,
    mut media: impl FnMut(
        usize,
        MediaId,
        u64,
        &mut dyn Read,
    ) -> std::result::Result<(), serialization::Error>,
) -> std::result::Result<Items, serialization::Error> {
    let error = |message: &str| serialization::Error(message.into());
    if limits.as_ref().is_some_and(|l| archive.len() > l.entries) {
        return Err(error("package has too many files"));
    }
    let mut items = Items::new();
    let mut unpacked = 0;
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|e| error(&format!("could not read package: {e}")))?;
        let name = file
            .name()
            .map_err(|e| error(&format!("package has an unreadable file name: {e}")))?
            .into_owned();
        // Tolerate directory entries and the litter macOS adds when re-zipping.
        if file.is_dir() || name.starts_with("__MACOSX/") || name.ends_with(".DS_Store") {
            continue;
        }
        if file.is_symlink() {
            return Err(serialization::Error(format!("unexpected file: {name}")));
        }
        if let Some(id) = name.strip_prefix("media/").and_then(MediaId::parse) {
            let size = file.size();
            media(index, id, size, &mut file)?;
            continue;
        }
        // Never trust declared sizes; read at most one byte past each limit.
        let mut data = Vec::new();
        (&mut file)
            .take(MAX_FILE_SIZE + 1)
            .read_to_end(&mut data)
            .map_err(|e| error(&format!("could not read package: {e}")))?;
        if data.len() as u64 > MAX_FILE_SIZE {
            return Err(serialization::Error(format!("file too large: {name}")));
        }
        unpacked += data.len() as u64;
        if limits.as_ref().is_some_and(|l| unpacked > l.unpacked) {
            return Err(error("package is too large"));
        }
        items.add(&name, &data)?;
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    const PAGE: &str = "schema_version: 2\nkind: page\ndata:\n  id: about\n  title: About\n  slug: /about\n  template_id: homepage\n  components: []\n";

    #[test]
    fn filenames_follow_the_exported_path() {
        assert_eq!(package_filename("/"), "baddiecore-site.zip");
        assert_eq!(package_filename("/news/2026"), "baddiecore-news-2026.zip");
    }

    #[test]
    fn unpacks_pages_and_ignores_macos_litter() {
        let items = unzip(&package(&[
            ("pages/about.yaml", PAGE),
            ("__MACOSX/pages/._about.yaml", "junk"),
            ("pages/.DS_Store", "junk"),
        ]))
        .unwrap();
        assert_eq!(items.pages(), 1);
    }

    #[test]
    fn optional_keys_may_be_left_out_but_not_misspelled() {
        let page = |extra: &str| format!("{PAGE}{extra}");
        let read = |page: &str| unzip(&package(&[("pages/about.yaml", page)]));
        assert!(read(&page("  seo:\n    title: About us\n")).is_ok());
        assert!(read(&page("  soe:\n    title: About us\n")).is_err());
    }

    #[test]
    fn rejects_unexpected_paths_and_mismatched_ids() {
        for name in [
            "../pages/about.yaml",
            "about.yaml",
            "web/about.yaml",
            "pages/other.yaml",
        ] {
            assert!(unzip(&package(&[(name, PAGE)])).is_err(), "{name}");
        }
        assert!(unzip(b"not a zip").is_err());
    }

    #[test]
    fn rejects_duplicate_ids() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["pages/about.yaml", "pages/about.yaml"] {
            if zip.start_file(name, SimpleFileOptions::default()).is_err() {
                return; // The writer itself refuses duplicates; nothing more to check.
            }
            zip.write_all(PAGE.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        assert!(unzip(&bytes).is_err());
    }

    #[test]
    fn rejects_oversized_files() {
        let big = "x".repeat(MAX_FILE_SIZE as usize + 1);
        let error = unzip(&package(&[("pages/about.yaml", &big)]))
            .err()
            .unwrap();
        assert!(error.0.contains("too large"));
    }
}
