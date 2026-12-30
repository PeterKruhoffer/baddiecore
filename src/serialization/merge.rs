//! Writes parsed export files into the database as drafts and definitions, for Git pushes,
//! packages and file imports alike. It publishes nothing.
use std::collections::{HashMap, HashSet};

use mysql::prelude::Queryable;
use serde::Serialize;

use super::format::{ItemDraft, Items, PageDraft};
use crate::{
    ApiError, Audience, Item, Page, Result,
    db::{Locked, db_error, load_whole_table, parse},
    definitions::{DefinitionKind, SchemaChange, check_accepted_types, delete_definition},
    items, store, trash, uses,
    validation::Definitions,
};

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

fn exists(tx: &mut Locked<'_>, table: &str, id: &str) -> Result<bool> {
    tx.exec_first::<String, _, _>(format!("SELECT id FROM {table} WHERE id=?"), (id,))
        .map(|row| row.is_some())
        .map_err(db_error)
}

pub(crate) fn merge(
    tx: &mut Locked<'_>,
    items: Items,
    definitions: DefinitionPolicy,
) -> Result<Merged> {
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
    // Templates last, because a region may accept only component types that exist.
    let changes = item_types
        .iter()
        .map(SchemaChange::from)
        .chain(component_types.iter().map(SchemaChange::from))
        .chain(templates.iter().map(SchemaChange::from));
    for change in changes {
        let (table, id) = (change.kind().table(), change.id());
        if definitions == DefinitionPolicy::AddMissing {
            if exists(tx, table, id)? {
                continue;
            }
            *match change {
                SchemaChange::ItemType(_) => &mut merged.item_types_added,
                SchemaChange::ComponentType(_) => &mut merged.component_types_added,
                SchemaChange::Template(_) => &mut merged.templates_added,
            } += 1;
        }
        change.validate(tx)?;
        tx.exec_drop(
            format!(
                "INSERT INTO {table}(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)"
            ),
            (id, change.json()?),
        )
        .map_err(db_error)?;
        written.push(change);
    }
    for change in written {
        check_accepted_types(tx, change)?;
    }
    let old: Vec<Page> = load_whole_table(tx, "pages")?;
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
            .map_err(db_error)?;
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
    store::save_pages(tx, &changed, None)?;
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
            .map_err(db_error)?;
        }
    }
    // Delete definitions last, once pages and templates have moved off them.
    for (group, kind) in kinds {
        for (_, id) in deleted.iter().filter(|(g, _)| *g == group) {
            delete_definition(tx, kind, id)?;
        }
    }
    let pages = load_whole_table::<Page>(tx, "pages")?;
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

impl Items {
    /// Fills in what the package does not say about who sees a page and its components. `stored`
    /// is every draft of the database.
    pub(crate) fn settle_audiences(&mut self, tx: &mut Locked<'_>, stored: &[Page]) -> Result<()> {
        settle_audiences(tx, &mut self.drafts, stored)
    }
}

/// A page that names no audience keeps the one it has, also in the trash. A new page starts with
/// that of the nearest page above it, as in the editor.
fn settle_audiences(tx: &mut Locked<'_>, drafts: &mut [PageDraft], stored: &[Page]) -> Result<()> {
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

/// Reports everything wrong with drafts about to be saved, so that fixing a large import
/// does not take one run per page.
fn check_drafts(tx: &mut Locked<'_>, items: &[Item], pages: &[Page]) -> Result<()> {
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
