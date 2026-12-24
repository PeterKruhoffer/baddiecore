//! Page drafts and publication: the admin page handlers, `publish` and its
//! published-path check, unpublishing a page or component, and the public content
//! endpoint that serves snapshots.
use std::collections::{BTreeSet, HashMap, HashSet};

use axum::{
    Extension,
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
};
use mysql::prelude::Queryable;
use serde::Deserialize;

use crate::{
    ApiError, AppState, Component, ComponentType, ComponentTypeId, Content, FieldKind, Fields,
    Json, Page, PageId, PageLink, Result, SitePath, TemplateId, auth, cache,
    db::{
        Locked, constraint_error, db_error, in_snapshot, json, live_version, parse, require_page,
    },
    definitions,
    history::{self, Via},
    items, media, path_id, schedule, store, uses,
    webhooks::{Event, Webhooks, live_paths},
    workflow,
};

#[derive(Deserialize)]
pub(crate) struct NewPage {
    title: String,
    slug: SitePath,
    template_id: TemplateId,
    /// Page field values, needed when the template has required page fields.
    #[serde(default)]
    fields: Fields,
}
pub(crate) async fn create_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<NewPage>,
) -> Result<(StatusCode, Json<Page>)> {
    state
        .run_as(editor, move |db, access| {
            access.page(&input.slug)?;
            let page = Page {
                id: PageId::new(),
                title: input.title,
                slug: input.slug,
                aliases: vec![],
                template_id: input.template_id,
                components: vec![],
                seo: Default::default(),
                fields: input.fields,
                revision: 1,
                published_revision: None,
            };
            store::save_pages(db, std::slice::from_ref(&page))?;
            Ok((StatusCode::CREATED, Json(page)))
        })
        .await
}
pub(crate) async fn read_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Page>> {
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            Ok(Json(page))
        })
        .await
}
pub(crate) async fn update_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(mut page): Json<Page>,
) -> Result<Json<Page>> {
    state
        .run_as(editor, move |db, access| {
            if page.id != id.as_str() {
                return Err(ApiError::bad("page id does not match path"));
            }
            let old = require_page(db, &page.id)?;
            access.page(&old.slug)?;
            access.page(&page.slug)?;
            let old_aliases: HashSet<_> = old.aliases.iter().collect();
            let new_aliases: HashSet<_> = page.aliases.iter().collect();
            for path in old_aliases.symmetric_difference(&new_aliases) {
                access.page(path)?;
            }
            if page.revision != old.revision {
                return Err(ApiError::conflict("stale revision"));
            }
            page.published_revision = old.published_revision;
            page.revision += 1;
            let mut changed = Vec::new();
            if page.slug != old.slug {
                if old.slug == SitePath::root() {
                    return Err(ApiError::bad("the root page cannot be moved"));
                }
                if page.slug.is_descendant_of(&old.slug) {
                    return Err(ApiError::bad("a page cannot move into its own subtree"));
                }
                let children: Vec<String> = db
                    .exec(
                        "SELECT data FROM pages WHERE slug>? AND slug<? ORDER BY id",
                        old.slug.below(),
                    )
                    .map_err(db_error)?;
                for child in children {
                    let mut child: Page = parse(&child)?;
                    access.page(&child.slug)?;
                    child.slug = child.slug.rebase(&old.slug, &page.slug).ok_or_else(|| {
                        ApiError::bad(format!(
                            "moving {} would give it an invalid path",
                            child.slug
                        ))
                    })?;
                    child.revision += 1;
                    access.page(&child.slug)?;
                    changed.push(child);
                }
            }
            changed.push(page.clone());
            if page.slug != old.slug {
                // A page that moves too leaves its path free.
                let moving: HashSet<&str> = changed.iter().map(|page| page.id.as_str()).collect();
                for page in &changed {
                    let owner: Option<String> = db
                        .exec_first("SELECT id FROM pages WHERE slug=?", (&page.slug,))
                        .map_err(db_error)?;
                    if owner.is_some_and(|id| !moving.contains(id.as_str())) {
                        return Err(ApiError::conflict("a destination path already exists"));
                    }
                }
            }
            store::save_pages(db, &changed)?;
            Ok(Json(page))
        })
        .await
}
#[derive(Deserialize)]
pub(crate) struct Revision {
    revision: i64,
}
#[derive(Deserialize)]
pub(crate) struct NewPublication {
    revision: i64,
    /// When it goes offline by itself. None keeps the live page's expiry.
    #[serde(default)]
    unpublish_at: Option<i64>,
}
pub(crate) async fn publish_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<NewPublication>,
) -> Result<Json<Page>> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let page = require_page(db, &path_id(&id)?)?;
            if page.revision != input.revision {
                return Err(ApiError::conflict("stale revision"));
            }
            schedule::validate_expiry(input.unpublish_at, None)?;
            let snapshot = workflow::current_content(db, page)?;
            let release = Release {
                by: &access.id,
                via: Via::Publish,
                at: schedule::now(),
                unpublish_at: input.unpublish_at,
            };
            Ok(Json(publish(db, &hooks, snapshot, release)?))
        })
        .await
}
/// Takes the page and its aliases off the live site and drops any pending
/// schedule. The draft and child pages are untouched.
pub(crate) async fn unpublish_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Page>> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            let id: PageId = path_id(&id)?;
            let page = require_page(db, &id)?;
            access.page(&page.slug)?;
            db.exec_drop("DELETE FROM scheduled_publications WHERE page_id=?", (&id,))
                .map_err(db_error)?;
            uses::clear(db, uses::Source::Page(&id), uses::State::Schedule)?;
            let Some(live) = live_content(db, &id)? else {
                return Ok(Json(page));
            };
            access.page(&live.page.slug)?;
            Ok(Json(take_offline(db, &hooks, &live, &access.id, None)?))
        })
        .await
}
impl Page {
    /// Removes the components that `remove` picks, with everything inside them.
    pub(crate) fn remove_components(&mut self, remove: impl Fn(&Component) -> bool) {
        let mut removed: HashSet<String> = HashSet::new();
        // The list holds parents and children in any order, so repeat until nothing is added.
        loop {
            let before = removed.len();
            for component in &self.components {
                if remove(component)
                    || component
                        .parent
                        .as_ref()
                        .is_some_and(|p| removed.contains(p))
                {
                    removed.insert(component.id.clone());
                }
            }
            if removed.len() == before {
                break;
            }
        }
        self.components.retain(|c| !removed.contains(&c.id));
    }
}
/// The version that readers see, if the page is live.
pub(crate) fn live_content(db: &mut impl Queryable, id: &PageId) -> Result<Option<Content>> {
    let raw: Option<String> = db
        .exec_first("SELECT data FROM snapshots WHERE page_id=?", (id,))
        .map_err(db_error)?;
    raw.map(|raw| parse(&raw)).transpose()
}
/// Removes the live version with its aliases and expiry, records it in the page
/// history as `by`, and queues its webhook delivery. A pending schedule stays.
pub(crate) fn take_offline(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    live: &Content,
    by: &str,
    via: Option<Via>,
) -> Result<Page> {
    let id = &live.page.id;
    let paths = live_paths(db, id)?;
    hooks.enqueue(db, Event::new("page.unpublished", id, paths))?;
    for table in ["snapshots", "route_aliases"] {
        db.exec_drop(format!("DELETE FROM {table} WHERE page_id=?"), (id,))
            .map_err(db_error)?;
    }
    uses::clear(db, uses::Source::Page(id), uses::State::Live)?;
    let mut entry = history::Entry::new(live, history::Event::Unpublished, by);
    entry.via = via;
    history::record(db, &entry, None)?;
    cache::clear(db)?;
    store::mark_published(db, id, None)
}
/// Hides one component in the draft and removes it, with everything inside it, from the
/// live and scheduled snapshots.
pub(crate) async fn unpublish_component(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath((id, component_id)): AxumPath<(String, String)>,
    Json(input): Json<Revision>,
) -> Result<Json<Page>> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            let id: PageId = path_id(&id)?;
            let mut page = require_page(db, &id)?;
            access.page(&page.slug)?;
            let live = live_content(db, &id)?;
            if let Some(live) = &live {
                access.page(&live.page.slug)?;
            }
            if page.revision != input.revision {
                return Err(ApiError::conflict("stale revision"));
            }
            page.components
                .iter_mut()
                .find(|component| component.id == component_id)
                .ok_or_else(ApiError::not_found)?
                .hidden = true;
            let in_sync = page.published_revision == Some(page.revision);
            page.revision += 1;
            // The live page still matches the draft minus hidden components, so keep it "Published".
            if in_sync {
                page.published_revision = Some(page.revision);
            }
            store::save_pages(db, std::slice::from_ref(&page))?;
            if let Some(mut live) = live {
                let was_live = live
                    .page
                    .components
                    .iter()
                    .any(|component| component.id == component_id);
                remove_component(&mut live, &component_id);
                if in_sync {
                    live.page.revision = page.revision;
                    live.page.published_revision = Some(page.revision);
                }
                db.exec_drop(
                    "UPDATE snapshots SET data=? WHERE page_id=?",
                    (json(&live)?, &id),
                )
                .map_err(db_error)?;
                cache::clear(db)?;
                uses::replace_content(db, uses::State::Live, &live)?;
                if was_live {
                    let mut event = Event::new("component.unpublished", &id, live_paths(db, &id)?);
                    event.revision = Some(live.page.revision);
                    event.slug = Some(live.page.slug.to_string());
                    event.component_id = Some(component_id.clone());
                    hooks.enqueue(db, event)?;
                }
            }
            let scheduled: Option<String> = db
                .exec_first(
                    "SELECT data FROM scheduled_publications WHERE page_id=?",
                    (&id,),
                )
                .map_err(db_error)?;
            if let Some(data) = scheduled {
                let mut scheduled: Content = parse(&data)?;
                remove_component(&mut scheduled, &component_id);
                db.exec_drop(
                    "UPDATE scheduled_publications SET data=? WHERE page_id=?",
                    (json(&scheduled)?, &id),
                )
                .map_err(db_error)?;
                uses::replace_content(db, uses::State::Schedule, &scheduled)?;
            }
            Ok(Json(page))
        })
        .await
}
/// Removes a component from a snapshot with everything inside it there, and the component
/// types and media that only those used.
fn remove_component(content: &mut Content, component_id: &str) {
    content
        .page
        .remove_components(|component| component.id == component_id);
    let component_types: HashMap<ComponentTypeId, ComponentType> = content
        .component_types
        .iter()
        .filter(|c| content.page.components.iter().any(|b| b.type_id == c.id))
        .map(|c| (c.id.clone(), c.clone()))
        .collect();
    let media: HashSet<media::MediaId> =
        media::referenced(&content.page, &content.template.fields, &component_types)
            .into_iter()
            .collect();
    content
        .component_types
        .retain(|c| component_types.contains_key(&c.id));
    content.media.retain(|m| media.contains(&m.id));
}
/// Rejects a publication whose path or aliases another page's publication uses.
pub(crate) fn check_published_paths(db: &mut impl Queryable, page: &Page) -> Result<()> {
    for path in std::iter::once(&page.slug).chain(&page.aliases) {
        let taken: Option<i64> = db
            .exec_first(
                "SELECT 1 FROM snapshots WHERE slug=? AND page_id<>? UNION ALL SELECT 1 FROM route_aliases WHERE slug=? AND page_id<>?",
                (path, &page.id, path, &page.id),
            )
            .map_err(db_error)?;
        if taken.is_some() {
            return Err(ApiError::conflict("a published path already exists"));
        }
    }
    // A scheduled snapshot may hold paths its draft has since released. Another
    // page's draft may have claimed them; another draft's canonical path may
    // still match this page's published path, as after a move.
    for path in std::iter::once(&page.slug).chain(&page.aliases) {
        let owner_slug_matches: Option<bool> = db
            .exec_first(
                "SELECT p.slug=pp.path FROM page_paths pp JOIN pages p ON p.id=pp.page_id WHERE pp.path=? AND pp.page_id<>?",
                (path, &page.id),
            )
            .map_err(db_error)?;
        if owner_slug_matches.is_some_and(|canonical| path != &page.slug || !canonical) {
            return Err(ApiError::conflict(
                "another page's draft now uses this path",
            ));
        }
    }
    Ok(())
}
/// How a version goes live.
pub(crate) struct Release<'a> {
    pub by: &'a str,
    pub via: Via,
    /// When it is due live: now, or the scheduled time, which a stopped server may have missed.
    pub at: i64,
    /// When it goes offline by itself. None keeps the expiry of the version it replaces.
    pub unpublish_at: Option<i64>,
}
// Callers build and validate the snapshot within this same locked transaction.
// Records the publication in the page history, and queues its webhook delivery.
// Returns the current draft, which a scheduled snapshot may predate.
pub(crate) fn publish(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    mut snapshot: Content,
    release: Release<'_>,
) -> Result<Page> {
    snapshot.page.published_revision = Some(snapshot.page.revision);
    let page = &snapshot.page;
    check_published_paths(db, page)?;
    let mut paths = live_paths(db, &page.id)?;
    paths.push(page.slug.to_string());
    paths.extend(page.aliases.iter().map(ToString::to_string));
    let mut event = Event::new("page.published", &page.id, paths);
    event.revision = Some(page.revision);
    event.slug = Some(page.slug.to_string());
    hooks.enqueue(db, event)?;
    let draft = store::mark_published(db, &page.id, Some(page.revision))?;
    // A newer publication supersedes any pending schedule for this page.
    db.exec_drop(
        "DELETE FROM scheduled_publications WHERE page_id=?",
        (&page.id,),
    )
    .map_err(db_error)?;
    // An expiry due before this version is only about the version it replaces.
    let expiry = match release.unpublish_at {
        Some(unpublish_at) => Some((unpublish_at, release.by.to_string())),
        None => schedule::expiry(db, &page.id)?
            .filter(|current| current.unpublish_at > release.at)
            .map(|current| (current.unpublish_at, current.set_by)),
    };
    let (unpublish_at, expiry_set_by) = expiry.clone().unzip();
    // Never use an upsert here: a conflicting slug belongs to another page.
    db.exec_drop("DELETE FROM snapshots WHERE page_id=?", (&page.id,))
        .map_err(db_error)?;
    db.exec_drop(
        "INSERT INTO snapshots(page_id,slug,data,unpublish_at,expiry_set_by) VALUES(?,?,?,?,?)",
        (
            &page.id,
            &page.slug,
            json(&snapshot)?,
            unpublish_at,
            expiry_set_by,
        ),
    )
    .map_err(constraint_error)?;
    cache::clear(db)?;
    uses::clear(db, uses::Source::Page(&page.id), uses::State::Schedule)?;
    uses::replace_content(db, uses::State::Live, &snapshot)?;
    db.exec_drop("DELETE FROM route_aliases WHERE page_id=?", (&page.id,))
        .map_err(db_error)?;
    for alias in &page.aliases {
        db.exec_drop(
            "INSERT INTO route_aliases(slug,page_id) VALUES(?,?)",
            (alias, &page.id),
        )
        .map_err(constraint_error)?;
    }
    let mut entry = history::Entry::new(&snapshot, history::Event::Published, release.by);
    entry.via = Some(release.via);
    entry.unpublish_at = unpublish_at;
    history::record(db, &entry, Some(&snapshot))?;
    // A server stopped past both times never shows this version to readers.
    if let Some((unpublish_at, set_by)) = expiry
        && unpublish_at <= schedule::now()
    {
        return take_offline(db, hooks, &snapshot, &set_by, Some(Via::Schedule));
    }
    Ok(draft)
}
pub(crate) async fn delete_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let id: PageId = path_id(&id)?;
            // Deleting a published page takes it off the live site.
            let paths = live_paths(db, &id)?;
            store::delete_page(db, &id)?;
            if !paths.is_empty() {
                hooks.enqueue(db, Event::new("page.unpublished", &id, paths))?;
            }
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct ContentQuery {
    slug: String,
}
pub(crate) async fn content(
    State(state): State<AppState>,
    Query(query): Query<ContentQuery>,
) -> Result<Json<Content>> {
    let slug: SitePath = query.slug.parse().map_err(ApiError::bad)?;
    state
        .db
        .read(move |db| {
            let (content, one_moment) = content_at(db, &slug)?;
            if one_moment {
                return Ok(Json(content));
            }
            in_snapshot(db, |db| Ok(Json(content_at(db, &slug)?.0)))
        })
        .await
}

