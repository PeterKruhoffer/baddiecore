//! Moves content packages through files instead of the browser: larger ones, and with
//! the media their content uses. For operators, on the command line.
//!
//! An import can run again. `sync_base` keeps, under `import/`, what each entry held when
//! the CMS and an imported package last agreed. An entry that differs from it in the CMS
//! was edited here since, so the import keeps that edit unless told to force.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, BufWriter, Read, Seek},
    path::Path,
};

use mysql::{Pool, prelude::Queryable};
use zip::ZipArchive;

use crate::{
    ApiError, Audience, Page, SitePath,
    db::{Locked, StoredData, TransactionMode, db_error, load_data, transaction},
    image,
    media::{self, MediaDraft, MediaId, Store},
    package::{self, Limits},
    protected,
    serialization::{
        self, Change, Error, Hashes, Side,
        format::{self, Items},
        merge::{DefinitionPolicy, first_lines, merge},
    },
};

/// How many GB a package may unpack to unless the operator allows more.
pub const DEFAULT_MAX_GB: u32 = 2;

/// What an import changed, or would change.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Entries created or updated from the package.
    pub applied: Vec<Change>,
    /// Entries that differ from the package but were changed or deleted in the CMS.
    pub kept: Vec<Change>,
    pub unchanged: usize,
    /// PDFs that are saved, but whose bytes could not go where their audience needs them, each
    /// with the reason.
    pub misplaced: Vec<String>,
}

/// The bytes of one media file inside a package.
struct Bytes {
    index: usize,
    size: u64,
    content_type: &'static str,
    /// Known once the bytes were read, which files that the store already has are not.
    dimensions: Option<(u32, u32)>,
}

/// Installs the package at `file` as drafts, in one transaction. Without `apply` it makes
/// every check and rolls back. `force` replaces entries changed in the CMS too. The package
/// may unpack to `max_gb`, with 32 MB of text for each, since parsed text stays in memory
/// and can take twenty times its size.
pub async fn import(
    db: &Pool,
    store: &Store,
    file: &Path,
    apply: bool,
    force: bool,
    max_gb: u32,
) -> Result<Outcome, Error> {
    let opened = File::open(file).map_err(|e| Error(format!("open {}: {e}", file.display())))?;
    let mut archive = ZipArchive::new(BufReader::new(opened))
        .map_err(|e| Error(format!("{} is not a zip file: {e}", file.display())))?;
    let mut bytes = HashMap::new();
    let unpacked = u64::from(max_gb) << 30;
    let limits = Limits {
        entries: usize::MAX,
        text: unpacked / 32,
        unpacked,
    };
    let mut items = package::read(&mut archive, limits, |index, id, size, head| {
        let content_type = media::sniff(head).ok_or_else(|| {
            Error(format!(
                "media/{} is not a PDF or a PNG, JPEG, GIF, WebP or AVIF image",
                id.as_str()
            ))
        })?;
        let found = Bytes {
            index,
            size,
            content_type,
            dimensions: None,
        };
        bytes.insert(id, found);
        Ok(())
    })
    .map_err(|e| match e.0.as_str() {
        package::TOO_LARGE => Error(format!(
            "{} unpacks to more than {max_gb} GB, or to more than {} MB of text; if you trust it, allow more with --max-size <GB>",
            file.display(),
            u64::from(max_gb) * 32
        )),
        _ => e,
    })?;
    let described: HashSet<&MediaId> = items.media.iter().map(|m| &m.id).collect();
    if let Some(id) = bytes.keys().find(|id| !described.contains(id)) {
        return Err(Error(format!(
            "media/{0} has no media/{0}.yaml with its name",
            id.as_str()
        )));
    }
    for draft in &mut items.media {
        let Some(found) = bytes.get(&draft.id) else {
            return Err(Error(format!(
                "media/{} ({}) has no file in the package",
                draft.id.as_str(),
                draft.filename
            )));
        };
        draft.normalize(found.content_type).map_err(|e| {
            Error(format!(
                "media/{} ({}): {}",
                draft.id.as_str(),
                draft.filename,
                e.1
            ))
        })?;
    }
    if !apply {
        return transaction(db, TransactionMode::Rollback, |tx| {
            install(tx, items, &bytes, force)
        })
        .map_err(|e| Error(e.1));
    }
    // Bytes first, then rows, as for uploads: a failure leaves orphans, never a row
    // without bytes. Bytes an interrupted import already stored are not sent again.
    let known = db
        .get_conn()
        .map_err(db_error)
        .and_then(|mut conn| media_ids(&mut conn))
        .map_err(|e| Error(e.1))?;
    let mut written = Vec::new();
    let mut result = Ok(());
    for draft in items
        .media
        .iter()
        .filter(|m| !known.contains(m.id.as_str()))
    {
        let Some(found) = bytes.get_mut(&draft.id) else {
            continue;
        };
        result = put(&mut archive, store, draft, found).await;
        if result.is_err() {
            break;
        }
        written.push(draft.id.clone());
    }
    let installed = result.and_then(|()| {
        transaction(db, TransactionMode::Commit, |tx| {
            install(tx, items, &bytes, force)
        })
        .map_err(|e| Error(e.1))
    });
    let installed = match installed {
        // Also those written above, because a stopped import may have left another copy.
        Ok(outcome) => Ok(Outcome {
            misplaced: protected::place_imported(db, store, bytes.keys()).await,
            ..outcome
        }),
        failed => failed,
    };
    // MySQL may have saved the rows although its answer got lost, so ask which there are.
    // Waiting for the lock settles that. Without an answer, orphans are harmless.
    let rows = transaction(db, TransactionMode::Rollback, |tx| media_ids(tx));
    for id in written {
        if rows.as_ref().is_ok_and(|rows| !rows.contains(id.as_str())) {
            media::forget(store, &id).await;
        }
    }
    installed
}

