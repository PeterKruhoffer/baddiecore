//! Shared items: typed content outside pages, such as a teacher or site footer.
//! Pages store only an item's ID, and every read resolves it to the item's live
//! version, so publishing an item changes each page that uses it at once.
//! This is the only module that writes `items` and `item_snapshots` rows.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, Field, Fields, Item, ItemId, ItemType, ItemTypeId, Page, Result, cache,
    db::{Locked, db_error, json, load_one, load_whole_table, parse},
    definitions::{SchemaChange, load_by_id},
    fields::visit_values,
    item_admin::ItemReview,
    media, media_uses,
    pages::linked_in,
    uses::{self, Source, State},
    validation::Definitions,
};

/// One version of an item as published or submitted, with the type and media
/// it had then, so later type changes never alter how it reads.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ItemContent {
    pub item: Item,
    pub item_type: ItemType,
    /// Sorted by ID.
    pub media: Vec<media::Media>,
}

/// An item in a content response: its live version, or its draft in the editing preview.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PublishedItem {
    /// Set only in previews, when this version is not live yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unpublished: bool,
    pub id: ItemId,
    pub type_id: ItemTypeId,
    pub name: String,
    pub fields: Fields,
    pub revision: i64,
    /// The definitions of `fields` when the item was published.
    pub definitions: Vec<Field>,
    pub media: Vec<media::Media>,
}

impl From<ItemContent> for PublishedItem {
    fn from(content: ItemContent) -> Self {
        Self {
            // `put_live` sets both revisions equal, so a live version is never marked.
            unpublished: content.item.published_revision != Some(content.item.revision),
            id: content.item.id,
            type_id: content.item.type_id,
            name: content.item.name,
            fields: content.item.fields,
            revision: content.item.revision,
            definitions: content.item_type.fields,
            media: content.media,
        }
    }
}

pub(crate) fn require_item(db: &mut impl Queryable, id: &ItemId) -> Result<Item> {
    load_one(db, "items", id.as_str())
}

pub(crate) fn require_type(db: &mut impl Queryable, id: &ItemTypeId) -> Result<ItemType> {
    load_one(db, "item_types", id.as_str())
}

/// Validates `items` against their stored types, then inserts or updates each
/// draft. Items saved together may reference each other, and `pages`, which the
/// caller saves next in the same transaction. Rejects a changed type.
pub(crate) fn save_items(db: &mut Locked<'_>, items: &[Item], pages: &[Page]) -> Result<()> {
    let (types, definitions) = load_definitions(db, items, pages)?;
    for item in items {
        definitions.validate_item(item, &types[&item.type_id])?;
        let stored: Option<String> = db
            .exec_first("SELECT type_id FROM items WHERE id=?", (&item.id,))
            .map_err(db_error)?;
        let statement = match stored {
            Some(kind) if item.type_id != kind.as_str() => {
                return Err(ApiError::bad(format!(
                    "{} is of item type {kind}, and an item cannot change type",
                    item.name
                )));
            }
            Some(_) => "UPDATE items SET data=?,type_id=? WHERE id=?",
            None => "INSERT INTO items(data,type_id,id) VALUES(?,?,?)",
        };
        db.exec_drop(statement, (json(item)?, &item.type_id, &item.id))
            .map_err(db_error)?;
    }
    let follows = media_uses::follow(db, types.values().map(SchemaChange::from))?;
    // Every row exists now, so references between the items satisfy the foreign key.
    for item in items {
        let kind = &types[&item.type_id];
        replace_uses(db, State::Draft, item, kind)?;
        let media = media::referenced_values(&kind.fields, &item.fields);
        let revision = follows.then_some(item.revision);
        list_media(db, item.id.as_str(), revision, &media.into_iter().collect())?;
    }
    Ok(())
}

/// Records which media the stored draft uses at `revision`; see `media_uses`. Without one, the
/// draft is listed again before anyone asks.
pub(crate) fn list_media(
    db: &mut Locked<'_>,
    id: &str,
    revision: Option<i64>,
    media: &BTreeSet<media::MediaId>,
) -> Result<()> {
    db.exec_drop(
        "UPDATE items SET media=?,media_revision=? WHERE id=?",
        (json(media)?, revision, id),
    )
    .map_err(db_error)
}

/// What is wrong with each of `items`, which are about to be saved with `pages`.
pub(crate) fn problems(
    db: &mut impl Queryable,
    items: &[Item],
    pages: &[Page],
) -> Result<Vec<String>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let (types, definitions) = load_definitions(db, items, pages)?;
    Ok(items
        .iter()
        .filter_map(|item| {
            let error = definitions
                .validate_item(item, &types[&item.type_id])
                .err()?;
            Some(format!("item {}: {}", item.name, error.1))
        })
        .collect())
}

