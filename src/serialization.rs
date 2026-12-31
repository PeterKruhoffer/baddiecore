//! Git-friendly export and import of component types, templates and item types as YAML files.
//! Content pages and shared items use the same format, but travel between installations in
//! zip packages instead. `format` reads and writes the files, and `merge` writes them into
//! the database.
//!
//! `pull` copies database changes into files and `push` copies file changes into the
//! database. Each compares three hashes per export path: the database, the files, and the
//! sync base, which records what both sides held after this database's last pull or push.
//! A side that differs from the base changed since then, deletions included, so neither
//! command reverts the other side's work or resurrects deleted items. When both sides
//! changed, the command stops; `--force` makes the target mirror the source instead.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::Write,
    path::Path,
};

use mysql::{Pool, prelude::Queryable};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::{
    ApiError,
    db::{Locked, StoredData, TransactionMode, load_data, transaction},
};

pub(crate) mod format;
pub(crate) mod merge;
mod nesting;

use format::{
    File, Items, MAX_FILE_SIZE, canonical, check_version, digest, export_files, export_path,
    is_canonical_filename, yaml,
};
use merge::{DefinitionPolicy, merge};

/// Marks a directory as an export that has history with this database.
const MANIFEST: &str = "baddiecore.yaml";
/// The groups `pull` and `push` sync. Pages and items are never synced through Git.
const GROUPS: [&str; 3] = ["component-types", "item-types", "templates"];

#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        ApiError::bad(e.0)
    }
}

/// Which side changed an export path since the last sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Database,
    Files,
    Both,
}

/// An export path that differs between the database and the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub side: Side,
    /// `added`, `modified` or `deleted`: what happened on the changed side, or for applied
    /// changes, what happened to the target.
    pub action: &'static str,
}

/// The outcome of a pull or push.
#[derive(Debug, Default)]
pub struct Sync {
    /// Changes copied to the target.
    pub applied: Vec<Change>,
    /// Changes on the target side, left for the opposite command.
    pub pending: Vec<Change>,
}

/// Hashes keyed by export path, such as `templates/homepage.yaml`.
pub(crate) type Hashes = BTreeMap<String, String>;

/// Database items by export path: group, id and canonical YAML.
type DatabaseItems = BTreeMap<String, (&'static str, String, Vec<u8>)>;

fn database_items(data: &StoredData) -> Result<DatabaseItems, Error> {
    Ok(export_files(data)?
        .into_iter()
        .map(|(group, id, bytes)| (export_path(group, id), (group, id.to_owned(), bytes)))
        .collect())
}

/// Classify every path that differs between the database and the files.
pub(crate) fn compare(db: &Hashes, files: &Hashes, base: &Hashes) -> Vec<Change> {
    let paths: BTreeSet<&String> = db.keys().chain(files.keys()).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let (d, f, b) = (db.get(path), files.get(path), base.get(path));
            let (side, action) = if d == f {
                return None;
            } else if f == b {
                (Side::Database, action(b, d))
            } else if d == b {
                (Side::Files, action(b, f))
            } else {
                (Side::Both, "changed")
            };
            Some(Change {
                path: path.clone(),
                side,
                action,
            })
        })
        .collect()
}

fn action(before: Option<&String>, after: Option<&String>) -> &'static str {
    match (before, after) {
        (_, None) => "deleted",
        (None, _) => "added",
        _ => "modified",
    }
}

/// Split changes into those copied to the target and those left pending.
fn plan(
    changes: Vec<Change>,
    source: Side,
    force: bool,
    target: &Hashes,
    incoming: &Hashes,
) -> Result<Sync, Error> {
    let conflicts: Vec<&str> = changes
        .iter()
        .filter(|c| c.side == Side::Both)
        .map(|c| c.path.as_str())
        .collect();
    if !conflicts.is_empty() && !force {
        return Err(Error(format!(
            "changed in both the database and the files since the last sync:\n  {}\n\
             Use pull --force to keep the database versions, or push --force to keep the files.",
            conflicts.join("\n  ")
        )));
    }
    let mut sync = Sync::default();
    for mut change in changes {
        if force || change.side == source {
            change.action = action(target.get(&change.path), incoming.get(&change.path));
            sync.applied.push(change);
        } else {
            sync.pending.push(change);
        }
    }
    Ok(sync)
}

/// Apply a plan's outcome to a side's hashes.
fn after(hashes: &Hashes, applied: &[Change], source: &Hashes) -> Hashes {
    let mut result = hashes.clone();
    for change in applied {
        match source.get(&change.path) {
            Some(hash) => result.insert(change.path.clone(), hash.clone()),
            None => result.remove(&change.path),
        };
    }
    result
}