fn media_ids(db: &mut impl Queryable) -> crate::Result<HashSet<String>> {
    let ids: Vec<String> = db.query("SELECT id FROM media").map_err(db_error)?;
    Ok(ids.into_iter().collect())
}

async fn put<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    store: &Store,
    draft: &MediaDraft,
    found: &mut Bytes,
) -> Result<(), Error> {
    let id = &draft.id;
    let key = protected::key_for(id, draft.audience.as_ref().unwrap_or(&Audience::Public));
    if media::stored_size(store, &key)
        .await
        .map_err(|e| Error(e.1))?
        == Some(found.size)
    {
        return Ok(());
    }
    let failed = |e: String| Error(format!("could not read media/{}: {e}", id.as_str()));
    let mut data = Vec::new();
    archive
        .by_index(found.index)
        .map_err(|e| failed(e.to_string()))?
        .take(found.size + 1)
        .read_to_end(&mut data)
        .map_err(|e| failed(e.to_string()))?;
    if data.len() as u64 != found.size {
        return Err(failed("it changed during the import".into()));
    }
    found.dimensions = image::dimensions(&data);
    media::put(store, &key, data.into())
        .await
        .map_err(|e| Error(e.1))
}

fn install(
    tx: &mut Locked<'_>,
    mut items: Items,
    bytes: &HashMap<MediaId, Bytes>,
    force: bool,
) -> crate::Result<Outcome> {
    let data = load_data(tx, true)?;
    items.settle_audiences(tx, &data.pages)?;
    let library = media::list(tx)?;
    let audiences: HashMap<&MediaId, &Audience> = library
        .iter()
        .map(|item| (&item.media.id, &item.media.audience))
        // Without one, `media::save` leaves it open whether someone opened the file.
        .filter(|(_, audience)| !audience.is_public())
        .collect();
    for draft in &mut items.media {
        let kept = || audiences.get(&draft.id).copied().cloned();
        draft.audience = draft.audience.take().or_else(kept);
    }
    let entries = items.entries()?;
    let incoming: Hashes = entries
        .iter()
        .map(|e| (e.path.clone(), e.hash.clone()))
        .collect();
    let labels: HashMap<String, String> = entries.into_iter().map(|e| (e.path, e.label)).collect();
    for item in &library {
        // Browsers keep media forever, so an ID never gets other bytes.
        if let Some(found) = bytes.get(&item.media.id)
            && found.size as i64 != item.media.size
        {
            return Err(ApiError::conflict(format!(
                "media/{} ({}) is another file than the one in the media library; give the new file a new ID",
                item.media.id.as_str(),
                item.media.filename
            )));
        }
    }
    // Only what the package holds; the rest of the site is not this import's business.
    let stored: Hashes = Items::stored(data, library)
        .entries()?
        .into_iter()
        .filter(|e| incoming.contains_key(&e.path))
        .map(|e| (e.path, e.hash))
        .collect();
    let base: Hashes = tx
        .query("SELECT SUBSTRING(path,8),hash FROM sync_base WHERE path LIKE 'import/%'")
        .map_err(db_error)?
        .into_iter()
        .collect();
    let mut outcome = Outcome::default();
    let mut applied = HashSet::new();
    let changes = serialization::compare(&stored, &incoming, &base);
    outcome.unchanged = incoming.len() - changes.len();
    for mut change in changes {
        let label = labels[&change.path].clone();
        if force || change.side == Side::Files {
            change.action = if stored.contains_key(&change.path) {
                "modified"
            } else {
                "added"
            };
            applied.insert(std::mem::replace(&mut change.path, label));
            outcome.applied.push(change);
        } else {
            change.action = if stored.contains_key(&change.path) {
                "modified"
            } else {
                "deleted"
            };
            change.path = label;
            outcome.kept.push(change);
        }
    }
    items.retain(|path| applied.contains(path));
    check_paths(tx, &items)?;
    for draft in std::mem::take(&mut items.media) {
        let found = &bytes[&draft.id];
        media::save(
            tx,
            draft,
            found.content_type,
            found.size as i64,
            found.dimensions,
        )?;
    }
    merge(tx, items, DefinitionPolicy::Replace)?;
    // The CMS and the package now agree on these. Kept entries keep their older base.
    let agreed = incoming
        .iter()
        .filter(|(path, hash)| applied.contains(*path) || stored.get(*path) == Some(hash))
        .filter(|(path, hash)| base.get(*path) != Some(hash));
    record(tx, agreed)?;
    Ok(outcome)
}

