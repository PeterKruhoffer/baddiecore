//! Which pages and items reference each shared item. `item_uses` holds direct
//! references only, one set per stored version of the source, so a draft edit
//! never changes what counts as live. Every write of such a version calls
//! `replace` or `clear` in its own transaction.
use std::collections::{BTreeSet, HashMap, HashSet};

use mysql::prelude::Queryable;

use crate::{
    ApiError, ComponentType, ComponentTypeId, Content, Field, FieldKind, FieldValue, Fields, Item,
    ItemId, ItemType, Page, PageId, PageLink, Result, Template,
    db::{Locked, PAGE_DATA, db_error, load_whole_table, parse},
    definitions::load_by_id,
    fields::visit_values,
    media_uses,
};

/// The page or item that holds a reference.
#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Page(&'a PageId),
    Item(&'a ItemId),
}

impl Source<'_> {
    fn key(&self) -> (&'static str, &str) {
        match self {
            Self::Page(id) => ("page", id.as_str()),
            Self::Item(id) => ("item", id.as_str()),
        }
    }
}

/// The stored version of the source that holds a reference.
#[derive(Clone, Copy)]
pub(crate) enum State {
    Draft,
    Live,
    Schedule,
    /// A submission waiting for a decision. Decided reviews hold no uses.
    Review,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Live => "live",
            Self::Schedule => "schedule",
            Self::Review => "review",
        }
    }
}

/// Adds the item IDs that `values` reference under `fields`, group entries included.
pub(crate) fn collect(fields: &[Field], values: &Fields, found: &mut BTreeSet<String>) {
    visit_values(
        fields,
        values,
        &mut |field, value| match (field.kind, value) {
            (FieldKind::Item, FieldValue::Text(id)) if !id.is_empty() => {
                found.insert(id.clone());
            }
            (FieldKind::Items, FieldValue::Ids(ids)) => found.extend(ids.iter().cloned()),
            _ => {}
        },
    );
}

/// The path to each field that holds items, group fields included, and whether it holds a
/// list. Definitions with the same ones find the same references in any values.
fn item_fields(fields: &[Field]) -> BTreeSet<(Vec<&str>, bool)> {
    let mut found = BTreeSet::new();
    for field in fields {
        if matches!(field.kind, FieldKind::Item | FieldKind::Items) {
            found.insert((vec![field.name.as_str()], field.kind == FieldKind::Items));
        }
        for (mut path, list) in item_fields(&field.fields) {
            path.insert(0, &field.name);
            found.insert((path, list));
        }
    }
    found
}

/// The items that a page's page fields and components reference directly.
pub(crate) fn of_page(
    page: &Page,
    page_fields: &[Field],
    component_types: &HashMap<ComponentTypeId, ComponentType>,
) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    collect(page_fields, &page.fields, &mut found);
    for component in &page.components {
        if let Some(component_type) = component_types.get(&component.type_id) {
            collect(&component_type.fields, &component.fields, &mut found);
        }
    }
    found
}

/// Records what a stored page snapshot references, under its captured definitions.
pub(crate) fn replace_content(db: &mut Locked<'_>, state: State, content: &Content) -> Result<()> {
    let component_types = content
        .component_types
        .iter()
        .map(|c| (c.id.clone(), c.clone()))
        .collect();
    let items = of_page(&content.page, &content.template.fields, &component_types);
    replace(db, Source::Page(&content.page.id), state, &items)
}

/// Records `items` as everything this version of `source` references.
pub(crate) fn replace(
    db: &mut Locked<'_>,
    source: Source<'_>,
    state: State,
    items: &BTreeSet<String>,
) -> Result<()> {
    clear(db, source, state)?;
    let (kind, id) = source.key();
    db.exec_batch(
        "INSERT INTO item_uses(item_id,source_kind,source_id,state) VALUES(?,?,?,?)",
        items.iter().map(|item| (item, kind, id, state.key())),
    )
    .map_err(db_error)
}

/// Forgets what one version of `source` references, once that version is gone.
pub(crate) fn clear(db: &mut Locked<'_>, source: Source<'_>, state: State) -> Result<()> {
    let (kind, id) = source.key();
    db.exec_drop(
        "DELETE FROM item_uses WHERE source_kind=? AND source_id=? AND state=?",
        (kind, id, state.key()),
    )
    .map_err(db_error)
}

/// Forgets every version of a deleted `source`.
pub(crate) fn clear_all(db: &mut Locked<'_>, source: Source<'_>) -> Result<()> {
    db.exec_drop(
        "DELETE FROM item_uses WHERE source_kind=? AND source_id=?",
        source.key(),
    )
    .map_err(db_error)
}

/// Keeps the uses of drafts right after a stored definition's fields changed from `old` to
/// `new`. Most changes leave its item and media fields alone, and then no draft's uses change.
pub(crate) fn fields_changed(db: &mut Locked<'_>, old: &[Field], new: &[Field]) -> Result<()> {
    if item_fields(old) != item_fields(new) {
        return reindex_drafts(db);
    }
    if media_uses::media_fields(old) != media_uses::media_fields(new) {
        media_uses::list_outdated(db)?;
    }
    Ok(())
}