/// The live version of the page at `slug`, and whether all of it is from one moment.
fn content_at(db: &mut impl Queryable, slug: &SitePath) -> Result<(Content, bool)> {
    let row: Option<(String, Option<String>)> = db
        .exec_first(
            "SELECT data,(SELECT version FROM live_version WHERE id=1) FROM snapshots WHERE slug=?",
            (slug,),
        )
        .map_err(db_error)?;
    let (raw, version) = row.ok_or_else(ApiError::not_found)?;
    let mut content = parse(&raw)?;
    // One statement sees one moment, so a page that references nothing needs no check.
    let queried = resolve(db, items::View::Live, &mut content)?;
    Ok((content, !queried || live_version(db)? == version))
}

/// The IDs of the items and pages that a page's own fields and components reference.
struct References {
    items: BTreeSet<String>,
    pages: BTreeSet<String>,
}

impl References {
    fn of(content: &Content) -> Self {
        let component_types: HashMap<ComponentTypeId, ComponentType> = content
            .component_types
            .iter()
            .map(|c| (c.id.clone(), c.clone()))
            .collect();
        let page_fields = &content.template.fields;
        Self {
            items: uses::of_page(&content.page, page_fields, &component_types),
            pages: definitions::values_of_kind(
                &content.page,
                page_fields,
                &component_types,
                FieldKind::Page,
            )
            .into_iter()
            .filter(|id| !id.is_empty()) // an unset page field
            .map(String::from)
            .collect(),
        }
    }
}