fn record<'a>(
    tx: &mut Locked<'_>,
    agreed: impl Iterator<Item = (&'a String, &'a String)>,
) -> crate::Result<()> {
    tx.exec_batch(
        "INSERT INTO sync_base(path,hash) VALUES(CONCAT('import/',?),?) ON DUPLICATE KEY UPDATE hash=VALUES(hash)",
        agreed,
    )
    .map_err(db_error)
}

/// Lets an import replace the starter page for as long as nobody has edited it.
pub(crate) fn record_starter(tx: &mut Locked<'_>, page: Page) -> crate::Result<()> {
    let data = StoredData {
        pages: vec![page],
        ..StoredData::default()
    };
    let entries = Items::stored(data, Vec::new()).entries()?;
    record(tx, entries.iter().map(|e| (&e.path, &e.hash)))
}

/// Names every page of the CMS that stands in the way, before saving stops at the first.
fn check_paths(tx: &mut Locked<'_>, items: &Items) -> crate::Result<()> {
    let taken: HashMap<Vec<u8>, String> = tx
        .query("SELECT path,page_id FROM page_paths")
        .map_err(db_error)?
        .into_iter()
        .collect();
    let importing: HashSet<&str> = items.page_paths().map(|(id, _)| id).collect();
    let conflicts: Vec<String> = items
        .page_paths()
        .filter_map(|(_, path)| {
            let owner = taken.get(path.as_str().as_bytes())?;
            (!importing.contains(owner.as_str())).then(|| format!("{path} (page {owner})"))
        })
        .collect();
    if conflicts.is_empty() {
        return Ok(());
    }
    Err(ApiError::conflict(format!(
        "other pages already use these paths; move or delete them first:\n  {}",
        first_lines(&conflicts)
    )))
}

/// Writes the page at `path`, everything below it and the media they use to a new `file`.
/// Returns how many pages and media files it holds.
pub async fn export(
    db: &Pool,
    store: &Store,
    path: &str,
    file: &Path,
) -> Result<(usize, usize), Error> {
    let path: SitePath = path.parse().map_err(|e: &str| Error(e.into()))?;
    let (data, media) = transaction(db, TransactionMode::Rollback, |tx| {
        let data = package::select(load_data(tx, true)?, &path)?;
        let used = package::used_media(&data);
        let mut library = media::list(tx)?;
        library.retain(|item| used.contains(&item.media.id));
        let media: Vec<MediaDraft> = library.iter().map(MediaDraft::from).collect();
        Ok((data, media))
    })
    .map_err(|e| Error(e.1))?;
    let failed = |e: String| Error(format!("write {}: {e}", file.display()));
    let output = File::create_new(file).map_err(|e| failed(e.to_string()))?;
    let written = async {
        let mut zip = zip::ZipWriter::new(BufWriter::new(output));
        let pages = data.pages.len();
        let mut files = format::export_files(&data)?;
        files.extend(format::media_files(&media)?);
        package::write(&mut zip, &files).map_err(|e| Error(e.1))?;
        for draft in &media {
            let id = &draft.id;
            let key = protected::key_for(id, draft.audience.as_ref().unwrap_or(&Audience::Public));
            let bytes = media::read(store, &key).await.map_err(|e| Error(e.1))?;
            package::write_media(&mut zip, id, &bytes).map_err(|e| Error(e.1))?;
        }
        zip.finish().map_err(|e| failed(e.to_string()))?;
        Ok((pages, media.len()))
    }
    .await;
    if written.is_err() {
        // Never leave half a package that looks whole.
        let _ = std::fs::remove_file(file);
    }
    written
}