/// The types of `items`, and what validating them needs when `pages` are saved with them.
fn load_definitions(
    db: &mut impl Queryable,
    items: &[Item],
    pages: &[Page],
) -> Result<(HashMap<ItemTypeId, ItemType>, Definitions)> {
    let mut types = HashMap::new();
    for item in items {
        if !types.contains_key(&item.type_id) {
            let kind = require_type(db, &item.type_id).map_err(|error| match error.0 {
                axum::http::StatusCode::NOT_FOUND => {
                    ApiError::bad(format!("unknown item type {}", item.type_id))
                }
                _ => error,
            })?;
            types.insert(item.type_id.clone(), kind);
        }
    }
    let mut definitions = Definitions::load_for_items(db, items, &types)?;
    definitions
        .pages
        .extend(pages.iter().map(|page| page.id.to_string()));
    Ok((types, definitions))
}

/// Checks every stored draft against its type, after definitions changed.
pub(crate) fn validate_all(db: &mut impl Queryable) -> Result<()> {
    let items: Vec<Item> = load_whole_table(db, "items")?;
    let types = load_by_id::<ItemType>(db)?;
    let definitions = Definitions::load_for_items(db, &items, &types)?;
    for item in &items {
        // A foreign key keeps the type of every stored item.
        let kind = types.get(&item.type_id).ok_or_else(ApiError::not_found)?;
        definitions
            .validate_item(item, kind)
            .map_err(|e| ApiError(e.0, format!("item {}: {}", item.name, e.1)))?;
    }
    Ok(())
}

fn replace_uses(db: &mut Locked<'_>, state: State, item: &Item, kind: &ItemType) -> Result<()> {
    let mut found = BTreeSet::new();
    uses::collect(&kind.fields, &item.fields, &mut found);
    uses::replace(db, Source::Item(&item.id), state, &found)
}

/// The version that publishing `item` now would put live.
pub(crate) fn current_content(db: &mut impl Queryable, item: Item) -> Result<ItemContent> {
    let kind = require_type(db, &item.type_id)?;
    let types = HashMap::from([(kind.id.clone(), kind.clone())]);
    let definitions = Definitions::load_for_items(db, std::slice::from_ref(&item), &types)?;
    definitions.validate_item(&item, &kind)?;
    let mut media: Vec<media::Media> = definitions.media.into_values().collect();
    media.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(ItemContent {
        item,
        item_type: kind,
        media,
    })
}

/// Makes `content` the item's live version and returns the current draft.
pub(crate) fn put_live(db: &mut Locked<'_>, content: &mut ItemContent) -> Result<Item> {
    let revision = Some(content.item.revision);
    content.item.published_revision = revision;
    db.exec_drop(
        "INSERT INTO item_snapshots(item_id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
        (&content.item.id, json(content)?),
    )
    .map_err(db_error)?;
    cache::clear(db)?;
    replace_uses(db, State::Live, &content.item, &content.item_type)?;
    mark_published(db, &content.item.id, revision)
}

/// Takes the item off every page and returns its unchanged draft.
pub(crate) fn take_down(db: &mut Locked<'_>, id: &ItemId) -> Result<Item> {
    db.exec_drop("DELETE FROM item_snapshots WHERE item_id=?", (id,))
        .map_err(db_error)?;
    cache::clear(db)?;
    uses::clear(db, Source::Item(id), State::Live)?;
    mark_published(db, id, None)
}

fn mark_published(db: &mut Locked<'_>, id: &ItemId, revision: Option<i64>) -> Result<Item> {
    let mut draft = require_item(db, id)?;
    draft.published_revision = revision;
    db.exec_drop("UPDATE items SET data=? WHERE id=?", (json(&draft)?, id))
        .map_err(db_error)?;
    Ok(draft)
}

/// Deletes an item that nothing uses, with its live version and review, and returns its draft.
pub(crate) fn delete(db: &mut Locked<'_>, id: &ItemId) -> Result<Item> {
    let item = require_item(db, id)?;
    let users = uses::users(db, id)?;
    if !users.is_empty() {
        return Err(ApiError::conflict(format!(
            "item is still used by {}",
            users.join(", ")
        )));
    }
    uses::clear_all(db, Source::Item(id))?;
    db.exec_drop("DELETE FROM items WHERE id=?", (id,))
        .map_err(db_error)?;
    cache::clear(db)?;
    Ok(item)
}

