//! Git-friendly export and import of component types, templates and item types as YAML files.
//! Content pages and shared items use the same format, but travel between installations in
//! zip packages instead.
//!
//! `pull` copies database changes into files and `push` copies file changes into the
//! database. Each compares three hashes per export path: the database, the files, and the
//! sync base, which records what both sides held after this database's last pull or push.
//! A side that differs from the base changed since then, deletions included, so neither
//! command reverts the other side's work or resurrects deleted items. When both sides
//! changed, the command stops; `--force` makes the target mirror the source instead.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt, fs,
    io::Write,
    path::Path,
};

use mysql::{Pool, prelude::Queryable};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::{
    ApiError, Audience, Component, ComponentType, ComponentTypeId, Fields, Item, ItemId, ItemType,
    ItemTypeId, Page, PageId, SitePath, Template, TemplateId,
    audience::ShownTo,
    db::{Locked, TransactionMode, transaction},
    db::{StoredData, json, load_data, parse},
    definitions::{
        DefinitionKind, Definitions, SchemaChange, check_accepted_types, delete_definition,
        validate_component_type, validate_item_type, validate_template,
    },
    items,
    media::{LibraryItem, MediaDraft},
    seo::Seo,
    trash, uses,
};

/// Version 2 renamed blocks to components, and components to component types.
const SCHEMA_VERSION: u32 = 2;
pub(crate) const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;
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

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<T> {
    schema_version: u32,
    kind: String,
    data: T,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PageDraft {
    id: PageId,
    title: String,
    slug: SitePath,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<SitePath>,
    template_id: TemplateId,
    components: Vec<ComponentDraft>,
    #[serde(default, skip_serializing_if = "Seo::is_empty")]
    seo: Seo,
    #[serde(default, skip_serializing_if = "Fields::is_empty")]
    fields: Fields,
    /// Always exported. Missing in packages from before audiences and in hand-written ones,
    /// where it means "leave it as it is"; see `merge`.
    // YAML would otherwise write groups with a tag instead of as in JSON.
    #[serde(
        with = "serde_yaml_ng::with::singleton_map_recursive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    audience: Option<Audience>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ComponentDraft {
    id: String,
    type_id: ComponentTypeId,
    region: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    fields: Fields,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
    /// Always exported, as null for everyone. Missing in packages from before component versions
    /// and in hand-written ones, where it means "leave it as it is"; see `settle_audiences`.
    #[serde(with = "said", default, skip_serializing_if = "Option::is_none")]
    shown_to: Option<Option<ShownTo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version_of: Option<String>,
}

/// A value that is null when it is there, so that a missing one differs.
mod said {
    use serde::{Deserializer, Serializer};
    // YAML would otherwise write groups with a tag instead of as in JSON.
    use serde_yaml_ng::with::singleton_map_recursive as plain;

    use super::ShownTo;

    pub(super) fn serialize<S: Serializer>(
        value: &Option<Option<ShownTo>>,
        output: S,
    ) -> Result<S::Ok, S::Error> {
        plain::serialize(&value.as_ref().and_then(Option::as_ref), output)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<Option<ShownTo>>, D::Error> {
        plain::deserialize(input).map(Some)
    }
}

impl From<&Page> for PageDraft {
    fn from(page: &Page) -> Self {
        Self {
            id: page.id.clone(),
            title: page.title.clone(),
            slug: page.slug.clone(),
            aliases: page.aliases.clone(),
            template_id: page.template_id.clone(),
            components: page
                .components
                .iter()
                .map(|b| ComponentDraft {
                    id: b.id.clone(),
                    type_id: b.type_id.clone(),
                    region: b.region.clone(),
                    parent: b.parent.clone(),
                    fields: b.fields.clone(),
                    hidden: b.hidden,
                    shown_to: Some(b.shown_to.clone()),
                    version_of: b.version_of.clone(),
                })
                .collect(),
            seo: page.seo.clone(),
            fields: page.fields.clone(),
            audience: Some(page.audience.clone()),
        }
    }
}

impl PageDraft {
    fn page(self, audience: Audience, revision: i64, published_revision: Option<i64>) -> Page {
        Page {
            id: self.id,
            title: self.title,
            slug: self.slug,
            aliases: self.aliases,
            template_id: self.template_id,
            components: self
                .components
                .into_iter()
                .map(|b| Component {
                    id: b.id,
                    type_id: b.type_id,
                    region: b.region,
                    parent: b.parent,
                    fields: b.fields,
                    hidden: b.hidden,
                    shown_to: b.shown_to.flatten(),
                    version_of: b.version_of,
                })
                .collect(),
            seo: self.seo,
            fields: self.fields,
            audience,
            revision,
            published_revision,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ItemDraft {
    id: ItemId,
    type_id: ItemTypeId,
    name: String,
    #[serde(default, skip_serializing_if = "Fields::is_empty")]
    fields: Fields,
}

impl From<&Item> for ItemDraft {
    fn from(item: &Item) -> Self {
        Self {
            id: item.id.clone(),
            type_id: item.type_id.clone(),
            name: item.name.clone(),
            fields: item.fields.clone(),
        }
    }
}

impl ItemDraft {
    fn item(self, revision: i64, published_revision: Option<i64>) -> Item {
        Item {
            id: self.id,
            type_id: self.type_id,
            name: self.name,
            fields: self.fields,
            revision,
            published_revision,
        }
    }
}

fn yaml<T: Serialize>(kind: &str, data: T) -> Result<Vec<u8>, Error> {
    serde_yaml_ng::to_string(&File {
        schema_version: SCHEMA_VERSION,
        kind: kind.into(),
        data,
    })
    .map(|s| s.into_bytes())
    .map_err(|e| Error(format!("could not serialize YAML: {e}")))
}

fn file_name(id: &str) -> String {
    if !id.is_empty()
        && id.len() <= 200
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        format!("{id}.yaml")
    } else {
        format!("id.{:x}.yaml", Sha256::digest(id.as_bytes()))
    }
}

/// One exported item: its group directory, id and YAML bytes.
pub(crate) type ExportFile<'a> = (&'static str, &'a str, Vec<u8>);

/// Encode items in the export layout, sorted by group and id. Shared by `pull` and packages.
pub(crate) fn export_files(data: &StoredData) -> Result<Vec<ExportFile<'_>>, Error> {
    let mut files = Vec::new();
    for item in &data.item_types {
        files.push(("item-types", item.id.as_str(), yaml("item_type", item)?));
    }
    for item in &data.items {
        files.push(item_file(item)?);
    }
    for item in &data.component_types {
        files.push((
            "component-types",
            item.id.as_str(),
            yaml("component_type", item)?,
        ));
    }
    for item in &data.templates {
        files.push(("templates", item.id.as_str(), yaml("template", item)?));
    }
    for item in &data.pages {
        files.push(page_file(item)?);
    }
    files.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    Ok(files)
}

/// The metadata of media files, as export files.
pub(crate) fn media_files(drafts: &[MediaDraft]) -> Result<Vec<ExportFile<'_>>, Error> {
    drafts
        .iter()
        .map(|draft| Ok(("media", draft.id.as_str(), yaml("media", draft)?)))
        .collect()
}

pub(crate) fn page_file(page: &Page) -> Result<ExportFile<'_>, Error> {
    let data = yaml("page", PageDraft::from(page))?;
    Ok(("pages", page.id.as_str(), data))
}

/// The file of a page that comes from another CMS. It says nothing about who sees a component,
/// so importing it again leaves what editors chose here.
pub(crate) fn converted_page_file(page: &Page) -> Result<ExportFile<'_>, Error> {
    let mut draft = PageDraft::from(page);
    for component in &mut draft.components {
        component.shown_to = None;
    }
    Ok(("pages", page.id.as_str(), yaml("page", draft)?))
}

