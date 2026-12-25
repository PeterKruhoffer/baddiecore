//! The only module that writes `pages` rows. Every draft write runs the full
//! page validation and path claims here, so a new write path cannot skip one.
//! `tests/store_boundary.rs` rejects `pages` SQL writes anywhere else.

use std::collections::HashMap;

use mysql::prelude::Queryable;

use crate::{
    ApiError, ComponentType, ComponentTypeId, FieldKind, Item, ItemType, ItemTypeId, Page, PageId,
    Result, SitePath, Template, TemplateId, cache,
    db::Locked,
    db::{constraint_error, db_error, json, load_all, load_naming, parse, require_page},
    definitions::{Definitions, values_of_kind, visit_values},
    uses::{self, Source, State},
};

/// Validates `pages` against the stored definitions, then inserts or updates each
/// draft and claims its paths. Pages may swap or move onto each other's paths.
pub(crate) fn save_pages(db: &mut Locked<'_>, pages: &[Page]) -> Result<()> {
    let definitions = Definitions::load(db, pages)?;
    for page in pages {
        definitions.validate(page)?;
    }
    let mut stored = Vec::with_capacity(pages.len());
    for page in pages {
        let slug: Option<String> = db
            .exec_first("SELECT slug FROM pages WHERE id=?", (&page.id,))
            .map_err(db_error)?;
        stored.push(slug);
    }
    // Temporary non-public paths avoid transient unique-key collisions. Snapshots remain untouched.
    for (page, slug) in pages.iter().zip(&stored) {
        if slug.as_ref().is_some_and(|slug| page.slug != slug.as_str()) {
            db.exec_drop(
                "UPDATE pages SET slug=? WHERE id=?",
                (format!("__move_{}", page.id), &page.id),
            )
            .map_err(db_error)?;
        }
    }
    for (page, slug) in pages.iter().zip(&stored) {
        let statement = if slug.is_some() {
            "UPDATE pages SET slug=?,data=? WHERE id=?"
        } else {
            "INSERT INTO pages(slug,data,id) VALUES(?,?,?)"
        };
        db.exec_drop(statement, (&page.slug, json(page)?, &page.id))
            .map_err(constraint_error)?;
        db.exec_drop(
            "INSERT INTO draft_edits(page_id,edited_at) VALUES(?,UNIX_TIMESTAMP()) ON DUPLICATE KEY UPDATE edited_at=UNIX_TIMESTAMP()",
            (&page.id,),
        )
        .map_err(db_error)?;
        let page_fields = definitions
            .templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        let items = uses::of_page(page, page_fields, &definitions.component_types);
        uses::replace(db, Source::Page(&page.id), State::Draft, &items)?;
    }
    claim_paths(db, pages)
}

/// The drafts whose path is below `path`, sorted by path.
pub(crate) fn pages_below(db: &mut impl Queryable, path: &SitePath) -> Result<Vec<Page>> {
    db.exec_map(
        "SELECT data FROM pages WHERE slug>? AND slug<? ORDER BY slug",
        path.below(),
        |raw: String| parse(&raw),
    )
    .map_err(db_error)?
    .into_iter()
    .collect()
}

/// Records which draft revision is live, or `None` once unpublished. Leaves its content and paths alone.
pub(crate) fn mark_published(
    db: &mut Locked<'_>,
    id: &PageId,
    revision: Option<i64>,
) -> Result<Page> {
    let mut draft = require_page(db, id)?;
    draft.published_revision = revision;
    db.exec_drop("UPDATE pages SET data=? WHERE id=?", (json(&draft)?, id))
        .map_err(db_error)?;
    Ok(draft)
}

