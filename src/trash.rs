//! Deleted pages and shared items, kept until an administrator restores them or
//! deletes them permanently. A deleted page gives up its paths, live version,
//! schedule and review at once, and only its draft and history wait here. What has
//! no trash of its own, such as media and templates, stays while something here uses it.
use std::collections::{HashMap, HashSet};

use axum::{
    Extension,
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, Audience, Item, ItemId, ItemTypeId, Json, Page, PageId, Result, SitePath,
    auth,
    db::{Locked, db_error, json, load_matching, parse},
    definitions::DefinitionKind,
    history, item_admin, items, path_id, schedule, store,
    validation::Definitions,
};

mod leave_out;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Page,
    Item,
}

impl Kind {
    /// The stored kinds: usually the first, and for a page the one that `page_key` gives.
    fn keys(self) -> [&'static str; 3] {
        match self {
            Self::Page => ["page", "members", "groups"],
            Self::Item => ["item", "item", "item"],
        }
    }
}

/// The stored kind of a page. Servers from before audiences know only `page`, and those from
/// before groups and component versions also `members`. Neither lists a kind that it does not
/// know, so it cannot restore a page and lose who sees what.
fn page_key(page: &Page) -> &'static str {
    match page.audience {
        Audience::Groups(_) => "groups",
        _ if !page.is_same_for_all() => "groups",
        Audience::Members => "members",
        Audience::Public => "page",
    }
}

pub(crate) fn keep_page(db: &mut Locked<'_>, page: &Page, by: &str) -> Result<()> {
    keep(db, Kind::Page, page_key(page), page.id.as_str(), page, by)
}

pub(crate) fn keep_item(db: &mut Locked<'_>, item: &Item, by: &str) -> Result<()> {
    keep(db, Kind::Item, "item", item.id.as_str(), item, by)
}

/// Keeps a draft that the caller has just deleted in this transaction.
fn keep(
    db: &mut Locked<'_>,
    kind: Kind,
    key: &str,
    id: &str,
    draft: &impl Serialize,
    by: &str,
) -> Result<()> {
    remove(db, kind, id)?;
    db.exec_drop(
        "INSERT INTO trash(kind,id,data,deleted_by,deleted_at) VALUES(?,?,?,?,?)",
        (key, id, json(draft)?, by, schedule::now()),
    )
    .map_err(db_error)
}

struct Kept<T> {
    draft: T,
    deleted_by: String,
    deleted_at: i64,
}

/// Everything of `kind`, latest deletion first.
fn load<T: serde::de::DeserializeOwned>(
    db: &mut impl Queryable,
    kind: Kind,
) -> Result<Vec<Kept<T>>> {
    let rows: Vec<(String, String, i64)> = db
        .exec(
            "SELECT data,deleted_by,deleted_at FROM trash WHERE kind IN (?,?,?) ORDER BY deleted_at DESC,id",
            kind.keys().to_vec(),
        )
        .map_err(db_error)?;
    rows.into_iter()
        .map(|(data, deleted_by, deleted_at)| {
            Ok(Kept {
                draft: parse(&data)?,
                deleted_by,
                deleted_at,
            })
        })
        .collect()
}

/// The pages in the trash that not everyone may see all of. A package may bring one back
/// without saying who sees what.
pub(crate) fn restricted_pages(db: &mut impl Queryable) -> Result<Vec<Page>> {
    load_matching(
        db,
        "SELECT data FROM trash WHERE kind IN ('members','groups')",
        |_| true,
    )
}

fn take(db: &mut Locked<'_>, kind: Kind, id: &str) -> Result<()> {
    remove(db, kind, id)?;
    if db.affected_rows() == 0 {
        return Err(ApiError::not_found());
    }
    Ok(())
}

fn remove(db: &mut Locked<'_>, kind: Kind, id: &str) -> Result<()> {
    let [a, b, c] = kind.keys();
    db.exec_drop(
        "DELETE FROM trash WHERE kind IN (?,?,?) AND id=?",
        (a, b, c, id),
    )
    .map_err(db_error)
}

/// Names what in the trash uses a definition, for errors.
pub(crate) fn users_of_definition(
    db: &mut impl Queryable,
    kind: DefinitionKind,
    id: &str,
) -> Result<Vec<String>> {
    if matches!(kind, DefinitionKind::ItemType) {
        let items = load::<Item>(db, Kind::Item)?.into_iter().map(|k| k.draft);
        return Ok(items
            .filter(|item| item.type_id == id)
            .map(|i| item_label(&i.name))
            .collect());
    }
    let pages = load::<Page>(db, Kind::Page)?.into_iter().map(|k| k.draft);
    Ok(pages
        .filter(|page| match kind {
            DefinitionKind::Template => page.template_id == id,
            _ => page.components.iter().any(|c| c.type_id == id),
        })
        .map(|page| page_label(&page.slug))
        .collect())
}