fn load_base(tx: &mut Locked<'_>) -> crate::Result<Hashes> {
    let rows: Vec<(String, String)> = tx
        .query("SELECT path,hash FROM sync_base")
        .map_err(crate::db::db_error)?;
    Ok(rows
        .into_iter()
        .filter(|(path, _)| {
            path.split_once('/')
                .is_some_and(|(group, _)| GROUPS.contains(&group))
        })
        .collect())
}

/// Record every path where both sides now agree. Paths that still differ keep their base.
fn save_base(tx: &mut Locked<'_>, db: &Hashes, files: &Hashes, base: &Hashes) -> crate::Result<()> {
    let paths: BTreeSet<&String> = db.keys().chain(files.keys()).chain(base.keys()).collect();
    for path in paths {
        let hash = db.get(path);
        if hash != files.get(path) || hash == base.get(path) {
            continue;
        }
        match hash {
            Some(hash) => tx.exec_drop(
                "INSERT INTO sync_base(path,hash) VALUES(?,?) ON DUPLICATE KEY UPDATE hash=VALUES(hash)",
                (path, hash),
            ),
            None => tx.exec_drop("DELETE FROM sync_base WHERE path=?", (path,)),
        }
        .map_err(crate::db::db_error)?;
    }
    Ok(())
}

/// Treat freshly seeded items as already synced, so a repository that deleted or changed
/// them updates a new installation instead of having its starter items exported back.
pub(crate) fn record_base(tx: &mut Locked<'_>, seeded: &StoredData) -> crate::Result<()> {
    for (group, id, bytes) in export_files(seeded)? {
        tx.exec_drop(
            "INSERT INTO sync_base(path,hash) VALUES(?,?)",
            (export_path(group, id), digest(&bytes)),
        )
        .map_err(crate::db::db_error)?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {}

/// Whether the directory holds a manifest, validating it if so.
fn has_manifest(directory: &Path) -> Result<bool, Error> {
    let path = directory.join(MANIFEST);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_error("inspect", &path, e)),
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(Error(format!(
                "unexpected or unsafe file: {}",
                path.display()
            )));
        }
        Ok(_) => {}
    }
    let bytes = fs::read(&path).map_err(|e| io_error("read", &path, e))?;
    check_version(&path.display().to_string(), &bytes)?;
    let file: File<Manifest> = serde_yaml_ng::from_slice(&bytes)
        .map_err(|e| Error(format!("invalid manifest: {}: {e}", path.display())))?;
    if file.kind != "export" {
        return Err(Error(format!("wrong kind: {}", path.display())));
    }
    Ok(true)
}

/// Raw bytes of the canonical export files in `groups`, by export path. Unrelated files are
/// skipped, or rejected when `strict`.
fn read_files(
    directory: &Path,
    groups: &[&str],
    strict: bool,
) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    let mut files = BTreeMap::new();
    for group in groups {
        let dir = directory.join(group);
        if fs::symlink_metadata(&dir).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            continue;
        }
        reject_unsafe_directory(&dir)?;
        let entries = fs::read_dir(&dir).map_err(|e| io_error("read directory", &dir, e))?;
        for entry in entries {
            let path = entry
                .map_err(|e| io_error("read directory entry", &dir, e))?
                .path();
            let meta = fs::symlink_metadata(&path).map_err(|e| io_error("inspect", &path, e))?;
            let canonical = is_canonical_filename(&path);
            if meta.file_type().is_symlink() || !meta.is_file() || (strict && !canonical) {
                return Err(Error(format!(
                    "unexpected or unsafe file: {}",
                    path.display()
                )));
            }
            if !canonical {
                continue;
            }
            if meta.len() > MAX_FILE_SIZE {
                return Err(Error(format!("file too large: {}", path.display())));
            }
            let name = path
                .file_name()
                .and_then(|x| x.to_str())
                .unwrap_or_default();
            let bytes = fs::read(&path).map_err(|e| io_error("read", &path, e))?;
            files.insert(format!("{group}/{name}"), bytes);
        }
    }
    Ok(files)
}