/// Fills in what is looked up on every read and never stored: the items that
/// `content` reaches, as `view` shows them, and the live pages that it or those
/// items link to. Returns whether that took any query.
pub(crate) fn resolve(
    db: &mut impl Queryable,
    view: items::View,
    content: &mut Content,
) -> Result<bool> {
    let References { items, mut pages } = References::of(content);
    let queried = !items.is_empty() || !pages.is_empty();
    let items = items::resolve(db, view, items)?;
    pages.extend(items::linked_pages(&items));
    content.links = published_links(db, &pages)?;
    content.items = items;
    Ok(queried)
}

/// The current publication of each page in `ids`, sorted by ID. Unpublished
/// pages are left out, so renderers show links to them as plain text.
pub(crate) fn published_links(
    db: &mut impl Queryable,
    ids: &BTreeSet<String>,
) -> Result<Vec<PageLink>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let rows: Vec<(String, String, String)> = db
        .exec(
            format!(
                "SELECT page_id, slug, JSON_UNQUOTE(JSON_EXTRACT(summary, '$.page.title')) FROM snapshots WHERE page_id IN ({marks}) ORDER BY page_id"
            ),
            ids.iter().collect::<Vec<_>>(),
        )
        .map_err(db_error)?;
    rows.into_iter()
        .map(|(id, slug, title)| {
            Ok(PageLink {
                id: id.parse().map_err(ApiError::bad)?,
                slug: slug.parse().map_err(ApiError::bad)?,
                title,
            })
        })
        .collect()
}