/// Names what in the trash uses the media `id`, for errors. Its ID is a UUID, so no other
/// text matches it.
pub(crate) fn users_of_media(db: &mut impl Queryable, id: &str) -> Result<Vec<String>> {
    let mut users = Vec::new();
    let rows: Vec<(String, String)> = db
        .exec(
            "SELECT kind,data FROM trash WHERE INSTR(data,?)>0 ORDER BY kind,id",
            (id,),
        )
        .map_err(db_error)?;
    for (kind, data) in rows {
        users.push(if Kind::Page.keys().contains(&kind.as_str()) {
            page_label(&parse::<Page>(&data)?.slug)
        } else {
            item_label(&parse::<Item>(&data)?.name)
        });
    }
    Ok(users)
}

/// Only a push from Git deletes a definition that something in the trash uses.
fn definition_gone(error: ApiError) -> ApiError {
    if error.0 != StatusCode::NOT_FOUND {
        return error;
    }
    ApiError::conflict(
        "its template or one of its types was deleted through Git; push it again to restore this",
    )
}

fn page_label(slug: &SitePath) -> String {
    format!("page {slug} in the trash")
}

fn item_label(name: &str) -> String {
    format!("item {name} in the trash")
}

#[derive(Serialize)]
pub(crate) struct Trash {
    pages: Vec<TrashedPage>,
    items: Vec<TrashedItem>,
}
#[derive(Serialize)]
struct TrashedPage {
    id: PageId,
    title: String,
    slug: SitePath,
    audience: Audience,
    /// Whether it was live when it was deleted.
    was_live: bool,
    deleted_by: String,
    deleted_at: i64,
}
#[derive(Serialize)]
struct TrashedItem {
    id: ItemId,
    name: String,
    type_id: ItemTypeId,
    was_live: bool,
    deleted_by: String,
    deleted_at: i64,
}

pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<Trash>> {
    state
        .read_as(editor, move |db, access| {
            access.admin()?;
            let pages = load::<Page>(db, Kind::Page)?.into_iter();
            let items = load::<Item>(db, Kind::Item)?.into_iter();
            Ok(Json(Trash {
                pages: pages
                    .map(|kept| TrashedPage {
                        id: kept.draft.id,
                        title: kept.draft.title,
                        slug: kept.draft.slug,
                        audience: kept.draft.audience,
                        was_live: kept.draft.published_revision.is_some(),
                        deleted_by: kept.deleted_by,
                        deleted_at: kept.deleted_at,
                    })
                    .collect(),
                items: items
                    .map(|kept| TrashedItem {
                        id: kept.draft.id,
                        name: kept.draft.name,
                        type_id: kept.draft.type_id,
                        was_live: kept.draft.published_revision.is_some(),
                        deleted_by: kept.deleted_by,
                        deleted_at: kept.deleted_at,
                    })
                    .collect(),
            }))
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct Restore {
    #[serde(flatten)]
    target: Target,
    /// The `left_out` that the caller has seen. What a restore leaves out is gone for good.
    #[serde(default)]
    left_out: Vec<String>,
}

/// Where a page is restored to.
#[derive(Deserialize)]
pub(crate) struct Target {
    /// None restores it to the path it had.
    #[serde(default)]
    slug: Option<SitePath>,
    /// Also restores the pages in the trash that were below it, each to the same place.
    #[serde(default)]
    descendants: bool,
}

/// What restoring a page would do now.
#[derive(Serialize)]
pub(crate) struct PageRestore {
    /// The drafts, the page itself first.
    pages: Vec<Page>,
    /// Their paths that a page or alias uses now. The restore fails until there are none.
    taken: Vec<SitePath>,
    /// What cannot come back, such as a link to a page that is gone.
    left_out: Vec<String>,
}

fn plan_page(db: &mut impl Queryable, id: &PageId, target: Target) -> Result<PageRestore> {
    let kept: Vec<Page> = load::<Page>(db, Kind::Page)?
        .into_iter()
        .map(|kept| kept.draft)
        .collect();
    let page = kept
        .iter()
        .find(|page| page.id == *id)
        .ok_or_else(ApiError::not_found)?;
    let (old, new) = (&page.slug, target.slug.as_ref().unwrap_or(&page.slug));
    let mut pages = vec![Page {
        slug: new.clone(),
        ..page.clone()
    }];
    if target.descendants {
        // Two deleted pages may have had the same path. The latest one comes first.
        let mut seen = HashSet::new();
        for page in &kept {
            if page.slug.is_descendant_of(old) && page.id != *id && seen.insert(&page.slug) {
                let slug = page.slug.rebase(old, new).ok_or_else(|| {
                    ApiError::bad(format!("{} would get an invalid path", page.slug))
                })?;
                pages.push(Page {
                    slug,
                    ..page.clone()
                });
            }
        }
        pages[1..].sort_by(|a, b| a.slug.cmp(&b.slug));
    }
    let mut left_out = Vec::new();
    let mut taken = Vec::new();
    let mut claimed: HashSet<SitePath> = pages.iter().map(|page| page.slug.clone()).collect();
    let definitions = Definitions::load(db, &pages).map_err(definition_gone)?;
    for page in &mut pages {
        let exists: Option<i64> = db
            .exec_first("SELECT 1 FROM pages WHERE id=?", (&page.id,))
            .map_err(db_error)?;
        if exists.is_some() {
            return Err(ApiError::conflict(format!(
                "a package has already brought back {}; delete the one in the trash permanently",
                page.title
            )));
        }
        if !store::path_is_free(db, &page.slug)? {
            taken.push(page.slug.clone());
        }
        let mut aliases = Vec::new();
        for alias in std::mem::take(&mut page.aliases) {
            if store::alias_is_free(db, &alias)? && claimed.insert(alias.clone()) {
                aliases.push(alias);
            } else {
                left_out.push(format!(
                    "{}: alias {alias}, which is now in use",
                    page.title
                ));
            }
        }
        page.aliases = aliases;
        // A page that was open somewhere when it was deleted must not save over this one.
        page.revision += 1;
        page.published_revision = None;
        definitions.leave_out_missing(page, &mut left_out);
        definitions
            .validate(page)
            .map_err(|error| ApiError(error.0, format!("{}: {}", page.title, error.1)))?;
    }
    Ok(PageRestore {
        pages,
        taken,
        left_out,
    })
}

/// Shows what `restore_page` would do, and changes nothing.
pub(crate) async fn check_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Query(target): Query<Target>,
) -> Result<Json<PageRestore>> {
    state
        .read_as(editor, move |db, access| {
            access.admin()?;
            plan_page(db, &path_id(&id)?, target).map(Json)
        })
        .await
}

/// Brings a page back as an unpublished draft with its history. Never its live version or
/// schedule: what readers see, and when, is decided again.
pub(crate) async fn restore_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Restore>,
) -> Result<Json<PageRestore>> {
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let plan = plan_page(db, &path_id(&id)?, input.target)?;
            if plan.left_out != input.left_out {
                return Err(ApiError::conflict(format!(
                    "confirm what cannot come back: {}",
                    if plan.left_out.is_empty() {
                        "nothing is left out now".into()
                    } else {
                        plan.left_out.join("; ")
                    }
                )));
            }
            store::save_pages(db, &plan.pages, Some(&access.id))?;
            for page in &plan.pages {
                take(db, Kind::Page, page.id.as_str())?;
                let entry = history::Entry::of(page, history::Event::Restored, &access.id);
                history::record(db, &entry, None)?;
            }
            Ok(Json(plan))
        })
        .await
}

