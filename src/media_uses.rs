//! Which pages and shared items use each media file, answered from indexes.
//!
//! A live, scheduled or submitted version holds the list of its media, and MySQL indexes that
//! list by itself, so no write can leave a file out. A draft holds no list, because what it
//! references depends on the current definitions. Its row has one beside it in `media`, as of
//! `media_revision`. A server from before these columns raises only the revision in the draft,
//! which makes MySQL set `media_outdated`, and such a draft is listed again before any answer.
//! It may also change what a definition's fields hold, which leaves its drafts as they are, so
//! `media_definitions` has the fields that the lists were made with.
use std::collections::{BTreeSet, HashMap, HashSet};

use mysql::prelude::Queryable;
use serde::de::DeserializeOwned;

use crate::{
    ApiError, ComponentType, Field, FieldKind, Item, ItemType, Page, Result, SitePath, Template,
    db::{Locked, data_of, db_error, json, parse},
    definitions::{SchemaChange, load_by_id},
    items,
    media::{MediaId, referenced, referenced_values},
    store,
};

/// Stored versions: their table, the list of their media, and the page or item they are of.
type Versions = (&'static str, &'static str, &'static str);

const LIST: &str = "JSON_EXTRACT(data,'$.media[*].id')";
const SUBMITTED_LIST: &str = "JSON_EXTRACT(data,'$.content.media[*].id')";

/// A version has its own path, which the draft may have left.
const PAGES: [Versions; 6] = [
    ("pages", "media", "CONVERT(slug USING utf8mb4)"),
    ("snapshots", LIST, "JSON_EXTRACT(data,'$.page.slug')"),
    ("member_snapshots", LIST, "JSON_EXTRACT(data,'$.page.slug')"),
    ("full_versions", LIST, "JSON_EXTRACT(data,'$.page.slug')"),
    (
        "scheduled_publications",
        LIST,
        "JSON_EXTRACT(data,'$.page.slug')",
    ),
    // Decided reviews count too, unlike in `uses`.
    (
        "reviews",
        SUBMITTED_LIST,
        "JSON_EXTRACT(data,'$.content.page.slug')",
    ),
];

const ITEMS: [Versions; 3] = [
    ("items", "media", "JSON_EXTRACT(data,'$.name')"),
    ("item_snapshots", LIST, "JSON_EXTRACT(data,'$.item.name')"),
    (
        "item_reviews",
        SUBMITTED_LIST,
        "JSON_EXTRACT(data,'$.content.item.name')",
    ),
];

/// What the index on `list` holds, written as in the migrations, or MySQL does not use it. MySQL
/// refuses to store a row with more than some 148 IDs in such an index, so a version with more
/// than 100 is under `many`, which every search includes.
fn indexed(list: &str) -> String {
    format!("IF(JSON_LENGTH({list})>100,JSON_ARRAY('many'),{list})")
}

fn users(
    db: &mut Locked<'_>,
    versions: &[Versions],
    ids: &HashSet<&MediaId>,
) -> Result<BTreeSet<(MediaId, String)>> {
    list_outdated(db)?;
    let keys: Vec<&str> = ids.iter().map(|id| id.as_str()).chain(["many"]).collect();
    let keys = json(&keys)?;
    let mut users = BTreeSet::new();
    for (table, list, user) in versions {
        let rows: Vec<(String, String)> = db
            .exec(
                format!(
                    "SELECT {list},JSON_UNQUOTE({user}) FROM {table} WHERE JSON_OVERLAPS({},CAST(? AS JSON))",
                    indexed(list)
                ),
                (&keys,),
            )
            .map_err(db_error)?;
        for (media, user) in rows {
            let media: Vec<MediaId> = parse(&media)?;
            let used = media.into_iter().filter(|id| ids.contains(id));
            users.extend(used.map(|id| (id, user.clone())));
        }
    }
    Ok(users)
}

/// Which of `ids` a page uses in its draft, live version, scheduled version or latest review,
/// each with the path of that version.
pub(crate) fn pages(
    db: &mut Locked<'_>,
    ids: &HashSet<&MediaId>,
) -> Result<BTreeSet<(MediaId, SitePath)>> {
    users(db, &PAGES, ids)?
        .into_iter()
        .map(|(id, path)| Ok((id, path.parse().map_err(ApiError::bad)?)))
        .collect()
}

/// The names of the shared items whose draft, live version or latest review uses `id`.
pub(crate) fn items(db: &mut Locked<'_>, id: &MediaId) -> Result<BTreeSet<String>> {
    let users = users(db, &ITEMS, &HashSet::from([id]))?;
    Ok(users.into_iter().map(|(_, name)| name).collect())
}

/// The path and kind of each field that can reference a media file, group fields included.
/// Definitions with the same ones find the same media in any values.
pub(crate) fn media_fields(fields: &[Field]) -> BTreeSet<(Vec<&str>, FieldKind)> {
    let mut found = BTreeSet::new();
    for field in fields {
        if matches!(
            field.kind,
            FieldKind::Media | FieldKind::File | FieldKind::Url | FieldKind::Richtext
        ) {
            found.insert((vec![field.name.as_str()], field.kind));
        }
        for (mut path, kind) in media_fields(&field.fields) {
            path.insert(0, &field.name);
            found.insert((path, kind));
        }
    }
    found
}

/// The rows of `media_definitions` that `definitions` no longer match, as they should be.
/// Adds the missing ones, because no draft has a current list that was made with those.
fn differing<'a>(
    db: &mut Locked<'_>,
    definitions: impl Iterator<Item = SchemaChange<'a>>,
) -> Result<Vec<(String, String, String)>> {
    let rows: Vec<(String, String, String)> = db
        .query("SELECT kind,id,fields FROM media_definitions")
        .map_err(db_error)?;
    let recorded: HashMap<(String, String), String> = rows
        .into_iter()
        .map(|(kind, id, fields)| ((kind, id), fields))
        .collect();
    let (mut missing, mut differing) = (Vec::new(), Vec::new());
    for definition in definitions {
        let key = (definition.kind().table().into(), definition.id().into());
        let fields = json(&media_fields(definition.fields()))?;
        let rows = match recorded.get(&key) {
            Some(recorded) if *recorded == fields => continue,
            Some(_) => &mut differing,
            None => &mut missing,
        };
        rows.push((key.0, key.1, fields));
    }
    record(db, missing)?;
    Ok(differing)
}

