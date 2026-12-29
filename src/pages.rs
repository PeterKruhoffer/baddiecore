//! Page drafts and publication: the admin page handlers, `publish` and its
//! published-path check, unpublishing a page or component, and the public content
//! endpoint that serves snapshots.
use std::collections::{BTreeSet, HashMap, HashSet};

use axum::{
    Extension,
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use mysql::prelude::Queryable;
use serde::Deserialize;

use crate::{
    ApiError, AppState, Audience, Component, ComponentType, ComponentTypeId, Content, Field,
    FieldKind, FieldValue, Fields, Json, Page, PageId, PageLink, Result, SitePath, TemplateId,
    audience::{self, Asked, LIVE_TABLES, Reader},
    auth, cache,
    db::{
        Locked, PAGE_DATA, constraint_error, db_error, in_snapshot, json, live_version, parse,
        require_page,
    },
    definitions::{self, Definitions},
    history::{self, Via},
    items::{self, View},
    live_fields, media, path_id, protected, richtext, schedule, store, trash, uses,
    webhooks::{Event, Webhooks, live_paths},
    workflow::{self, Access},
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
            let audience = audience_above(db, &input.slug)?;
            let page = Page {
                id: PageId::new(),
                title: input.title,
                slug: input.slug,
                aliases: vec![],
                template_id: input.template_id,
                components: vec![],
                seo: Default::default(),
                fields: input.fields,
                audience,
                revision: 1,
                published_revision: None,
            };
            store::save_pages(db, std::slice::from_ref(&page), Some(&access.id))?;
            Ok((StatusCode::CREATED, Json(page)))
        })
        .await
}
#[derive(Deserialize)]
pub(crate) struct NewDuplicate {
    title: String,
    slug: SitePath,
    /// Also duplicates every page below it, each to the same place below `slug`.
    #[serde(default)]
    descendants: bool,
}
/// Copies the saved draft of a page, never its live version, aliases, schedule, review
/// or history. Copies made together link to each other where the originals did.
pub(crate) async fn duplicate_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<NewDuplicate>,
) -> Result<(StatusCode, Json<Page>)> {
    state
        .run_as(editor, move |db, access| {
            let source = require_page(db, &path_id(&id)?)?;
            let mut copies = vec![source.clone()];
            if input.descendants {
                copies.extend(store::pages_below(db, &source.slug)?);
            }
            let mut ids = HashMap::new();
            for page in &mut copies {
                access.page(&page.slug)?;
                page.slug = if page.id == source.id {
                    page.title.clone_from(&input.title);
                    input.slug.clone()
                } else {
                    page.slug.rebase(&source.slug, &input.slug).ok_or_else(|| {
                        ApiError::bad(format!("the copy of {} has no valid path", page.slug))
                    })?
                };
                access.page(&page.slug)?;
                let id = PageId::new();
                ids.insert(std::mem::replace(&mut page.id, id.clone()).to_string(), id);
                page.aliases.clear();
                page.revision = 1;
                page.published_revision = None;
            }
            let definitions = Definitions::load(db, &copies)?;
            for page in &mut copies {
                definitions.relink(page, &ids);
            }
            store::save_pages(db, &copies, Some(&access.id))?;
            Ok((StatusCode::CREATED, Json(copies.swap_remove(0))))
        })
        .await
}
/// The audience of the nearest page above `slug`. A new page starts with it, so that one
/// added to a section for members does not go public by mistake.
fn audience_above(db: &mut impl Queryable, slug: &SitePath) -> Result<Audience> {
    let slug = slug.as_str();
    let above: Vec<&str> = slug
        .match_indices('/')
        .map(|(end, _)| &slug[..end.max(1)])
        .collect();
    let marks = vec!["?"; above.len()].join(",");
    let nearest: Option<Option<String>> = db
        .exec_first(
            format!(
                "SELECT JSON_EXTRACT({PAGE_DATA}, '$.audience') FROM pages WHERE slug IN ({marks}) ORDER BY LENGTH(slug) DESC LIMIT 1"
            ),
            above,
        )
        .map_err(db_error)?;
    stored_audience(nearest.flatten())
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
/// The version that readers see, with links and items as they are now.
pub(crate) async fn read_live(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Content>> {
    state
        .read_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            let mut live = live_content(db, &page.id)?.ok_or_else(ApiError::not_found)?;
            access.page(&live.page.slug)?;
            resolve(db, &View::Live, &Reader::editor(), &mut live)?;
            Ok(Json(live))
        })
        .await
}
/// A whole page draft as a client sends it. What it does not say about who sees the page and its
/// components stays as it is, so that a client that does not know of audiences opens nothing.
pub(crate) struct PageUpdate {
    names_audience: bool,
    /// The components without a `shown_to`. One that is null is for everyone.
    silent: HashSet<String>,
    pub(crate) page: Page,
}
impl<'de> Deserialize<'de> for PageUpdate {
    fn deserialize<D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(input)?;
        let names_audience = raw.get("audience").is_some_and(|a| !a.is_null());
        let silent = raw["components"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|component| component.get("shown_to").is_none())
            .filter_map(|component| component["id"].as_str().map(String::from))
            .collect();
        Ok(Self {
            names_audience,
            silent,
            page: serde_json::from_value(raw).map_err(serde::de::Error::custom)?,
        })
    }
}
impl PageUpdate {
    fn onto(self, old: &Page) -> Page {
        let mut page = self.page;
        if !self.names_audience {
            page.audience = old.audience.clone();
        }
        for component in &mut page.components {
            if self.silent.contains(&component.id)
                && let Some(old) = old.components.iter().find(|c| c.id == component.id)
            {
                component.shown_to = old.shown_to.clone();
                let version_of = component.version_of.take();
                component.version_of = version_of.or_else(|| old.version_of.clone());
            }
        }
        page
    }
}
impl From<Page> for PageUpdate {
    fn from(page: Page) -> Self {
        Self {
            names_audience: true,
            silent: HashSet::new(),
            page,
        }
    }
}
pub(crate) async fn update_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(update): Json<PageUpdate>,
) -> Result<Json<Page>> {
    state
        .run_as(editor, move |db, access| {
            if update.page.id != id.as_str() {
                return Err(ApiError::bad("page id does not match path"));
            }
            let old = require_page(db, &update.page.id)?;
            access.page(&old.slug)?;
            let mut page = update.onto(&old);
            page.published_revision = old.published_revision;
            if page == old {
                // A new revision would cancel a waiting review for nothing.
                return Ok(Json(old));
            }
            Ok(Json(
                relocate(db, &access, vec![(old, page)])?.swap_remove(0),
            ))
        })
        .await
}
/// Collects what is wrong with each page of a set, so that one error can name them all.
pub(crate) struct Failures {
    pages: usize,
    found: Vec<(String, ApiError)>,
}
impl Failures {
    pub(crate) fn among(pages: usize) -> Self {
        let found = Vec::new();
        Self { pages, found }
    }
    /// Keeps an error about the page `name`, and returns any other, such as a lost database.
    pub(crate) fn check<T>(&mut self, name: impl ToString, result: Result<T>) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.0.is_client_error() => {
                self.found.push((name.to_string(), error));
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    pub(crate) fn finish(mut self) -> Result<()> {
        if self.found.is_empty() {
            return Ok(());
        }
        if self.pages == 1 {
            return Err(self.found.swap_remove(0).1);
        }
        let status = self.found[0].1.0;
        let messages: Vec<String> = self
            .found
            .into_iter()
            .map(|(name, ApiError(_, message))| format!("{name}: {message}"))
            .collect();
        Err(ApiError(status, messages.join("; ")))
    }
}
/// Saves drafts, each given as the caller read it under the lock and as it should become, and takes
/// the pages below one that has a new path along. A page that is in `drafts` itself goes to its own
/// path there, and takes the pages below it. Saves all or none, and returns `drafts` first, then
/// the pages below.
pub(crate) fn relocate(
    db: &mut Locked<'_>,
    access: &Access,
    drafts: Vec<(Page, Page)>,
) -> Result<Vec<Page>> {
    let mut failures = Failures::among(drafts.len());
    let mut moves: Vec<(SitePath, SitePath)> = Vec::new();
    let mut seen: HashSet<PageId> = HashSet::new();
    let mut changed = Vec::with_capacity(drafts.len());
    let mut moved: HashSet<PageId> = HashSet::new();
    for (old, mut page) in drafts {
        if !seen.insert(page.id.clone()) {
            return Err(ApiError::bad("a page is listed twice"));
        }
        failures.check(&old.slug, may_save(access, &old, &page))?;
        page.published_revision = old.published_revision;
        page.revision += 1;
        if old.slug != page.slug {
            moved.insert(page.id.clone());
        }
        moves.push((old.slug, page.slug.clone()));
        changed.push(page);
    }
    failures.finish()?;
    // The nearest page above decides, so look at the longest path first.
    moves.sort_by_key(|(from, _)| std::cmp::Reverse(from.as_str().len()));
    let mut below = Vec::new();
    for (from, to) in &moves {
        if from != to {
            below.extend(store::pages_below(db, from)?);
        }
    }
    let mut failures = Failures::among(below.len());
    for mut page in below {
        if !seen.insert(page.id.clone()) {
            continue;
        }
        let Some((from, to)) = moves
            .iter()
            .find(|(from, _)| page.slug.is_descendant_of(from))
            .filter(|(from, to)| from != to)
        else {
            continue;
        };
        access.page(&page.slug)?;
        let path = page
            .slug
            .rebase(from, to)
            .ok_or_else(|| ApiError::bad("moving it would give it an invalid path"));
        let Some(path) = failures.check(&page.slug, path)? else {
            continue;
        };
        access.page(&path)?;
        page.slug = path;
        page.revision += 1;
        moved.insert(page.id.clone());
        changed.push(page);
    }
    failures.finish()?;
    keep_live_addresses(db, &moved, &mut changed)?;
    let mut failures = Failures::among(changed.len());
    // A page that moves too leaves its path free.
    let moving: HashSet<&str> = changed.iter().map(|page| page.id.as_str()).collect();
    let mut paths = HashSet::new();
    for page in &changed {
        // `save_pages` checks that a page that stays still has its path.
        let owner: Option<String> = if moved.contains(&page.id) {
            db.exec_first("SELECT page_id FROM page_paths WHERE path=?", (&page.slug,))
                .map_err(db_error)?
        } else {
            None
        };
        if !paths.insert(&page.slug) {
            let twice = ApiError::conflict("two of these pages would get this path");
            failures.check::<()>(&page.slug, Err(twice))?;
        } else if owner.is_some_and(|id| !moving.contains(id.as_str())) {
            let taken = ApiError::conflict("a page or alias already uses this path");
            failures.check::<()>(&page.slug, Err(taken))?;
        }
    }
    failures.finish()?;
    store::save_pages(db, &changed, Some(&access.id))?;
    Ok(changed)
}

/// Gives each of `moved` its live path as an alias, so that publishing the move keeps the old
/// address working. So does the path of a scheduled version, which may go live before the move. A path that another draft has taken stays with that page, and a page that
/// returns to an old address no longer needs the alias for it.
fn keep_live_addresses(
    db: &mut impl Queryable,
    moved: &HashSet<PageId>,
    changed: &mut [Page],
) -> Result<()> {
    let slugs: HashSet<SitePath> = changed.iter().map(|page| page.slug.clone()).collect();
    let ids: HashSet<PageId> = changed.iter().map(|page| page.id.clone()).collect();
    for page in changed.iter_mut().filter(|page| moved.contains(&page.id)) {
        let slug = page.slug.clone();
        page.aliases.retain(|alias| *alias != slug);
        let addresses: Vec<(String, Option<String>)> = db
            .exec(
                "SELECT a.path,p.page_id FROM (SELECT slug AS path FROM snapshots WHERE page_id=? UNION SELECT slug FROM member_snapshots WHERE page_id=? UNION SELECT JSON_VALUE(data,'$.page.slug') FROM scheduled_publications WHERE page_id=?) a LEFT JOIN page_paths p ON p.path=a.path",
                (&page.id, &page.id, &page.id),
            )
            .map_err(db_error)?;
        for (address, owner) in addresses {
            let address: SitePath = address.parse().map_err(ApiError::bad)?;
            let taken = slugs.contains(&address)
                || owner.is_some_and(|owner| !ids.iter().any(|id| *id == owner.as_str()));
            if !taken && !page.aliases.contains(&address) {
                page.aliases.push(address);
            }
        }
    }
    Ok(())
}
/// Whether the member may replace the stored draft `old` with `new`.
fn may_save(access: &Access, old: &Page, new: &Page) -> Result<()> {
    access.page(&old.slug)?;
    access.page(&new.slug)?;
    let old_aliases: HashSet<_> = old.aliases.iter().collect();
    let new_aliases: HashSet<_> = new.aliases.iter().collect();
    for path in old_aliases.symmetric_difference(&new_aliases) {
        access.page(path)?;
    }
    if new.revision != old.revision {
        return Err(ApiError::stale_revision());
    }
    if new.slug != old.slug && old.slug == SitePath::root() {
        return Err(ApiError::bad("the root page cannot be moved"));
    }
    if new.slug.is_descendant_of(&old.slug) {
        return Err(ApiError::bad("a page cannot move into its own subtree"));
    }
    Ok(())
}
#[derive(Deserialize)]
pub(crate) struct Revision {
    pub(crate) revision: i64,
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
                return Err(ApiError::stale_revision());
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
            let page = require_page(db, &path_id(&id)?)?;
            Ok(Json(unpublish(db, &hooks, &access, page)?))
        })
        .await
}
pub(crate) fn unpublish(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    access: &Access,
    page: Page,
) -> Result<Page> {
    let id = &page.id;
    access.page(&page.slug)?;
    db.exec_drop("DELETE FROM scheduled_publications WHERE page_id=?", (id,))
        .map_err(db_error)?;
    uses::clear(db, uses::Source::Page(id), uses::State::Schedule)?;
    let Some(live) = live_content(db, id)? else {
        return Ok(page);
    };
    access.page(&live.page.slug)?;
    take_offline(db, hooks, &live, &access.id, None)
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
/// The whole version that is live, with what only some visitors see.
pub(crate) fn live_content(db: &mut impl Queryable, id: &PageId) -> Result<Option<Content>> {
    let raw: Option<String> = db
        .exec_first(
            "SELECT COALESCE((SELECT data FROM full_versions f WHERE f.page_id=s.page_id),data) FROM snapshots s WHERE page_id=? UNION ALL SELECT data FROM member_snapshots WHERE page_id=?",
            (id, id),
        )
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
    for table in LIVE_TABLES.into_iter().chain(["route_aliases"]) {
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
                return Err(ApiError::stale_revision());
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
            store::save_pages(db, std::slice::from_ref(&page), Some(&access.id))?;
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
                let table = live.page.audience.live_table();
                db.exec_drop(
                    format!("UPDATE {table} SET data=? WHERE page_id=?"),
                    (stored_version(&live)?, &id),
                )
                .map_err(db_error)?;
                keep_full_version(db, &live)?;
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
                let mut scheduled = audience::of_stored(db, &data)?;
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
    drop_unused(content);
}

/// Leaves only what `reader` sees in a version that they may read.
pub(crate) fn keep_for(content: &mut Content, reader: &Reader) {
    if !content.page.is_same_for_all() {
        content.page.keep_for(reader);
        drop_unused(content);
    }
}

/// The JSON for the version's row in `snapshots` or `member_snapshots`. Everyone can get what
/// is in `snapshots`, so it holds nothing that only some visitors see.
fn stored_version(live: &Content) -> Result<String> {
    if !live.page.audience.is_public() || live.page.is_same_for_all() {
        return json(live);
    }
    let mut public = live.clone();
    keep_for(&mut public, &Reader::default());
    json(&public)
}

/// Stores the whole version beside its row in `snapshots`, if that row lacks something.
fn keep_full_version(db: &mut Locked<'_>, live: &Content) -> Result<()> {
    let id = &live.page.id;
    db.exec_drop("DELETE FROM full_versions WHERE page_id=?", (id,))
        .map_err(db_error)?;
    if live.page.audience.is_public() && !live.page.is_same_for_all() {
        db.exec_drop(
            "INSERT INTO full_versions(page_id,data) VALUES(?,?)",
            (id, json(live)?),
        )
        .map_err(db_error)?;
    }
    Ok(())
}

/// Drops the component types and media that no component left on the page uses.
fn drop_unused(content: &mut Content) {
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
                "SELECT 1 FROM snapshots WHERE slug=? AND page_id<>? UNION ALL SELECT 1 FROM member_snapshots WHERE slug=? AND page_id<>? UNION ALL SELECT 1 FROM route_aliases WHERE slug=? AND page_id<>?",
                (path, &page.id, path, &page.id, path, &page.id),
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
/// Publishes one version and returns the current draft, which a scheduled version may predate.
/// See `publish_all`.
pub(crate) fn publish(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    version: Content,
    release: Release<'_>,
) -> Result<Page> {
    Ok(publish_all(db, hooks, vec![version], &release)?.swap_remove(0))
}
/// Publishes current drafts, all or none. Callers check their revisions.
pub(crate) fn publish_together(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    access: &Access,
    drafts: Vec<Page>,
) -> Result<Vec<Page>> {
    access.admin()?;
    let mut failures = Failures::among(drafts.len());
    let mut versions = Vec::with_capacity(drafts.len());
    for page in drafts {
        let path = page.slug.clone();
        versions.extend(failures.check(path, workflow::current_content(db, page))?);
    }
    failures.finish()?;
    let release = Release {
        by: &access.id,
        via: Via::Publish,
        at: schedule::now(),
        unpublish_at: None,
    };
    publish_all(db, hooks, versions, &release)
}
/// What a page's live version leaves to the one that replaces it.
struct Replaced {
    paths: Vec<String>,
    expiry: Option<schedule::Expiry>,
}
/// Puts versions of different pages live, all or none, and returns their current drafts.
/// They may take over each other's paths, as after a move or a swap. Callers build and
/// validate them within this same locked transaction.
pub(crate) fn publish_all(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    versions: Vec<Content>,
    release: &Release<'_>,
) -> Result<Vec<Page>> {
    let mut replaced = Vec::with_capacity(versions.len());
    for version in &versions {
        let id = &version.page.id;
        replaced.push(Replaced {
            paths: live_paths(db, id)?,
            expiry: schedule::expiry(db, id)?,
        });
    }
    // Never use an upsert instead: a conflicting slug belongs to another page.
    for version in &versions {
        for table in LIVE_TABLES.into_iter().chain(["route_aliases"]) {
            db.exec_drop(
                format!("DELETE FROM {table} WHERE page_id=?"),
                (&version.page.id,),
            )
            .map_err(db_error)?;
        }
    }
    let mut failures = Failures::among(versions.len());
    for version in &versions {
        let free = check_published_paths(db, &version.page);
        failures.check(&version.page.slug, free)?;
    }
    failures.finish()?;
    versions
        .into_iter()
        .zip(replaced)
        .map(|(version, replaced)| go_live(db, hooks, version, replaced, release))
        .collect()
}
/// Records the publication in the page history, and queues its webhook delivery.
fn go_live(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    mut snapshot: Content,
    replaced: Replaced,
    release: &Release<'_>,
) -> Result<Page> {
    snapshot.page.published_revision = Some(snapshot.page.revision);
    let page = &snapshot.page;
    let mut paths = replaced.paths;
    paths.push(page.slug.to_string());
    paths.extend(page.aliases.iter().map(ToString::to_string));
    let mut event = Event::new("page.published", &page.id, paths);
    event.revision = Some(page.revision);
    event.slug = Some(page.slug.to_string());
    hooks.enqueue(db, event)?;
    let draft = store::mark_published(db, &page.id, Some(page.revision))?;
    // A newer publication supersedes any pending schedule for this page. A move only gives the
    // live version another address; see moves.
    if release.via != Via::Move {
        db.exec_drop(
            "DELETE FROM scheduled_publications WHERE page_id=?",
            (&page.id,),
        )
        .map_err(db_error)?;
        uses::clear(db, uses::Source::Page(&page.id), uses::State::Schedule)?;
    }
    // An expiry due before this version is only about the version it replaces.
    let expiry = match release.unpublish_at {
        Some(unpublish_at) => Some((unpublish_at, release.by.to_string())),
        None => replaced
            .expiry
            .filter(|current| current.unpublish_at > release.at)
            .map(|current| (current.unpublish_at, current.set_by)),
    };
    let (unpublish_at, expiry_set_by) = expiry.clone().unzip();
    db.exec_drop(
        if page.audience.is_public() {
            // `older_server` is NULL, because this server may publish what the draft no longer says.
            "INSERT INTO snapshots(page_id,slug,data,unpublish_at,expiry_set_by,older_server,indexed) VALUES(?,?,?,?,?,NULL,TRUE)"
        } else {
            "INSERT INTO member_snapshots(page_id,slug,data,unpublish_at,expiry_set_by) VALUES(?,?,?,?,?)"
        },
        (
            &page.id,
            &page.slug,
            stored_version(&snapshot)?,
            unpublish_at,
            expiry_set_by,
        ),
    )
    .map_err(constraint_error)?;
    if page.audience.is_public() {
        live_fields::add(db, &page.id, &page.slug, &page.template_id, &page.fields)?;
    }
    keep_full_version(db, &snapshot)?;
    cache::clear(db)?;
    uses::replace_content(db, uses::State::Live, &snapshot)?;
    for alias in &page.aliases {
        db.exec_drop(
            "INSERT INTO route_aliases(slug,page_id) VALUES(?,?)",
            (alias, &page.id),
        )
        .map_err(constraint_error)?;
    }
    let mut entry = history::Entry::new(&snapshot, history::Event::Published, release.by);
    entry.via = Some(release.via.clone());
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
            let page = require_page(db, &path_id(&id)?)?;
            move_to_trash(db, &hooks, &access, &[page])?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

/// Deletes the pages, which takes them off the live site and frees their paths, and keeps
/// their drafts in the trash. All or none.
pub(crate) fn move_to_trash(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    access: &Access,
    pages: &[Page],
) -> Result<()> {
    access.admin()?;
    let mut live = Vec::with_capacity(pages.len());
    for page in pages {
        live.push(live_paths(db, &page.id)?);
    }
    store::delete_pages(db, pages)?;
    for (page, paths) in pages.iter().zip(live) {
        let id = &page.id;
        trash::keep_page(db, page, &access.id)?;
        let entry = history::Entry::of(page, history::Event::Deleted, &access.id);
        history::record(db, &entry, None)?;
        if !paths.is_empty() {
            hooks.enqueue(db, Event::new("page.unpublished", id, paths))?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub(crate) struct SiteQuery {
    slug: String,
}

/// The built-in site's `/api/content`, where a page for members does not exist.
pub(crate) async fn site_content(
    State(state): State<AppState>,
    Query(query): Query<SiteQuery>,
) -> Result<Response> {
    published_content(&state, &query.slug, Reader::default()).await
}

#[derive(Deserialize)]
pub(crate) struct ContentQuery {
    slug: String,
    #[serde(flatten)]
    asked: Asked,
}

/// The headless `/content`. Without `audience=members`, a page for members is a 404 that says
/// why, so an app that does not know of audiences cannot show it.
pub(crate) async fn headless_content(
    State(state): State<AppState>,
    Query(query): Query<ContentQuery>,
) -> Result<Response> {
    let found = published_content(&state, &query.slug, query.asked.reader()?).await;
    if !matches!(found, Err(ApiError(StatusCode::NOT_FOUND, _))) {
        return found;
    }
    let closed: Option<String> = state
        .db
        .read(move |db| {
            db.exec_first(
                "SELECT JSON_EXTRACT(summary,'$.page.audience') FROM member_snapshots WHERE slug=?",
                (query.slug,),
            )
            .map_err(db_error)
        })
        .await?;
    let Some(audience) = closed else {
        return found;
    };
    let audience: Audience = parse(&audience)?;
    let error = "this page is not for everyone; check the visitor's sign-in and request it with audience=members and their groups";
    let body = serde_json::json!({"error": error, "audience": audience});
    Ok((StatusCode::NOT_FOUND, Json(body)).into_response())
}

async fn published_content(state: &AppState, slug: &str, reader: Reader) -> Result<Response> {
    let slug: SitePath = slug.parse().map_err(ApiError::bad)?;
    state
        .db
        .read(move |db| {
            if let Some((content, true)) = content_at(db, &slug, &reader)? {
                return Ok(Json(content).into_response());
            }
            // A page may return to an old address between two queries, so one moment decides.
            in_snapshot(db, |db| {
                if let Some((content, _)) = content_at(db, &slug, &reader)? {
                    return Ok(Json(content).into_response());
                }
                let Some(moved_to) = alias_target(db, &slug, &reader)? else {
                    return Err(ApiError::not_found());
                };
                let body = serde_json::json!({"error": "not found", "moved_to": moved_to});
                Ok((StatusCode::NOT_FOUND, Json(body)).into_response())
            })
        })
        .await
}

/// The published path of the page that `path` is a live alias of, if `reader` may read it.
pub(crate) fn alias_target(
    db: &mut impl Queryable,
    path: &SitePath,
    reader: &Reader,
) -> Result<Option<String>> {
    let selects: Vec<String> = reader
        .live_tables()
        .iter()
        .map(|table| {
            format!("SELECT s.slug,JSON_EXTRACT(s.summary,'$.page.audience') FROM route_aliases a JOIN {table} s ON s.page_id=a.page_id WHERE a.slug=?")
        })
        .collect();
    let found: Option<(String, Option<String>)> = db
        .exec_first(selects.join(" UNION ALL "), vec![path; selects.len()])
        .map_err(db_error)?;
    let Some((slug, audience)) = found else {
        return Ok(None);
    };
    Ok(reader.may_read(&stored_audience(audience)?).then_some(slug))
}

/// The audience in a live version. Versions from before audiences have none, and are public.
pub(crate) fn stored_audience(raw: Option<String>) -> Result<Audience> {
    raw.map_or(Ok(Audience::Public), |raw| parse(&raw))
}

/// The live version of the page at `slug`, and whether all of it is from one moment.
fn content_at(
    db: &mut impl Queryable,
    slug: &SitePath,
    reader: &Reader,
) -> Result<Option<(Content, bool)>> {
    let selects: Vec<String> = reader
        .live_tables()
        .iter()
        .map(|table| {
            {
                let data = if reader.is_member && *table == "snapshots" {
                    "COALESCE((SELECT data FROM full_versions f WHERE f.page_id=snapshots.page_id),data)"
                } else {
                    "data"
                };
                format!("SELECT {data},(SELECT version FROM live_version WHERE id=1) FROM {table} WHERE slug=?")
            }
        })
        .collect();
    let row: Option<(String, Option<String>)> = db
        .exec_first(selects.join(" UNION ALL "), vec![slug; selects.len()])
        .map_err(db_error)?;
    let Some((raw, version)) = row else {
        return Ok(None);
    };
    let mut content: Content = parse(&raw)?;
    if !reader.may_read(&content.page.audience) {
        return Ok(None);
    }
    keep_for(&mut content, reader);
    // One statement sees one moment, so a page that references nothing needs no check.
    let mut queried = resolve(db, &View::Live, reader, &mut content)?;
    follow_all_links(&mut content, &View::Live);
    queried |= hide_links(db, reader, &mut content)?;
    let one_moment = !queried || live_version(db)? == version;
    Ok(Some((content, one_moment)))
}

/// `audience::hide_links` in everything that `content` holds.
pub(crate) fn hide_links(
    db: &mut impl Queryable,
    reader: &Reader,
    content: &mut Content,
) -> Result<bool> {
    let page = &mut content.page;
    let mut values: Vec<&mut Fields> = std::iter::once(&mut page.fields)
        .chain(page.components.iter_mut().map(|c| &mut c.fields))
        .chain(content.items.iter_mut().map(|item| &mut item.fields))
        .collect();
    audience::hide_links(db, reader, &mut values)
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
        let mut pages = BTreeSet::new();
        definitions::visit_page(
            &content.page,
            page_fields,
            &component_types,
            |field, value| {
                pages.extend(linked_in(field, value));
            },
        );
        Self {
            items: uses::of_page(&content.page, page_fields, &component_types),
            pages,
        }
    }
}

/// Fills in what is looked up on every read and never stored: the items that
/// `content` reaches, as `view` shows them, and the live pages that it or those
/// items link to, as far as `reader` may read them. Returns whether that took any query.
pub(crate) fn resolve(
    db: &mut impl Queryable,
    view: &View,
    reader: &Reader,
    content: &mut Content,
) -> Result<bool> {
    let References { items, mut pages } = References::of(content);
    let queried = !items.is_empty() || !pages.is_empty();
    let items = items::resolve(db, view, items)?;
    pages.extend(items::linked_pages(&items));
    content.links = published_links(db, reader, &pages)?;
    content.items = items;
    let of_items = content.items.iter_mut().flat_map(|item| &mut item.media);
    let checked = protected::refresh(db, content.media.iter_mut().chain(of_items))?;
    Ok(queried || checked)
}

/// Page IDs that one value links to: what a page or pages field holds, and the pages that links in
/// rich text name.
pub(crate) fn linked_in(field: &Field, value: &FieldValue) -> Vec<String> {
    match (field.kind, value.as_str()) {
        (FieldKind::Richtext, Some(text)) => richtext::linked_pages(text),
        _ => definitions::page_ids(field, value)
            .map(String::from)
            .collect(),
    }
}

/// Points the links in rich text that name a page at where the page is live now, in the values
/// that a reader gets. Readers get links to other pages as plain text; the editing preview
/// keeps them, so a link does not vanish while an editor works on both pages.
pub(crate) fn follow_links(fields: &[Field], values: &mut Fields, live: &[PageLink], view: &View) {
    for field in fields {
        match values.get_mut(&field.name) {
            Some(FieldValue::Text(text)) if field.kind == FieldKind::Richtext => {
                if let Some(followed) = richtext::follow_pages(text, live, *view == View::Draft) {
                    *text = followed;
                }
            }
            Some(FieldValue::Entries(entries)) => {
                for entry in entries {
                    follow_links(&field.fields, entry, live, view);
                }
            }
            _ => {}
        }
    }
}

/// `follow_links` in everything that `content` holds. History leaves it out, because a restored
/// version must keep the links that lead to no live page today.
pub(crate) fn follow_all_links(content: &mut Content, view: &View) {
    let Content {
        page,
        template,
        component_types,
        links,
        items,
        ..
    } = content;
    follow_links(&template.fields, &mut page.fields, links, view);
    for component in &mut page.components {
        if let Some(kind) = component_types
            .iter()
            .find(|kind| kind.id == component.type_id)
        {
            follow_links(&kind.fields, &mut component.fields, links, view);
        }
    }
    for item in items {
        follow_links(&item.definitions, &mut item.fields, links, view);
    }
}

/// The current publication of each page in `ids`, sorted by ID. Unpublished
/// pages, and pages that `reader` may not read, are left out, so renderers show links to
/// them as plain text.
pub(crate) fn published_links(
    db: &mut impl Queryable,
    reader: &Reader,
    ids: &BTreeSet<String>,
) -> Result<Vec<PageLink>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let mut links = Vec::new();
    for table in reader.live_tables() {
        let rows: Vec<(String, String, String, Option<String>)> = db
            .exec(
                format!(
                    "SELECT page_id, slug, JSON_UNQUOTE(JSON_EXTRACT(summary, '$.page.title')), JSON_EXTRACT(summary, '$.page.audience') FROM {table} WHERE page_id IN ({marks}) ORDER BY page_id"
                ),
                ids.iter().collect::<Vec<_>>(),
            )
            .map_err(db_error)?;
        for (id, slug, title, audience) in rows {
            let audience = stored_audience(audience)?;
            if !reader.may_read(&audience) {
                continue;
            }
            links.push(PageLink {
                id: id.parse().map_err(ApiError::bad)?,
                slug: slug.parse().map_err(ApiError::bad)?,
                title,
                audience,
            });
        }
    }
    links.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    Ok(links)
}
