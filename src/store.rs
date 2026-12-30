//! The only module that writes `pages` rows. Every draft write runs the full
//! page validation and path claims here, so a new write path cannot skip one.
//! `tests/store_boundary.rs` rejects `pages` SQL writes anywhere else.

use std::collections::{BTreeSet, HashMap, HashSet};

use mysql::prelude::Queryable;

use crate::{
    ApiError, ComponentType, Item, ItemType, Page, PageId, Result, SitePath, Template, cache,
    db::Locked,
    db::{
        IDS, PAGE_DATA, constraint_error, db_error, json, load_naming, load_whole_table, parse,
        require_page,
    },
    definitions::{SchemaChange, load_by_id},
    fields::{page_ids, visit_page, visit_values},
    media::{self, MediaId},
    media_uses,
    pages::Failures,
    uses::{self, Source, State},
    validation::Definitions,
};

/// A page as its row and its rows in `page_paths` have it.
struct Stored {
    slug: String,
    audience: String,
    paths: BTreeSet<String>,
}

/// Those of `pages` that are stored, by ID.
fn load_stored(db: &mut impl Queryable, pages: &[Page]) -> Result<HashMap<String, Stored>> {
    let ids: Vec<&PageId> = pages.iter().map(|page| &page.id).collect();
    let rows: Vec<(String, String, String, Option<String>)> = db
        .exec(
            format!(
                "SELECT p.id,p.slug,p.audience,pp.path FROM {IDS} JOIN pages p ON p.id=ids.id LEFT JOIN page_paths pp ON pp.page_id=p.id"
            ),
            (json(&ids)?,),
        )
        .map_err(db_error)?;
    let mut stored = HashMap::new();
    for (id, slug, audience, path) in rows {
        let page = stored.entry(id).or_insert_with(|| Stored {
            slug,
            audience,
            paths: BTreeSet::new(),
        });
        page.paths.extend(path);
    }
    Ok(stored)
}

/// Validates `pages` against the stored definitions, then inserts or updates each
/// draft and claims its paths. Pages may swap or move onto each other's paths. `by` is the
/// member who saves them, or `None` for a push from Git.
pub(crate) fn save_pages(db: &mut Locked<'_>, pages: &[Page], by: Option<&str>) -> Result<()> {
    let definitions = Definitions::load(db, pages)?;
    for page in pages {
        definitions.validate(page)?;
    }
    let stored = load_stored(db, pages)?;
    // Temporary non-public paths avoid transient unique-key collisions. Snapshots remain untouched.
    for page in pages {
        let old = stored.get(page.id.as_str());
        if old.is_some_and(|old| page.slug != old.slug.as_str()) {
            db.exec_drop(
                "UPDATE pages SET slug=? WHERE id=?",
                (format!("__move_{}", page.id), &page.id),
            )
            .map_err(db_error)?;
        }
    }
    let templates = definitions.templates.values().map(SchemaChange::from);
    let component_types = definitions.component_types.values().map(SchemaChange::from);
    let follows = media_uses::follow(db, templates.chain(component_types))?;
    for page in pages {
        let old = stored.get(page.id.as_str());
        let statement = if old.is_some() {
            "UPDATE pages SET slug=?,data=?,audience=?,media=?,media_revision=? WHERE id=?"
        } else {
            "INSERT INTO pages(slug,data,audience,media,media_revision,id) VALUES(?,?,?,?,?,?)"
        };
        let page_fields = definitions
            .templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        let media: BTreeSet<MediaId> =
            media::referenced(page, page_fields, &definitions.component_types)
                .into_iter()
                .collect();
        let media_revision = follows.then_some(page.revision);
        let stored_audience = page.stored_audience();
        if stored_audience != "public" {
            // A version that an older server published stays live until the next publication.
            db.exec_drop(
                "UPDATE snapshots SET older_server=NULL WHERE page_id=?",
                (&page.id,),
            )
            .map_err(db_error)?;
        }
        db.exec_drop(
            statement,
            (
                &page.slug,
                json(page)?,
                stored_audience,
                json(&media)?,
                media_revision,
                &page.id,
            ),
        )
        .map_err(constraint_error)?;
        if stored_audience != "public" {
            db.exec_drop(
                "INSERT IGNORE INTO member_pages(page_id) VALUES(?)",
                (&page.id,),
            )
            .map_err(db_error)?;
        } else if old.is_some_and(|old| old.audience != "public") {
            db.exec_drop("DELETE FROM member_pages WHERE page_id=?", (&page.id,))
                .map_err(db_error)?;
        }
        db.exec_drop(
            "REPLACE INTO draft_edits(page_id,edited_at,edited_by) VALUES(?,UNIX_TIMESTAMP(),?)",
            (&page.id, by),
        )
        .map_err(db_error)?;
        let items = uses::of_page(page, page_fields, &definitions.component_types);
        uses::replace(db, Source::Page(&page.id), State::Draft, &items)?;
    }
    claim_paths(db, pages, &stored)
}

/// Records which media the stored draft uses at `revision`, as `save_pages` does; see `media_uses`.
/// Without one, the draft is listed again before anyone asks.
pub(crate) fn list_media(
    db: &mut Locked<'_>,
    id: &str,
    revision: Option<i64>,
    media: &BTreeSet<MediaId>,
) -> Result<()> {
    db.exec_drop(
        "UPDATE pages SET media=?,media_revision=? WHERE id=?",
        (json(media)?, revision, id),
    )
    .map_err(db_error)
}