/// Write and remove export files. Writes are staged first; each replacement is atomic, but
/// the directory as a whole is not.
fn write_files(directory: &Path, writes: &[(&str, &[u8])], removals: &[&str]) -> Result<(), Error> {
    let mut staged = Vec::with_capacity(writes.len());
    for (relative, bytes) in writes {
        let path = directory.join(relative);
        let parent = path.parent().expect("output has parent");
        ensure_directory(parent)?;
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink() || !m.is_file()) {
            return Err(Error(format!("refusing unsafe output: {}", path.display())));
        }
        let mut temp = NamedTempFile::new_in(parent)
            .map_err(|e| io_error("create temporary output", &path, e))?;
        temp.write_all(bytes)
            .map_err(|e| io_error("write temporary output", &path, e))?;
        temp.as_file()
            .sync_all()
            .map_err(|e| io_error("sync temporary output", &path, e))?;
        // Close each file before staging the next; large exports must not exhaust FDs.
        staged.push((temp.into_temp_path(), path));
    }
    for (temp, path) in staged {
        temp.persist(&path)
            .map_err(|e| io_error("replace", &path, e.error))?;
    }
    for relative in removals {
        let path = directory.join(relative);
        fs::remove_file(&path).map_err(|e| io_error("remove", &path, e))?;
    }
    Ok(())
}

/// List what differs between the database and an export directory, without changing either.
pub fn status(db: &Pool, directory: &Path) -> Result<Vec<Change>, Error> {
    let known = has_manifest(directory)?;
    let files = file_hashes(&read_files(directory, &GROUPS, false)?);
    transaction(db, TransactionMode::Rollback, |tx| {
        let db_hashes = database_hashes(&database_items(&load_data(tx, false)?)?);
        let base = if known { load_base(tx)? } else { Hashes::new() };
        Ok(compare(&db_hashes, &files, &base))
    })
    .map_err(api_error)
}

fn database_hashes(items: &DatabaseItems) -> Hashes {
    items
        .iter()
        .map(|(path, (_, _, bytes))| (path.clone(), digest(bytes)))
        .collect()
}

/// Hash files leniently: malformed files still count as changes.
fn file_hashes(files: &BTreeMap<String, Vec<u8>>) -> Hashes {
    files
        .iter()
        .map(|(path, bytes)| {
            let hash = canonical(path, bytes).map_or_else(|_| digest(bytes), |c| digest(&c));
            (path.clone(), hash)
        })
        .collect()
}

/// Copy database changes since the last sync into the files. Changes made only in the files
/// are left for `push`; `force` makes the files mirror the database.
pub fn pull(db: &Pool, directory: &Path, force: bool) -> Result<Sync, Error> {
    ensure_directory(directory)?;
    let known = has_manifest(directory)?;
    let files = file_hashes(&read_files(directory, &GROUPS, false)?);
    transaction(db, TransactionMode::Commit, |tx| {
        // A directory without a manifest shares no history with this database.
        if !known {
            // Rows under import/ belong to package imports; see import.
            tx.query_drop("DELETE FROM sync_base WHERE path NOT LIKE 'import/%'")
                .map_err(crate::db::db_error)?;
        }
        let items = database_items(&load_data(tx, false)?)?;
        let db_hashes = database_hashes(&items);
        let base = load_base(tx)?;
        let sync = plan(
            compare(&db_hashes, &files, &base),
            Side::Database,
            force,
            &files,
            &db_hashes,
        )?;
        let mut writes = Vec::new();
        let mut removals = Vec::new();
        for change in &sync.applied {
            match items.get(&change.path) {
                Some((_, _, bytes)) => writes.push((change.path.as_str(), bytes.as_slice())),
                None => removals.push(change.path.as_str()),
            }
        }
        write_files(directory, &writes, &removals)?;
        save_base(
            tx,
            &db_hashes,
            &after(&files, &sync.applied, &db_hashes),
            &base,
        )?;
        if !known {
            let manifest = yaml("export", Manifest {})?;
            write_files(directory, &[(MANIFEST, &manifest)], &[])?;
        }
        Ok(sync)
    })
    .map_err(api_error)
}

/// Copy file changes since the last sync into the database, including deletions. Changes
/// made only in the database are left for `pull`; `force` makes the database mirror the
/// files. Nothing is published. Any failure rolls back the whole push.
pub fn push(db: &Pool, directory: &Path, force: bool, dry_run: bool) -> Result<Sync, Error> {
    reject_unsafe_directory(directory)?;
    if !has_manifest(directory)? {
        return Err(Error(format!(
            "{} is not an export yet; run pull first",
            directory.display()
        )));
    }
    let files = read_files(directory, &GROUPS, true)?;
    let mut file_hashes = Hashes::new();
    for (path, bytes) in &files {
        file_hashes.insert(path.clone(), digest(&canonical(path, bytes)?));
    }
    let mode = if dry_run {
        TransactionMode::Rollback
    } else {
        TransactionMode::Commit
    };
    transaction(db, mode, |tx| {
        let items = database_items(&load_data(tx, false)?)?;
        let db_hashes = database_hashes(&items);
        let base = load_base(tx)?;
        let sync = plan(
            compare(&db_hashes, &file_hashes, &base),
            Side::Files,
            force,
            &db_hashes,
            &file_hashes,
        )?;
        let mut changes = Items::new();
        for change in &sync.applied {
            match files.get(&change.path) {
                Some(bytes) => changes.add(&change.path, bytes)?,
                None => {
                    let (group, id, _) = &items[&change.path];
                    changes.deleted.push((group, id.clone()));
                }
            }
        }
        merge(tx, changes, DefinitionPolicy::Replace)?;
        save_base(
            tx,
            &after(&db_hashes, &sync.applied, &file_hashes),
            &file_hashes,
            &base,
        )?;
        Ok(sync)
    })
    .map_err(api_error)
}