pub(crate) fn item_file(item: &Item) -> Result<ExportFile<'_>, Error> {
    let data = yaml("item", ItemDraft::from(item))?;
    Ok(("items", item.id.as_str(), data))
}

/// The path of an exported item relative to the export root.
pub(crate) fn export_path(group: &str, id: &str) -> String {
    format!("{group}/{}", file_name(id))
}

/// Hashes keyed by export path, such as `templates/homepage.yaml`.
pub(crate) type Hashes = BTreeMap<String, String>;

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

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

/// Parse an export file and re-encode it, so formatting-only edits are not changes.
fn canonical(path: &str, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let (group, name) = path.split_once('/').unwrap_or_default();
    match group {
        "component-types" => yaml(
            "component_type",
            parse_item::<ComponentType>(path, name, bytes, "component_type")?,
        ),
        "item-types" => yaml(
            "item_type",
            parse_item::<ItemType>(path, name, bytes, "item_type")?,
        ),
        "templates" => yaml(
            "template",
            parse_item::<Template>(path, name, bytes, "template")?,
        ),
        _ => Err(Error(format!("unexpected file: {path}"))),
    }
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

fn is_canonical_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some(stem) = name.strip_suffix(".yaml") else {
        return false;
    };
    (!stem.is_empty()
        && stem.len() <= 200
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        || stem.strip_prefix("id.").is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// Parsed export items, ready to merge.
pub(crate) struct Items {
    item_types: Vec<ItemType>,
    component_types: Vec<ComponentType>,
    templates: Vec<Template>,
    /// Drafts of shared items.
    shared: Vec<ItemDraft>,
    drafts: Vec<PageDraft>,
    /// Media metadata, which only file imports take. `merge` leaves it to them.
    pub(crate) media: Vec<MediaDraft>,
    /// Definitions to delete, by group and id.
    deleted: Vec<(&'static str, String)>,
    /// Export paths added so far.
    seen: HashSet<String>,
}

/// A page that names no audience keeps the one it has, also in the trash. A new page starts with
/// that of the nearest page above it, as in the editor.
fn settle_audiences(
    tx: &mut Locked<'_>,
    drafts: &mut [PageDraft],
    stored: &[Page],
) -> crate::Result<()> {
    // Parents first, because a page may take its audience from one above it in the package.
    drafts.sort_by(|a, b| a.slug.as_str().cmp(b.slug.as_str()));
    let trashed = trash::restricted_pages(tx)?;
    let known: HashMap<&str, &Page> = trashed
        .iter()
        .chain(stored)
        .map(|page| (page.id.as_str(), page))
        .collect();
    let imported: HashSet<String> = drafts.iter().map(|draft| draft.id.to_string()).collect();
    let mut by_path: HashMap<String, Audience> = stored
        .iter()
        .filter(|page| !imported.contains(page.id.as_str()))
        .map(|page| (page.slug.to_string(), page.audience.clone()))
        .collect();
    for draft in drafts {
        let old = known.get(draft.id.as_str());
        for component in draft.components.iter_mut().filter(|c| c.shown_to.is_none()) {
            let old = old.and_then(|page| page.components.iter().find(|c| c.id == component.id));
            component.shown_to = Some(old.and_then(|c| c.shown_to.clone()));
            let version_of = component.version_of.take();
            component.version_of = version_of.or_else(|| old.and_then(|c| c.version_of.clone()));
        }
        let audience = draft
            .audience
            .take()
            .or_else(|| old.map(|page| page.audience.clone()))
            .unwrap_or_else(|| nearest_above(&by_path, draft.slug.as_str()));
        draft.audience = Some(audience.clone());
        by_path.insert(draft.slug.to_string(), audience);
    }
    Ok(())
}

fn nearest_above(by_path: &HashMap<String, Audience>, mut path: &str) -> Audience {
    while path != "/" {
        path = match path.rfind('/') {
            None | Some(0) => "/",
            Some(end) => &path[..end],
        };
        if let Some(audience) = by_path.get(path) {
            return audience.clone();
        }
    }
    Audience::Public
}

/// What one export path holds, for comparing a package with the database.
pub(crate) struct Entry {
    pub(crate) path: String,
    /// What people call it, such as `page /news`.
    pub(crate) label: String,
    pub(crate) hash: String,
}

impl Items {
    pub(crate) fn new() -> Self {
        Self {
            item_types: Vec::new(),
            component_types: Vec::new(),
            templates: Vec::new(),
            shared: Vec::new(),
            drafts: Vec::new(),
            media: Vec::new(),
            deleted: Vec::new(),
            seen: HashSet::new(),
        }
    }

    /// What the database holds.
    pub(crate) fn stored(data: StoredData, library: Vec<LibraryItem>) -> Self {
        Self {
            item_types: data.item_types,
            component_types: data.component_types,
            templates: data.templates,
            shared: data.items.iter().map(ItemDraft::from).collect(),
            drafts: data.pages.iter().map(PageDraft::from).collect(),
            media: library.iter().map(MediaDraft::from).collect(),
            ..Self::new()
        }
    }

    /// Fills in what the package does not say about who sees a page and its components. `stored`
    /// is every draft of the database.
    pub(crate) fn settle_audiences(
        &mut self,
        tx: &mut Locked<'_>,
        stored: &[Page],
    ) -> crate::Result<()> {
        settle_audiences(tx, &mut self.drafts, stored)
    }

    pub(crate) fn entries(&self) -> crate::Result<Vec<Entry>> {
        fn entry(
            group: &str,
            id: &str,
            label: String,
            data: &impl Serialize,
        ) -> crate::Result<Entry> {
            Ok(Entry {
                path: export_path(group, id),
                label,
                hash: digest(json(data)?.as_bytes()),
            })
        }
        let mut entries = Vec::new();
        for item in &self.item_types {
            let label = format!("item type {}", item.name);
            entries.push(entry("item-types", item.id(), label, item)?);
        }
        for item in &self.component_types {
            let label = format!("component type {}", item.name);
            entries.push(entry("component-types", item.id(), label, item)?);
        }
        for item in &self.templates {
            let label = format!("template {}", item.name);
            entries.push(entry("templates", item.id(), label, item)?);
        }
        for item in &self.media {
            let label = format!("media {}", item.filename);
            // As for pages below.
            let item = MediaDraft {
                audience: item.audience.clone().filter(|a| !a.is_public()),
                ..item.clone()
            };
            entries.push(entry("media", item.id(), label, &item)?);
        }
        for item in &self.shared {
            let label = format!("item {}", item.name);
            entries.push(entry("items", item.id(), label, item)?);
        }
        for page in &self.drafts {
            let label = format!("page {}", page.slug);
            // Without the usual audience, a page still has the hash that a server from before
            // audiences stored for it. The same goes for components that everyone sees.
            let mut components = page.components.clone();
            for component in &mut components {
                component.shown_to = component.shown_to.take().filter(Option::is_some);
            }
            let page = PageDraft {
                components,
                audience: page
                    .audience
                    .clone()
                    .filter(|audience| !audience.is_public()),
                ..page.clone()
            };
            entries.push(entry("pages", page.id(), label, &page)?);
        }
        Ok(entries)
    }

    /// Drops everything whose export path `keep` refuses.
    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        let keep = |group: &str, id: &str| keep(&export_path(group, id));
        self.item_types.retain(|x| keep("item-types", x.id()));
        self.component_types
            .retain(|x| keep("component-types", x.id()));
        self.templates.retain(|x| keep("templates", x.id()));
        self.media.retain(|x| keep("media", x.id()));
        self.shared.retain(|x| keep("items", x.id()));
        self.drafts.retain(|x| keep("pages", x.id()));
    }

    /// Every path and alias, with the ID of its page.
    pub(crate) fn page_paths(&self) -> impl Iterator<Item = (&str, &SitePath)> {
        self.drafts.iter().flat_map(|page| {
            std::iter::once(&page.slug)
                .chain(&page.aliases)
                .map(|path| (page.id(), path))
        })
    }
    /// Parse one file of the export layout, given as `group/filename`.
    pub(crate) fn add(&mut self, path: &str, bytes: &[u8]) -> Result<(), Error> {
        let (group, name) = path
            .split_once('/')
            .filter(|(_, name)| is_canonical_filename(Path::new(name)))
            .ok_or_else(|| Error(format!("unexpected file: {path}")))?;
        if !self.seen.insert(path.to_owned()) {
            return Err(Error(format!("duplicate file: {path}")));
        }
        match group {
            "component-types" => {
                self.component_types
                    .push(parse_item(path, name, bytes, "component_type")?);
            }
            "templates" => self
                .templates
                .push(parse_item(path, name, bytes, "template")?),
            "item-types" => self
                .item_types
                .push(parse_item(path, name, bytes, "item_type")?),
            "items" => self.shared.push(parse_item(path, name, bytes, "item")?),
            "pages" => self.drafts.push(parse_item(path, name, bytes, "page")?),
            "media" => self.media.push(parse_item(path, name, bytes, "media")?),
            _ => {
                check_version(path, bytes)?;
                return Err(Error(format!("unexpected file: {path}")));
            }
        }
        Ok(())
    }
    pub(crate) fn pages(&self) -> usize {
        self.drafts.len()
    }
}

/// How a merge treats definitions that already exist.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DefinitionPolicy {
    /// Overwrite them; Git exports are the source of truth for definitions.
    Replace,
    /// Keep them; content packages only add definitions the target lacks.
    AddMissing,
}

/// What a merge changed. Pages are listed by path.
#[derive(Default, Serialize)]
pub(crate) struct Merged {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub unchanged: Vec<String>,
    pub component_types_added: usize,
    pub templates_added: usize,
    pub item_types_added: usize,
    pub items_created: usize,
    pub items_updated: usize,
}

pub(crate) fn merge_items(
    tx: &mut Locked<'_>,
    items: Items,
    definitions: DefinitionPolicy,
) -> crate::Result<Merged> {
    merge(tx, items, definitions)
}

fn exists(tx: &mut Locked<'_>, table: &str, id: &str) -> crate::Result<bool> {
    tx.exec_first::<String, _, _>(format!("SELECT id FROM {table} WHERE id=?"), (id,))
        .map(|row| row.is_some())
        .map_err(crate::db::db_error)
}

fn merge(
    tx: &mut Locked<'_>,
    items: Items,
    definitions: DefinitionPolicy,
) -> crate::Result<Merged> {
    let Items {
        item_types,
        component_types,
        templates,
        shared,
        mut drafts,
        deleted,
        media: _,
        seen: _,
    } = items;
    let mut merged = Merged::default();
    // Fields and regions may accept any type written here, so check them once all are stored.
    let mut written = Vec::new();
    for item in &item_types {
        if definitions == DefinitionPolicy::AddMissing {
            if exists(tx, "item_types", item.id.as_str())? {
                continue;
            }
            merged.item_types_added += 1;
        }
        validate_item_type(item)?;
        tx.exec_drop(
            "INSERT INTO item_types(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
            (&item.id, json(item)?),
        )
        .map_err(crate::db::db_error)?;
        written.push(SchemaChange::from(item));
    }
    for item in &component_types {
        if definitions == DefinitionPolicy::AddMissing {
            if exists(tx, "component_types", item.id.as_str())? {
                continue;
            }
            merged.component_types_added += 1;
        }
        validate_component_type(item)?;
        tx.exec_drop(
            "INSERT INTO component_types(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
            (&item.id, json(item)?),
        )
        .map_err(crate::db::db_error)?;
        written.push(SchemaChange::from(item));
    }
    for item in &templates {
        if definitions == DefinitionPolicy::AddMissing {
            if exists(tx, "templates", item.id.as_str())? {
                continue;
            }
            merged.templates_added += 1;
        }
        validate_template(tx, item)?;
        tx.exec_drop(
            "INSERT INTO templates(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
            (&item.id, json(item)?),
        )
        .map_err(crate::db::db_error)?;
        written.push(SchemaChange::from(item));
    }
    for change in written {
        check_accepted_types(tx, change)?;
    }
    let old: Vec<Page> = crate::db::load_whole_table(tx, "pages")?;
    let old_by_id: HashMap<_, _> = old.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut desired: Vec<Page> = Vec::new();
    let mut slugs = HashSet::new();
    settle_audiences(tx, &mut drafts, &old)?;
    for draft in drafts {
        if !slugs.insert(draft.slug.clone()) {
            return Err(ApiError::bad(format!(
                "duplicate page paths in import: {}",
                draft.slug
            )));
        }
        let old = old_by_id.get(draft.id.as_str());
        let audience = draft.audience.clone().unwrap_or_default();
        let page = match old {
            Some(old) if PageDraft::from(*old) == draft => {
                merged.unchanged.push(draft.slug.to_string());
                (*old).clone()
            }
            Some(old) => {
                merged.updated.push(draft.slug.to_string());
                draft.page(audience, old.revision + 1, old.published_revision)
            }
            None => {
                merged.created.push(draft.slug.to_string());
                draft.page(audience, 1, None)
            }
        };
        desired.push(page);
    }
    let changed: Vec<Page> = desired
        .into_iter()
        .filter(|page| old_by_id.get(page.id.as_str()) != Some(&page))
        .collect();
    let mut changed_items = Vec::new();
    for draft in shared {
        let old: Option<String> = tx
            .exec_first("SELECT data FROM items WHERE id=?", (&draft.id,))
            .map_err(crate::db::db_error)?;
        match old.map(|raw| parse::<Item>(&raw)).transpose()? {
            Some(old) if ItemDraft::from(&old) == draft => {}
            Some(old) => {
                merged.items_updated += 1;
                changed_items.push(draft.item(old.revision + 1, old.published_revision));
            }
            None => {
                merged.items_created += 1;
                changed_items.push(draft.item(1, None));
            }
        }
    }
    check_drafts(tx, &changed_items, &changed)?;
    items::save_items(tx, &changed_items, &changed)?;
    crate::store::save_pages(tx, &changed, None)?;
    let kinds = [
        ("templates", DefinitionKind::Template),
        ("component-types", DefinitionKind::ComponentType),
        ("item-types", DefinitionKind::ItemType),
    ];
    // Definitions deleted together may accept each other, which must not keep any of them.
    for (group, kind) in kinds {
        for (_, id) in deleted.iter().filter(|(g, _)| *g == group) {
            tx.exec_drop(
                format!(
                    "UPDATE {} SET data=JSON_SET(data,'$.fields',JSON_ARRAY(),'$.regions',JSON_ARRAY()) WHERE id=?",
                    kind.table()
                ),
                (id,),
            )
            .map_err(crate::db::db_error)?;
        }
    }
    // Delete definitions last, once pages and templates have moved off them.
    for (group, kind) in kinds {
        for (_, id) in deleted.iter().filter(|(g, _)| *g == group) {
            delete_definition(tx, kind, id)?;
        }
    }
    let pages = crate::db::load_whole_table::<Page>(tx, "pages")?;
    let definitions = Definitions::load(tx, &pages)?;
    for page in &pages {
        definitions.validate(page)?;
    }
    items::validate_all(tx)?;
    uses::reindex_drafts(tx)?;
    for paths in [
        &mut merged.created,
        &mut merged.updated,
        &mut merged.unchanged,
    ] {
        paths.sort();
    }
    Ok(merged)
}

/// Reports everything wrong with drafts about to be saved, so that fixing a large import
/// does not take one run per page.
fn check_drafts(tx: &mut Locked<'_>, items: &[Item], pages: &[Page]) -> crate::Result<()> {
    let mut problems = items::problems(tx, items, pages)?;
    let mut definitions = Definitions::load(tx, pages)?;
    definitions.items.extend(
        items
            .iter()
            .map(|item| (item.id.to_string(), item.type_id.to_string())),
    );
    problems.extend(pages.iter().filter_map(|page| {
        let error = definitions.validate(page).err()?;
        Some(format!("page {}: {}", page.slug, error.1))
    }));
    match problems.as_slice() {
        [] => Ok(()),
        [one] => Err(ApiError::bad(one.as_str())),
        many => Err(ApiError::bad(format!(
            "{} pages and items do not fit their definitions:\n  {}",
            many.len(),
            first_lines(many)
        ))),
    }
}

/// Joins the first lines of a long list for an error message.
pub(crate) fn first_lines(lines: &[String]) -> String {
    const SHOWN: usize = 50;
    let mut text = lines[..lines.len().min(SHOWN)].join("\n  ");
    if lines.len() > SHOWN {
        text.push_str(&format!("\n  and {} more", lines.len() - SHOWN));
    }
    text
}

/// Rejects a file of another format by its version, before its other keys look wrong.
fn check_version(label: &str, bytes: &[u8]) -> Result<(), Error> {
    #[derive(Deserialize)]
    struct Version {
        schema_version: u32,
    }
    match serde_yaml_ng::from_slice(bytes) {
        Ok(Version { schema_version }) if schema_version != SCHEMA_VERSION => Err(Error(format!(
            "{label} uses export format {schema_version}, but this version reads format {SCHEMA_VERSION}; pull or download it again from an installation on this version"
        ))),
        _ => Ok(()),
    }
}

/// Whether `kept` has everything the file wrote. It may have more: optional keys the file left out.
fn holds(kept: &serde_yaml_ng::Value, written: &serde_yaml_ng::Value) -> bool {
    use serde_yaml_ng::Value::{Mapping, Sequence};
    match (kept, written) {
        (Mapping(kept), Mapping(written)) => written
            .iter()
            .all(|(key, value)| kept.get(key).is_some_and(|kept| holds(kept, value))),
        (Sequence(kept), Sequence(written)) => {
            kept.len() == written.len() && kept.iter().zip(written).all(|(k, w)| holds(k, w))
        }
        _ => kept == written,
    }
}

/// Parse one export file. `label` names it in errors; `name` is its filename, which must match the id.
fn parse_item<T: DeserializeOwned + Serialize + HasId>(
    label: &str,
    name: &str,
    bytes: &[u8],
    kind: &str,
) -> Result<T, Error> {
    check_version(label, bytes)?;
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_slice(bytes)
        .map_err(|e| Error(format!("malformed YAML: {label}: {e}")))?;
    let file: File<T> = serde_yaml_ng::from_value(value.clone())
        .map_err(|e| Error(format!("invalid file: {label}: {e}")))?;
    // Keep API models reusable while rejecting ignored or misspelled YAML keys,
    // including keys inside fields and regions.
    let kept =
        serde_yaml_ng::to_value(&file).map_err(|e| Error(format!("invalid file: {label}: {e}")))?;
    if !holds(&kept, &value) {
        return Err(Error(format!("unknown fields or invalid types: {label}")));
    }
    if file.kind != kind {
        return Err(Error(format!("wrong kind: {label}")));
    }
    if name != file_name(file.data.id()) {
        return Err(Error(format!("filename does not match id: {label}")));
    }
    Ok(file.data)
}

trait HasId {
    fn id(&self) -> &str;
}
impl HasId for ComponentType {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for Template {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for ItemType {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for ItemDraft {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for MediaDraft {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for PageDraft {
    fn id(&self) -> &str {
        self.id.as_str()
    }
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
    fn filenames_are_stable_and_safe() {
        assert_eq!(file_name("homepage"), "homepage.yaml");
        assert_eq!(file_name("../ café").len(), 72);
        assert!(!file_name("../ café").contains('/'));
        assert_ne!(file_name("a/b"), file_name("a_b"));
        assert!(file_name(&"é".repeat(255)).len() < 255);
    }

    #[test]
    fn canonical_filename_shape_is_exact() {
        let hashed = file_name("not/a/direct/id");
        assert!(is_canonical_filename(Path::new("home.yaml")));
        assert!(is_canonical_filename(Path::new(&hashed)));
        assert!(!is_canonical_filename(Path::new("notes.txt")));
        assert!(!is_canonical_filename(Path::new("not canonical.yaml")));
        assert!(!is_canonical_filename(Path::new(
            "id.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.yaml"
        )));
    }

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

    #[test]
    fn deterministic_page_yaml() {
        let draft = PageDraft {
            id: "p".parse().unwrap(),
            title: "T".into(),
            slug: "/".parse().unwrap(),
            aliases: vec!["/welcome".parse().unwrap()],
            template_id: "t".parse().unwrap(),
            components: vec![ComponentDraft {
                id: "b".into(),
                type_id: "c".parse().unwrap(),
                region: "r".into(),
                parent: None,
                fields: BTreeMap::from([("z".into(), "1".into()), ("a".into(), "2".into())]),
                hidden: false,
                shown_to: Some(None),
                version_of: None,
            }],
            seo: Seo::default(),
            fields: BTreeMap::new(),
            audience: Some(Audience::Public),
        };
        let text = String::from_utf8(yaml("page", &draft).unwrap()).unwrap();
        assert!(text.find("a: '2'").unwrap() < text.find("z: '1'").unwrap());
        assert!(!text.contains("revision"));
        let parsed: File<PageDraft> = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(yaml("page", parsed.data).unwrap(), text.as_bytes());
    }
    #[test]
    fn rejects_unknown_yaml_fields() {
        let bad = b"schema_version: 2\nkind: page\ndata: {id: p, title: T, slug: /, template_id: t, components: [], extra: true}\n";
        assert!(serde_yaml_ng::from_slice::<File<PageDraft>>(bad).is_err());
    }

    #[test]
    fn rejects_unknown_nested_fields_wrong_filenames_and_versions() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("templates")).unwrap();
        let path = dir.path().join("templates/t.yaml");
        let good = "schema_version: 2\nkind: template\ndata:\n  id: t\n  name: T\n  description: ''\n  regions: [{name: main, allowed_component_types: [], max_components: 2}]\n";
        fs::write(&path, good).unwrap();
        assert!(canonical("templates/t.yaml", good.as_bytes()).is_ok());
        for bad in [
            good.replace("max_components: 2", "max_components: 2, typo: true"),
            good.replace("schema_version: 2", "schema_version: 7"),
            good.replace("id: t", "id: other"),
        ] {
            assert!(canonical("templates/t.yaml", bad.as_bytes()).is_err());
        }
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