/// Recomputes every draft's uses after definitions changed, since a field may
/// have become, or stopped being, a reference. Stored live versions, schedules
/// and reviews keep the definitions they captured, so theirs never change.
pub(crate) fn reindex_drafts(db: &mut Locked<'_>) -> Result<()> {
    let templates = load_by_id::<Template>(db)?;
    let component_types = load_by_id::<ComponentType>(db)?;
    let types = load_by_id::<ItemType>(db)?;
    let mut wanted: BTreeSet<(String, String, String)> = BTreeSet::new();
    for page in load_whole_table::<Page>(db, "pages")? {
        let fields = templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        for item in of_page(&page, fields, &component_types) {
            wanted.insert((item, "page".into(), page.id.to_string()));
        }
    }
    for item in load_whole_table::<Item>(db, "items")? {
        let mut found = BTreeSet::new();
        if let Some(kind) = types.get(&item.type_id) {
            collect(&kind.fields, &item.fields, &mut found);
        }
        for used in found {
            wanted.insert((used, "item".into(), item.id.to_string()));
        }
    }
    let stored: BTreeSet<(String, String, String)> = db
        .query("SELECT item_id,source_kind,source_id FROM item_uses WHERE state='draft'")
        .map_err(db_error)?
        .into_iter()
        .collect();
    db.exec_batch(
        "DELETE FROM item_uses WHERE item_id=? AND source_kind=? AND source_id=? AND state='draft'",
        stored.difference(&wanted),
    )
    .map_err(db_error)?;
    db.exec_batch(
        "INSERT INTO item_uses(item_id,source_kind,source_id,state) VALUES(?,?,?,'draft')",
        wanted.difference(&stored),
    )
    .map_err(db_error)?;
    media_uses::list_outdated(db)
}

/// The IDs of live pages that show `item`, directly or through other live items.
/// An item that is not live has no live references, so it ends the search.
pub(crate) fn live_pages(db: &mut impl Queryable, item: &ItemId) -> Result<BTreeSet<String>> {
    let mut pages = BTreeSet::new();
    let mut seen = HashSet::from([item.to_string()]);
    let mut next = vec![item.to_string()];
    while let Some(id) = next.pop() {
        let sources: Vec<(String, String)> = db
            .exec(
                "SELECT source_kind,source_id FROM item_uses WHERE item_id=? AND state='live'",
                (id,),
            )
            .map_err(db_error)?;
        for (kind, source) in sources {
            if kind == "page" {
                pages.insert(source);
            } else if seen.insert(source.clone()) {
                next.push(source);
            }
        }
    }
    Ok(pages)
}

/// The pages whose draft or schedule references `item` directly, each with the time it goes
/// live with the item, if it has one. A schedule that failed counts as none.
pub(crate) fn planned_pages(
    db: &mut impl Queryable,
    item: &ItemId,
) -> Result<Vec<(PageLink, Option<i64>)>> {
    let rows: Vec<(String, String, String, String, Option<i64>)> = db
        .exec(
            // `PAGE_DATA` names no table, and schedules have `data` too, so it reads pages alone.
            format!(
                "SELECT p.id, p.slug, JSON_UNQUOTE(JSON_EXTRACT(p.draft, '$.title')), COALESCE(JSON_EXTRACT(p.draft, '$.audience'), '\"public\"'), MAX(IF(u.state='schedule', s.publish_at, NULL)) \
                 FROM item_uses u JOIN (SELECT id, slug, {PAGE_DATA} AS draft FROM pages) p ON p.id=u.source_id LEFT JOIN scheduled_publications s ON s.page_id=p.id AND s.error IS NULL \
                 WHERE u.item_id=? AND u.source_kind='page' AND u.state IN ('draft','schedule') GROUP BY p.id"
            ),
            (item,),
        )
        .map_err(db_error)?;
    rows.into_iter()
        .map(|(id, slug, title, audience, publish_at)| {
            let page = PageLink {
                id: id.parse().map_err(ApiError::bad)?,
                slug: slug.parse().map_err(ApiError::bad)?,
                title,
                audience: parse(&audience)?,
            };
            Ok((page, publish_at))
        })
        .collect()
}

/// What keeps `item` from being deleted, for errors: each page by path and each
/// item by name, whichever of their versions uses it. An item may use itself.
pub(crate) fn users(db: &mut impl Queryable, item: &ItemId) -> Result<Vec<String>> {
    db.exec(
        "SELECT DISTINCT CONCAT('page ', CONVERT(p.slug USING utf8mb4)) FROM item_uses u JOIN pages p ON p.id=u.source_id WHERE u.item_id=? AND u.source_kind='page' \
         UNION SELECT DISTINCT CONCAT('item ', JSON_UNQUOTE(JSON_EXTRACT(i.data, '$.name'))) FROM item_uses u JOIN items i ON i.id=u.source_id WHERE u.item_id=? AND u.source_kind='item' AND u.source_id<>u.item_id",
        (item, item),
    )
    .map_err(db_error)
}