/// The drafts whose path is below `path`, sorted by path.
pub(crate) fn pages_below(db: &mut impl Queryable, path: &SitePath) -> Result<Vec<Page>> {
    db.exec_map(
        format!("SELECT {PAGE_DATA} FROM pages WHERE slug>? AND slug<? ORDER BY slug"),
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

/// Deletes drafts with everything that belongs to them except their history. Refuses while a
/// page is left below one of them, or a page or item that stays links to one.
pub(crate) fn delete_pages(db: &mut Locked<'_>, pages: &[Page]) -> Result<()> {
    let going: HashSet<&str> = pages.iter().map(|page| page.id.as_str()).collect();
    let mut failures = Failures::among(pages.len());
    let mut linking = links_to(db, &going)?;
    for page in pages {
        let below: Vec<String> = db
            .exec(
                "SELECT id FROM pages WHERE slug>? AND slug<?",
                page.slug.below(),
            )
            .map_err(db_error)?;
        let free = if below.iter().any(|id| !going.contains(id.as_str())) {
            Err(ApiError::conflict("move or delete child pages first"))
        } else if let Some(users) = linking.remove(page.id.as_str()) {
            let users = users.join(", ");
            Err(ApiError::conflict(format!(
                "page is still linked from {users}"
            )))
        } else {
            Ok(())
        };
        failures.check(&page.slug, free)?;
    }
    failures.finish()?;
    for page in pages {
        uses::clear_all(db, Source::Page(&page.id))?;
        db.exec_drop("DELETE FROM member_pages WHERE page_id=?", (&page.id,))
            .map_err(db_error)?;
        db.exec_drop("DELETE FROM pages WHERE id=?", (&page.id,))
            .map_err(db_error)?;
        if db.affected_rows() == 0 {
            return Err(ApiError::not_found());
        }
    }
    cache::clear(db)
}

/// Names the pages and items outside `ids` whose page fields hold one of `ids`, by that ID.
/// Drafts stay valid only while their page fields name existing pages.
fn links_to(db: &mut impl Queryable, ids: &HashSet<&str>) -> Result<HashMap<String, Vec<String>>> {
    let component_types = load_by_id::<ComponentType>(db)?;
    let templates = load_by_id::<Template>(db)?;
    let types = load_by_id::<ItemType>(db)?;
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    let mut add = |linked: BTreeSet<&str>, user: String| {
        for id in linked {
            found.entry(id.into()).or_default().push(user.clone());
        }
    };
    for page in load_naming::<Page>(db, "pages", ids)? {
        if ids.contains(page.id.as_str()) {
            continue;
        }
        let page_fields = templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        let mut linked = BTreeSet::new();
        visit_page(&page, page_fields, &component_types, |field, value| {
            linked.extend(page_ids(field, value).filter_map(|id| ids.get(id)));
        });
        add(linked, page.slug.to_string());
    }
    for item in load_naming::<Item>(db, "items", ids)? {
        let fields = types.get(&item.type_id).map_or(&[][..], |t| &t.fields);
        let mut linked = BTreeSet::new();
        visit_values(fields, &item.fields, &mut |field, value| {
            linked.extend(page_ids(field, value).filter_map(|id| ids.get(id)));
        });
        add(linked, format!("item {}", item.name));
    }
    Ok(found)
}

/// Whether a page that is not stored yet could take `path` as its own.
pub(crate) fn path_is_free(db: &mut impl Queryable, path: &SitePath) -> Result<bool> {
    let taken: Option<i64> = db
        .exec_first(
            "SELECT 1 FROM page_paths WHERE path=? UNION ALL SELECT 1 FROM route_aliases WHERE slug=?",
            (path, path),
        )
        .map_err(db_error)?;
    Ok(taken.is_none())
}

/// Whether a page that is not stored yet could take `path` as an alias. Another page may
/// have moved away from it and still be live there.
pub(crate) fn alias_is_free(db: &mut impl Queryable, path: &SitePath) -> Result<bool> {
    let live: Option<i64> = db
        .exec_first(
            "SELECT 1 FROM snapshots WHERE slug=? UNION ALL SELECT 1 FROM member_snapshots WHERE slug=?",
            (path, path),
        )
        .map_err(db_error)?;
    Ok(live.is_none() && path_is_free(db, path)?)
}

/// One-time index of existing drafts for databases created before page_paths existed.
pub(crate) fn backfill_paths(db: &mut Locked<'_>) -> Result<()> {
    let pages: Vec<Page> = load_whole_table(db, "pages")?;
    claim_paths(db, &pages, &HashMap::new())
}

/// Records the draft slugs and aliases of `pages`, which the caller is writing, in
/// page_paths, after checking them against every other page's draft and published paths.
/// `page_paths` gives a path to one page only, so a page that has its paths in `stored` keeps them.
fn claim_paths(
    db: &mut Locked<'_>,
    pages: &[Page],
    stored: &HashMap<String, Stored>,
) -> Result<()> {
    let changed: Vec<&Page> = pages
        .iter()
        .filter(|page| {
            let paths = std::iter::once(&page.slug).chain(&page.aliases);
            let paths: BTreeSet<String> = paths.map(ToString::to_string).collect();
            stored
                .get(page.id.as_str())
                .is_none_or(|old| old.paths != paths)
        })
        .collect();
    for page in &changed {
        db.exec_drop("DELETE FROM page_paths WHERE page_id=?", (&page.id,))
            .map_err(db_error)?;
    }
    for page in &changed {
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
                .exec_first(
                    "SELECT page_id FROM snapshots WHERE slug=? UNION ALL SELECT page_id FROM member_snapshots WHERE slug=?",
                    (path, path),
                )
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