fn record(db: &mut Locked<'_>, definitions: Vec<(String, String, String)>) -> Result<()> {
    db.exec_batch(
        "REPLACE INTO media_definitions(kind,id,fields) VALUES(?,?,?)",
        definitions,
    )
    .map_err(db_error)
}

/// Whether a list made with `definitions` is current. It is not after an older server changed
/// one of them, which it may also change back.
pub(crate) fn follow<'a>(
    db: &mut Locked<'_>,
    definitions: impl Iterator<Item = SchemaChange<'a>>,
) -> Result<bool> {
    Ok(differing(db, definitions)?.is_empty())
}

/// Lists the media of the drafts without a current list: all of them the first time and after
/// an older server changed the media fields of a definition, and else those that it saved.
pub(crate) fn list_outdated(db: &mut Locked<'_>) -> Result<()> {
    let templates = load_by_id::<Template>(db)?;
    let component_types = load_by_id::<ComponentType>(db)?;
    let types = load_by_id::<ItemType>(db)?;
    let definitions = (templates.values().map(SchemaChange::from))
        .chain(component_types.values().map(SchemaChange::from))
        .chain(types.values().map(SchemaChange::from));
    let differing = differing(db, definitions)?;
    let all = !differing.is_empty();
    let pages = to_list(db, "pages", all, |page: &Page| {
        let fields = templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        (page.revision, referenced(page, fields, &component_types))
    })?;
    for (id, revision, media) in pages {
        store::list_media(db, &id, Some(revision), &media)?;
    }
    let items = to_list(db, "items", all, |item: &Item| {
        let fields = types.get(&item.type_id).map_or(&[][..], |t| &t.fields);
        (item.revision, referenced_values(fields, &item.fields))
    })?;
    for (id, revision, media) in items {
        items::list_media(db, &id, Some(revision), &media)?;
    }
    // Last, so that a draft that cannot be read makes the next call start over.
    record(db, differing)
}

/// The ID, revision and media of each draft in `table` whose list is outdated or, with `all`,
/// differs from what `media` finds in it.
fn to_list<T: DeserializeOwned>(
    db: &mut Locked<'_>,
    table: &str,
    all: bool,
    media: impl Fn(&T) -> (i64, Vec<MediaId>),
) -> Result<Vec<(String, i64, BTreeSet<MediaId>)>> {
    let which = if all { "" } else { " WHERE media_outdated=1" };
    let data = data_of(table);
    let mut found = Vec::new();
    // Parses each row as it arrives, since all drafts together can outgrow memory.
    let rows = db
        .query_iter(format!(
            "SELECT id,{data},media,media_outdated FROM {table}{which}"
        ))
        .map_err(db_error)?;
    for row in rows {
        let (id, draft, list, outdated): (String, String, Option<String>, bool) =
            mysql::from_row(row.map_err(db_error)?);
        let (revision, media) = media(&parse(&draft)?);
        let media: BTreeSet<MediaId> = media.into_iter().collect();
        let listed: Option<BTreeSet<MediaId>> = list.map(|list| parse(&list)).transpose()?;
        if outdated || listed.as_ref() != Some(&media) {
            found.push((id, revision, media));
        }
    }
    Ok(found)
}