pub(crate) fn delete_page(db: &mut Locked<'_>, id: &PageId) -> Result<()> {
    let page = require_page(db, id)?;
    let child: Option<i64> = db
        .exec_first(
            "SELECT 1 FROM pages WHERE slug>? AND slug<? LIMIT 1",
            page.slug.below(),
        )
        .map_err(db_error)?;
    if child.is_some() {
        return Err(ApiError::conflict("move or delete child pages first"));
    }
    // Keep other drafts valid: their page fields must name existing pages.
    let component_types: HashMap<ComponentTypeId, ComponentType> =
        load_all::<ComponentType>(db, "component_types")?
            .into_iter()
            .map(|component_type| (component_type.id.clone(), component_type))
            .collect();
    let templates: HashMap<TemplateId, Template> = load_all::<Template>(db, "templates")?
        .into_iter()
        .map(|template| (template.id.clone(), template))
        .collect();
    let mut linking: Vec<String> = load_naming::<Page>(db, "pages", page.id.as_str())?
        .iter()
        .filter(|p| p.id != page.id)
        .filter(|p| {
            let page_fields = templates.get(&p.template_id).map_or(&[][..], |t| &t.fields);
            values_of_kind(p, page_fields, &component_types, FieldKind::Page)
                .contains(&page.id.as_str())
        })
        .map(|p| p.slug.to_string())
        .collect();
    let types: HashMap<ItemTypeId, ItemType> = load_all::<ItemType>(db, "item_types")?
        .into_iter()
        .map(|kind| (kind.id.clone(), kind))
        .collect();
    for item in load_naming::<Item>(db, "items", page.id.as_str())? {
        let fields = types.get(&item.type_id).map_or(&[][..], |t| &t.fields);
        let mut links = false;
        visit_values(fields, &item.fields, &mut |field, value| {
            links |= field.kind == FieldKind::Page && value == page.id.as_str();
        });
        if links {
            linking.push(format!("item {}", item.name));
        }
    }
    if !linking.is_empty() {
        return Err(ApiError::conflict(format!(
            "page is still linked from {}",
            linking.join(", ")
        )));
    }
    uses::clear_all(db, Source::Page(id))?;
    db.exec_drop("DELETE FROM pages WHERE id=?", (id,))
        .map_err(db_error)?;
    if db.affected_rows() == 0 {
        return Err(ApiError::not_found());
    }
    cache::clear(db)
}

/// One-time index of existing drafts for databases created before page_paths existed.
pub(crate) fn backfill_paths(db: &mut Locked<'_>) -> Result<()> {
    let pages: Vec<Page> = load_all(db, "pages")?;
    claim_paths(db, &pages)
}

/// Records the draft slugs and aliases of `pages`, which the caller is writing, in
/// page_paths, after checking them against every other page's draft and published paths.
fn claim_paths(db: &mut Locked<'_>, pages: &[Page]) -> Result<()> {
    for page in pages {
        db.exec_drop("DELETE FROM page_paths WHERE page_id=?", (&page.id,))
            .map_err(db_error)?;
    }
    for page in pages {
        for path in std::iter::once(&page.slug).chain(&page.aliases) {
            db.exec_drop(
                "INSERT INTO page_paths(path,page_id) VALUES(?,?)",
                (path, &page.id),
            )
            .map_err(|error| match &error {
                mysql::Error::MySqlError(e) if e.code == 1062 => {
                    ApiError::conflict("a page or alias already uses this path")
                }
                _ => db_error(error),
            })?;
        }
    }
    for page in pages {
        for path in std::iter::once(&page.slug).chain(&page.aliases) {
            let owner: Option<String> = db
                .exec_first("SELECT page_id FROM route_aliases WHERE slug=?", (path,))
                .map_err(db_error)?;
            if owner.is_some_and(|owner| page.id != owner.as_str()) {
                return Err(ApiError::conflict(
                    "a published alias already uses this path",
                ));
            }
        }
        for path in &page.aliases {
            let owner: Option<String> = db
                .exec_first("SELECT page_id FROM snapshots WHERE slug=?", (path,))
                .map_err(db_error)?;
            if owner.is_some_and(|owner| page.id != owner.as_str()) {
                return Err(ApiError::conflict(
                    "a published page already uses this alias path",
                ));
            }
        }
    }
    Ok(())
}