fn ensure_directory(path: &Path) -> Result<(), Error> {
    reject_symlink_ancestors(path)?;
    if fs::symlink_metadata(path).is_ok() {
        reject_unsafe_directory(path)
    } else {
        fs::create_dir_all(path).map_err(|e| io_error("create directory", path, e))
    }
}
fn reject_unsafe_directory(path: &Path) -> Result<(), Error> {
    reject_symlink_ancestors(path)?;
    let meta = fs::symlink_metadata(path).map_err(|e| io_error("inspect", path, e))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        Err(Error(format!("not a safe directory: {}", path.display())))
    } else {
        Ok(())
    }
}
fn reject_symlink_ancestors(path: &Path) -> Result<(), Error> {
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(Error(format!("refusing symlink: {}", ancestor.display())));
        }
    }
    Ok(())
}
fn io_error(operation: &str, path: &Path, error: std::io::Error) -> Error {
    Error(format!("{operation} {}: {error}", path.display()))
}
fn api_error(e: ApiError) -> Error {
    Error(e.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_uses_the_base_to_tell_which_side_changed() {
        let h = |pairs: &[(&str, &str)]| -> Hashes {
            pairs
                .iter()
                .map(|(p, v)| (p.to_string(), v.to_string()))
                .collect()
        };
        let base = h(&[
            ("same", "1"),
            ("db-edit", "1"),
            ("db-del", "1"),
            ("file-edit", "1"),
            ("file-del", "1"),
            ("both", "1"),
            ("both-del", "1"),
        ]);
        let db = h(&[
            ("same", "1"),
            ("db-edit", "2"),
            ("db-new", "1"),
            ("file-edit", "1"),
            ("file-del", "1"),
            ("both", "2"),
            ("both-del", "2"),
            ("untracked", "1"),
        ]);
        let files = h(&[
            ("same", "1"),
            ("db-edit", "1"),
            ("db-del", "1"),
            ("file-edit", "2"),
            ("file-new", "1"),
            ("both", "3"),
            ("untracked", "2"),
        ]);
        let changes: Vec<(String, Side, &str)> = compare(&db, &files, &base)
            .into_iter()
            .map(|c| (c.path, c.side, c.action))
            .collect();
        let expected = [
            ("both", Side::Both, "changed"),
            ("both-del", Side::Both, "changed"),
            ("db-del", Side::Database, "deleted"),
            ("db-edit", Side::Database, "modified"),
            ("db-new", Side::Database, "added"),
            ("file-del", Side::Files, "deleted"),
            ("file-edit", Side::Files, "modified"),
            ("file-new", Side::Files, "added"),
            // Without a base, differing content on both sides cannot be ordered.
            ("untracked", Side::Both, "changed"),
        ];
        assert_eq!(
            changes,
            expected
                .iter()
                .map(|(p, s, a)| (p.to_string(), *s, *a))
                .collect::<Vec<_>>()
        );
        assert!(
            plan(
                compare(&db, &files, &base),
                Side::Database,
                false,
                &files,
                &db
            )
            .is_err()
        );
        let sync = plan(compare(&db, &files, &base), Side::Files, true, &db, &files).unwrap();
        assert_eq!(sync.applied.len(), 9);
        // Applied actions describe the target: the database gains file-new and loses db-new.
        let action = |p: &str| sync.applied.iter().find(|c| c.path == p).unwrap().action;
        assert_eq!((action("file-new"), action("db-new")), ("added", "deleted"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_files_and_directory_ancestors() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        symlink(target.path(), dir.path().join("linked")).unwrap();
        assert!(ensure_directory(&dir.path().join("linked/nested")).is_err());
        fs::create_dir(dir.path().join("templates")).unwrap();
        fs::write(target.path().join("home.yaml"), "unchanged").unwrap();
        symlink(
            target.path().join("home.yaml"),
            dir.path().join("templates/home.yaml"),
        )
        .unwrap();
        assert!(read_files(dir.path(), &["templates"], false).is_err());
        assert_eq!(
            fs::read_to_string(target.path().join("home.yaml")).unwrap(),
            "unchanged"
        );
    }
}