/// Which version of each item a reader sees.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum View {
    Live,
    /// Current drafts, for the editing preview only.
    Draft,
    /// Live versions, except one item as it was submitted, for the preview of its review.
    Submission {
        item: ItemId,
        submission: String,
    },
}

/// The items `view` shows whose `column` of the `items` table is one of `values`.
fn load_contents(
    db: &mut impl Queryable,
    view: &View,
    column: &str,
    values: Vec<String>,
) -> Result<Vec<ItemContent>> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; values.len()].join(",");
    match view {
        View::Live => {
            let rows: Vec<String> = db
                .exec(
                    format!(
                        "SELECT s.data FROM item_snapshots s JOIN items i ON i.id=s.item_id WHERE i.{column} IN ({marks})"
                    ),
                    values,
                )
                .map_err(db_error)?;
            rows.iter().map(|row| parse(row)).collect()
        }
        View::Draft => {
            let rows: Vec<(String, String)> = db
                .exec(
                    format!(
                        "SELECT i.data,t.data FROM items i JOIN item_types t ON t.id=i.type_id WHERE i.{column} IN ({marks})"
                    ),
                    values,
                )
                .map_err(db_error)?;
            let mut contents = Vec::new();
            for (item, kind) in rows {
                let (item, item_type): (Item, ItemType) = (parse(&item)?, parse(&kind)?);
                let used: BTreeSet<_> = media::referenced_values(&item_type.fields, &item.fields)
                    .into_iter()
                    .collect();
                let mut media = Vec::new();
                for id in used {
                    media.extend(media::find(db, &id)?);
                }
                contents.push(ItemContent {
                    item,
                    item_type,
                    media,
                });
            }
            Ok(contents)
        }
        View::Submission { item, submission } => {
            let row: Option<String> = db
                .exec_first(
                    format!(
                        "SELECT r.data FROM item_reviews r JOIN items i ON i.id=r.id WHERE i.{column} IN ({marks}) AND r.id=?"
                    ),
                    values
                        .iter()
                        .cloned()
                        .chain([item.to_string()])
                        .collect::<Vec<_>>(),
                )
                .map_err(db_error)?;
            let mut contents = load_contents(db, &View::Live, column, values)?;
            if let Some(row) = row {
                let review: ItemReview = parse(&row)?;
                if review.submission_id != *submission {
                    return Err(ApiError(
                        axum::http::StatusCode::FORBIDDEN,
                        "another submission replaced this one".into(),
                    ));
                }
                contents.retain(|content| content.item.id != *item);
                contents.push(review.content);
            }
            Ok(contents)
        }
    }
}

/// The items of `types` that `view` shows, or of every type when it is empty.
pub(crate) fn of_types(
    db: &mut impl Queryable,
    view: &View,
    types: &[ItemTypeId],
) -> Result<Vec<PublishedItem>> {
    let types = if types.is_empty() {
        db.query("SELECT id FROM item_types").map_err(db_error)?
    } else {
        types.iter().map(ToString::to_string).collect()
    };
    let contents = load_contents(db, view, "type_id", types)?;
    Ok(contents.into_iter().map(PublishedItem::from).collect())
}

/// One item as `view` shows it.
pub(crate) fn find(
    db: &mut impl Queryable,
    view: &View,
    id: &str,
) -> Result<Option<PublishedItem>> {
    let contents = load_contents(db, view, "id", vec![id.to_owned()])?;
    Ok(contents.into_iter().next().map(PublishedItem::from))
}

/// The items among `ids` that `view` shows and every such item those reach,
/// sorted by ID. Reads one batch per level and each item once, so cycles end.
/// Call it in the transaction that read the referencing content, so both are
/// from one moment.
pub(crate) fn resolve(
    db: &mut impl Queryable,
    view: &View,
    ids: BTreeSet<String>,
) -> Result<Vec<PublishedItem>> {
    let mut found = BTreeMap::new();
    let mut seen = ids.clone();
    let mut next = ids;
    while !next.is_empty() {
        let contents = load_contents(db, view, "id", next.into_iter().collect())?;
        next = BTreeSet::new();
        for content in contents {
            let mut references = BTreeSet::new();
            uses::collect(
                &content.item_type.fields,
                &content.item.fields,
                &mut references,
            );
            next.extend(references.into_iter().filter(|id| seen.insert(id.clone())));
            found.insert(content.item.id.to_string(), content.into());
        }
    }
    Ok(found.into_values().collect())
}

/// The page IDs that `items` link to in their page fields and rich text.
pub(crate) fn linked_pages(items: &[PublishedItem]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for item in items {
        visit_values(&item.definitions, &item.fields, &mut |field, value| {
            found.extend(linked_in(field, value));
        });
    }
    found
}