#[derive(Serialize)]
pub(crate) struct ItemRestore {
    item: Item,
    left_out: Vec<String>,
}

fn plan_item(db: &mut impl Queryable, id: &str) -> Result<ItemRestore> {
    let mut item = load::<Item>(db, Kind::Item)?
        .into_iter()
        .map(|kept| kept.draft)
        .find(|item| item.id == *id)
        .ok_or_else(ApiError::not_found)?;
    let exists: Option<i64> = db
        .exec_first("SELECT 1 FROM items WHERE id=?", (id,))
        .map_err(db_error)?;
    if exists.is_some() {
        return Err(ApiError::conflict(format!(
            "a package has already brought back {}; delete the one in the trash permanently",
            item.name
        )));
    }
    let kind = items::require_type(db, &item.type_id).map_err(definition_gone)?;
    let types = HashMap::from([(kind.id.clone(), kind.clone())]);
    let definitions = Definitions::load_for_items(db, std::slice::from_ref(&item), &types)?;
    let mut left_out = Vec::new();
    definitions.leave_out_missing_values(&kind.fields, &mut item.fields, &item.name, &mut left_out);
    item.revision += 1;
    item.published_revision = None;
    Ok(ItemRestore { item, left_out })
}

pub(crate) async fn check_item(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<ItemRestore>> {
    state
        .read_as(editor, move |db, access| {
            access.admin()?;
            plan_item(db, &id).map(Json)
        })
        .await
}

pub(crate) async fn restore_item(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<ItemRestore>> {
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let plan = plan_item(db, &id)?;
            items::save_items(db, std::slice::from_ref(&plan.item), &[])?;
            take(db, Kind::Item, &id)?;
            item_admin::record_event(db, &plan.item, history::Event::Restored, &access.id)?;
            Ok(Json(plan))
        })
        .await
}

/// Deletes a draft in the trash for good, with its history. The history stays when a package
/// has brought the same page or item back meanwhile.
async fn purge(
    state: AppState,
    editor: auth::Editor,
    kind: Kind,
    id: String,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            take(db, kind, &id)?;
            db.exec_drop(
                match kind {
                    Kind::Page => "DELETE FROM page_history WHERE page_id=? AND page_id NOT IN (SELECT id FROM pages)",
                    Kind::Item => "DELETE FROM item_history WHERE item_id=? AND item_id NOT IN (SELECT id FROM items)",
                },
                (&id,),
            )
            .map_err(db_error)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub(crate) async fn purge_page(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    purge(state, editor, Kind::Page, id).await
}

pub(crate) async fn purge_item(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    purge(state, editor, Kind::Item, id).await
}
