//! One action on several pages at once. Every page is changed or none is, and an error
//! names each page that stood in the way.
use std::collections::HashSet;

use axum::{Extension, extract::State};
use serde::Deserialize;

use crate::{
    ApiError, AppState, Json, Page, PageId, Result, SitePath, auth,
    db::{Locked, require_page},
    pages::{self, Failures},
    store,
    workflow::{self, Access},
};

/// Every writer waits while a batch runs, so it has to end within a few seconds.
const MAX_PAGES: usize = 200;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Action {
    Publish,
    Unpublish,
    /// Sends the pages to review, without a requested time.
    Submit,
    /// Moves each page to the trash, together with the pages below it.
    Delete,
    /// Puts each page directly below `parent`, together with the pages below it.
    Move {
        parent: SitePath,
    },
}

#[derive(Deserialize)]
struct Target {
    id: PageId,
    revision: i64,
}

#[derive(Deserialize)]
pub(crate) struct Batch {
    #[serde(flatten)]
    action: Action,
    pages: Vec<Target>,
}

/// Returns the IDs of the pages it changed. A move or deletion also changes the pages below.
pub(crate) async fn run(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<Batch>,
) -> Result<Json<Vec<PageId>>> {
    let hooks = state.webhooks.clone();
    let origin = state.origin.configured();
    let mut listed = HashSet::new();
    if input.pages.is_empty() || input.pages.len() > MAX_PAGES {
        return Err(ApiError::bad(format!("choose 1 to {MAX_PAGES} pages")));
    }
    if !input.pages.iter().all(|page| listed.insert(&page.id)) {
        return Err(ApiError::bad("a page is listed twice"));
    }
    state
        .run_as(editor, move |db, access| {
            let drafts = drafts(db, &access, &input.pages)?;
            let changed = match input.action {
                Action::Publish => pages::publish_together(db, &hooks, &access, drafts)?,
                Action::Move { parent } => {
                    pages::relocate(db, &access, below_parent(drafts, &parent)?)?
                }
                Action::Delete => {
                    let pages = with_pages_below(db, drafts)?;
                    pages::move_to_trash(db, &hooks, &access, &pages)?;
                    pages
                }
                Action::Unpublish => {
                    each(drafts, |page| pages::unpublish(db, &hooks, &access, page))?
                }
                Action::Submit => each(drafts, |page| {
                    let request = workflow::Request::default();
                    workflow::submit_draft(
                        db,
                        &hooks,
                        origin.as_deref(),
                        &access,
                        page.clone(),
                        request,
                    )?;
                    Ok(page)
                })?,
            };
            Ok(Json(changed.into_iter().map(|page| page.id).collect()))
        })
        .await
}

/// The stored drafts, if the member may change them and saw their latest revisions.
fn drafts(db: &mut Locked<'_>, access: &Access, targets: &[Target]) -> Result<Vec<Page>> {
    let mut failures = Failures::among(targets.len());
    let mut drafts = Vec::with_capacity(targets.len());
    for target in targets {
        let page = require_page(db, &target.id);
        let Some(page) = failures.check(&target.id, page)? else {
            continue;
        };
        access.page(&page.slug)?;
        if page.revision == target.revision {
            drafts.push(page);
        } else {
            let stale = Err(ApiError::conflict("someone saved a newer version"));
            failures.check::<()>(&page.slug, stale)?;
        }
    }
    failures.finish()?;
    Ok(drafts)
}

fn each(drafts: Vec<Page>, mut change: impl FnMut(Page) -> Result<Page>) -> Result<Vec<Page>> {
    let mut failures = Failures::among(drafts.len());
    let mut changed = Vec::with_capacity(drafts.len());
    for page in drafts {
        changed.extend(failures.check(page.slug.clone(), change(page))?);
    }
    failures.finish()?;
    Ok(changed)
}

fn with_pages_below(db: &mut Locked<'_>, drafts: Vec<Page>) -> Result<Vec<Page>> {
    let mut listed: HashSet<PageId> = drafts.iter().map(|page| page.id.clone()).collect();
    let mut pages = drafts;
    for at in 0..pages.len() {
        // Below the homepage is the whole site.
        if pages[at].slug == SitePath::root() {
            continue;
        }
        for page in store::pages_below(db, &pages[at].slug)? {
            if listed.insert(page.id.clone()) {
                pages.push(page);
            }
        }
    }
    Ok(pages)
}

/// The drafts that have to move, each as stored and at its new path. A draft below another one in
/// the set goes along with it, as in a file manager, and one that is already there stays as it is.
fn below_parent(drafts: Vec<Page>, parent: &SitePath) -> Result<Vec<(Page, Page)>> {
    let mut failures = Failures::among(drafts.len());
    let from: Vec<SitePath> = drafts.iter().map(|page| page.slug.clone()).collect();
    let mut moved = Vec::new();
    for page in drafts {
        if from.iter().any(|path| page.slug.is_descendant_of(path)) {
            continue;
        }
        let path = page.slug.directly_below(parent).ok_or_else(|| {
            ApiError::bad(if page.slug == SitePath::root() {
                "the root page cannot be moved"
            } else {
                "moving it would give it an invalid path"
            })
        });
        let Some(path) = failures.check(&page.slug, path)? else {
            continue;
        };
        if path != page.slug {
            let mut to = page.clone();
            to.slug = path;
            moved.push((page, to));
        }
    }
    failures.finish()?;
    Ok(moved)
}
