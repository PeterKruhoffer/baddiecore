//! Moving a page with everything below it: what a move changes, shown before it happens, and
//! the move itself, which can take the live pages along in one step.
use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    Extension,
    extract::{Path as AxumPath, Query, State},
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, ComponentType, ComponentTypeId, Content, Field, FieldKind, Fields, Item,
    ItemId, ItemType, ItemTypeId, Json, Page, PageId, Result, SitePath, Template, TemplateId, auth,
    db::{Locked, db_error, load_all, parse, require_page},
    definitions::{page_ids, visit_values},
    history::Via,
    items::ItemContent,
    pages::{Release, live_content, publish_all, relocate},
    path_id, richtext, schedule, store,
    webhooks::Webhooks,
    workflow::Access,
};

/// What moving a page to `to` would change.
#[derive(Debug, Serialize, Deserialize)]
pub struct MovePlan {
    pub from: SitePath,
    pub to: SitePath,
    /// The page and everything below it, sorted by path.
    pub pages: Vec<MovedPage>,
    /// The pages and shared items that point at the moved pages. A moved page is one only
    /// when it holds an address as text.
    pub dependents: Vec<Dependent>,
    /// How many more pages point at them outside the member's grants.
    pub hidden_dependents: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MovedPage {
    pub id: PageId,
    pub title: String,
    pub revision: i64,
    /// The draft path before and after.
    pub from: SitePath,
    pub to: SitePath,
    /// Where visitors find the page now. None when it is not live.
    pub live_path: Option<SitePath>,
    /// Where they find it once the move is live. None when it stays where it is.
    pub live_to: Option<SitePath>,
    /// The draft of a live page has unpublished changes that the move does not put live.
    pub other_edits: bool,
    /// A version of the page waits for its publication time.
    pub scheduled: bool,
    /// A submission waits for a decision, and the move makes it out of date.
    pub in_review: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Dependent {
    pub kind: DependentKind,
    pub id: String,
    pub name: String,
    /// The draft path of a page. None for an item.
    pub path: Option<SitePath>,
    /// A page field picks a moved page, so it follows the move. Lists of a section do this.
    pub picks_page: bool,
    /// A field or link holds a moved page's address as text, so it needs the old address to work.
    pub names_path: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum DependentKind {
    Page,
    Item,
}

#[derive(Deserialize)]
pub(crate) struct Destination {
    to: String,
}

pub(crate) async fn plan(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<Destination>,
) -> Result<Json<MovePlan>> {
    let to: SitePath = query.to.parse().map_err(ApiError::bad)?;
    state
        .read_as(editor, move |db, access| {
            let id: PageId = path_id(&id)?;
            let drafts: Vec<Page> = load_all(db, "pages")?;
            let root = drafts
                .iter()
                .find(|page| page.id == id)
                .ok_or_else(ApiError::not_found)?;
            access.page(&root.slug)?;
            access.page(&to)?;
            let from = root.slug.clone();
            let paths = moved_paths(&drafts, root, &to)?;
            for (page, _) in &paths {
                access.page(&page.slug)?;
            }

            let section = LiveSection::of(db, root, &to)?;
            let definitions = Definitions::load(db)?;
            let mut targets = Targets::default();
            let mut pages = Vec::with_capacity(paths.len());
            for (page, to) in paths {
                targets.ids.insert(page.id.to_string());
                targets.paths.insert(page.slug.to_string());
                let live = live_content(db, &page.id)?;
                let mut live_to = None;
                let mut other_edits = false;
                if let Some(live) = &live {
                    targets.paths.insert(live.page.slug.to_string());
                    live_to = section.target(&live.page.slug, &to);
                    let renamed = live_to.as_ref().is_some_and(|live_to| *live_to != to);
                    let same_aliases = same_paths(&page.aliases, &live.page.aliases)
                        || same_paths(&page.aliases, &aliases_at(live, &page.slug));
                    other_edits = renamed || !same_aliases || !definitions.same_content(page, live);
                }
                let waiting: (bool, bool) = db
                    .exec_first(
                        "SELECT EXISTS(SELECT 1 FROM scheduled_publications WHERE page_id=?),EXISTS(SELECT 1 FROM reviews WHERE id=? AND JSON_VALUE(data,'$.status')='submitted')",
                        (&page.id, &page.id),
                    )
                    .map_err(db_error)?
                    .unwrap_or_default();
                pages.push(MovedPage {
                    id: page.id.clone(),
                    title: page.title.clone(),
                    revision: page.revision,
                    from: page.slug.clone(),
                    to,
                    live_path: live.map(|live| live.page.slug),
                    live_to,
                    other_edits,
                    scheduled: waiting.0,
                    in_review: waiting.1,
                });
            }
            pages.sort_by(|a, b| SitePath::cmp(&a.from, &b.from));

            let mut dependents = dependents(db, &definitions, &drafts, &targets)?;
            let all = dependents.len();
            dependents.retain(|d| d.path.as_ref().is_none_or(|path| access.allows(path)));
            Ok(Json(MovePlan {
                from,
                to,
                pages,
                hidden_dependents: all - dependents.len(),
                dependents,
            }))
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct Move {
    to: SitePath,
    /// Every page that the member saw would move, and its draft path then.
    pages: Vec<Expected>,
    /// Also moves the live versions, which only administrators may do.
    #[serde(default)]
    live: bool,
}

#[derive(Deserialize)]
struct Expected {
    id: PageId,
    from: SitePath,
}

/// Moves the drafts, and with `live` also what visitors see, all or nothing. A live page
/// keeps its content: other unpublished changes stay in its draft.
pub(crate) async fn carry_out(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Move>,
) -> Result<Json<Page>> {
    let hooks = state.webhooks.clone();
    state
        .run_as(editor, move |db, access| {
            let mut root = require_page(db, &path_id(&id)?)?;
            access.page(&root.slug)?;
            if input.live {
                access.admin()?;
            }
            let mut section = store::pages_below(db, &root.slug)?;
            section.push(root.clone());
            // Edits do not matter here, because a move leaves the content of every page alone.
            let expected: HashMap<&PageId, &SitePath> =
                input.pages.iter().map(|page| (&page.id, &page.from)).collect();
            if section.len() != expected.len()
                || section
                    .iter()
                    .any(|page| expected.get(&page.id) != Some(&&page.slug))
            {
                return Err(ApiError::conflict(
                    "pages were added, moved or deleted here after you looked; check what moves and try again",
                ));
            }
            let live = LiveSection::of(db, &root, &input.to)?;
            if input.to != root.slug {
                root.slug = input.to;
                section = relocate(db, &access, vec![root])?;
            } else if !input.live {
                return Err(ApiError::bad("the page is already at this path"));
            }
            if input.live {
                go_live(db, &hooks, &access, &live, section)?;
            }
            Ok(Json(require_page(db, &path_id(&id)?)?))
        })
        .await
}

/// Where the live versions of a section go when its first page moves.
struct LiveSection {
    /// The live path of the first page, or its draft path when it is not live.
    from: SitePath,
    /// Its draft path, where a version may already be when an earlier move never went live.
    draft_from: SitePath,
    to: SitePath,
    /// The drafts already moved, so each live page goes to the path of its draft.
    follow_drafts: bool,
}

impl LiveSection {
    /// `root` is the first page as stored before the move.
    fn of(db: &mut impl Queryable, root: &Page, to: &SitePath) -> Result<Self> {
        let live = live_content(db, &root.id)?;
        Ok(Self {
            from: live.map_or_else(|| root.slug.clone(), |live| live.page.slug),
            draft_from: root.slug.clone(),
            to: to.clone(),
            follow_drafts: *to == root.slug,
        })
    }

    /// The new path of a version now at `path`, whose draft is at `draft` after the move.
    /// `None` leaves it where it is: its draft joined the section, but was never published there.
    fn target(&self, path: &SitePath, draft: &SitePath) -> Option<SitePath> {
        let target = if self.follow_drafts {
            Some(draft.clone())
        } else if *path == self.from || *path == self.draft_from {
            Some(self.to.clone())
        } else {
            path.rebase(&self.from, &self.to)
                .or_else(|| path.rebase(&self.draft_from, &self.to))
        };
        target.filter(|target| target != path)
    }
}

/// Gives the live and the scheduled versions of `drafts` their new addresses in one step.
fn go_live(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    access: &Access,
    section: &LiveSection,
    drafts: Vec<Page>,
) -> Result<()> {
    let definitions = Definitions::load(db)?;
    let mut versions = Vec::new();
    let mut scheduled = Vec::new();
    for mut draft in drafts {
        if let Some(live) = live_content(db, &draft.id)?
            && let Some(to) = section.target(&live.page.slug, &draft.slug)
        {
            // The draft has a path of its own, so publishing it later leaves this address too.
            if to != draft.slug && !draft.aliases.contains(&to) {
                draft.aliases.push(to.clone());
                store::save_pages(db, std::slice::from_ref(&draft), Some(&access.id))?;
            }
            versions.push(at_address(&definitions, live, &draft, to));
        }
        if let Some(waiting) = schedule::content(db, &draft.id)?
            && let Some(to) = section.target(&waiting.page.slug, &draft.slug)
        {
            scheduled.push(at_address(&definitions, waiting, &draft, to));
        }
    }
    let release = Release {
        by: &access.id,
        via: Via::Move,
        // Keeps every expiry, also one that is due now and that no check has handled yet.
        at: 0,
        unpublish_at: None,
    };
    publish_all(db, hooks, versions, &release)?;
    for version in &scheduled {
        schedule::replace_address(db, version)?;
    }
    Ok(())
}

/// `version` of the page at `to`, with everything else as it was. It becomes the draft's
/// revision when the two then differ in nothing, so the page does not look edited.
fn at_address(
    definitions: &Definitions,
    mut version: Content,
    draft: &Page,
    to: SitePath,
) -> Content {
    let same = definitions.same_content(draft, &version);
    let old = version.page.slug.clone();
    version.page.aliases = aliases_at(&version, &to);
    // Another page may have claimed the old address, or an editor given it up.
    version
        .page
        .aliases
        .retain(|alias| *alias != old || draft.aliases.contains(alias));
    version.page.slug = to;
    if same && version.page.slug == draft.slug && same_paths(&version.page.aliases, &draft.aliases)
    {
        version.page.aliases = draft.aliases.clone();
        version.page.revision = draft.revision;
    }
    version
}

/// The aliases of `version` once it is at `to`: those it has, and the address it leaves.
fn aliases_at(version: &Content, to: &SitePath) -> Vec<SitePath> {
    let page = &version.page;
    let mut aliases = page.aliases.clone();
    aliases.push(page.slug.clone());
    aliases.retain(|alias| alias != to);
    aliases
}

fn same_paths(a: &[SitePath], b: &[SitePath]) -> bool {
    a.iter().collect::<HashSet<_>>() == b.iter().collect()
}

/// `root` and every page below it in `drafts`, each with its path once `root` is at `to`.
fn moved_paths<'a>(
    drafts: &'a [Page],
    root: &Page,
    to: &SitePath,
) -> Result<Vec<(&'a Page, SitePath)>> {
    if root.slug == SitePath::root() {
        return Err(ApiError::bad("the root page cannot be moved"));
    }
    if to.is_descendant_of(&root.slug) {
        return Err(ApiError::bad("a page cannot move into its own subtree"));
    }
    let mut moved = Vec::new();
    let mut taken = HashSet::new();
    for page in drafts {
        if page.id == root.id {
            moved.push((page, to.clone()));
        } else if page.slug.is_descendant_of(&root.slug) {
            let path = page.slug.rebase(&root.slug, to).ok_or_else(|| {
                ApiError::bad(format!(
                    "moving {} would give it an invalid path",
                    page.slug
                ))
            })?;
            moved.push((page, path));
        } else {
            taken.extend(std::iter::once(&page.slug).chain(&page.aliases));
        }
    }
    if let Some((_, path)) = moved.iter().find(|(_, path)| taken.contains(path)) {
        return Err(ApiError::conflict(format!(
            "another page already uses {path}"
        )));
    }
    Ok(moved)
}

/// The stored templates and component types, read once for a whole section.
struct Definitions {
    templates: HashMap<TemplateId, Template>,
    component_types: HashMap<ComponentTypeId, ComponentType>,
}

impl Definitions {
    fn load(db: &mut impl Queryable) -> Result<Self> {
        Ok(Self {
            templates: load_all::<Template>(db, "templates")?
                .into_iter()
                .map(|t| (t.id.clone(), t))
                .collect(),
            component_types: load_all::<ComponentType>(db, "component_types")?
                .into_iter()
                .map(|c| (c.id.clone(), c))
                .collect(),
        })
    }

    /// Whether publishing `draft` now would show what `version` shows, addresses aside.
    fn same_content(&self, draft: &Page, version: &Content) -> bool {
        let mut next = draft.clone();
        next.remove_components(|component| component.hidden);
        next.slug = version.page.slug.clone();
        next.aliases = version.page.aliases.clone();
        next.revision = version.page.revision;
        next.published_revision = version.page.published_revision;
        next == version.page
            && self.templates.get(&next.template_id) == Some(&version.template)
            && version
                .component_types
                .iter()
                .all(|c| self.component_types.get(&c.id) == Some(c))
    }
}

/// The moved pages, as other content may refer to them.
#[derive(Default)]
struct Targets {
    ids: HashSet<String>,
    /// Their draft and live paths.
    paths: HashSet<String>,
}

/// How some content refers to the moved pages.
#[derive(Clone, Copy, Default)]
struct Reference {
    picks_page: bool,
    names_path: bool,
}

impl Reference {
    fn add(&mut self, targets: &Targets, fields: &[Field], values: &Fields) {
        visit_values(fields, values, &mut |field, value| {
            self.picks_page |= page_ids(field, value).any(|id| targets.ids.contains(id));
            let Some(value) = value.as_str() else { return };
            match field.kind {
                FieldKind::Richtext => {
                    let pages = richtext::linked_pages(value);
                    self.picks_page |= pages.iter().any(|id| targets.ids.contains(id));
                    let typed = richtext::typed_links(value);
                    self.names_path |= typed.iter().any(|href| targets.at(href));
                }
                FieldKind::Text | FieldKind::Url => self.names_path |= targets.at(value),
                _ => {}
            }
        });
    }

    fn add_page(
        &mut self,
        targets: &Targets,
        page: &Page,
        page_fields: &[Field],
        component_types: &HashMap<ComponentTypeId, ComponentType>,
    ) {
        self.add(targets, page_fields, &page.fields);
        for component in &page.components {
            if let Some(component_type) = component_types.get(&component.type_id) {
                self.add(targets, &component_type.fields, &component.fields);
            }
        }
    }
}

impl Reference {
    fn dependent(
        self,
        kind: DependentKind,
        id: &str,
        name: &str,
        path: Option<&SitePath>,
    ) -> Option<Dependent> {
        (self.picks_page || self.names_path).then(|| Dependent {
            kind,
            id: id.into(),
            name: name.into(),
            path: path.cloned(),
            picks_page: self.picks_page,
            names_path: self.names_path,
        })
    }
}

impl Targets {
    /// Whether an address on this site, with or without a query or fragment, is a moved page's.
    fn at(&self, address: &str) -> bool {
        let path = address.trim().split(['?', '#']).next().unwrap_or("");
        self.paths.contains(path.trim_end_matches('/'))
    }
}

/// Everything outside the moved pages that refers to them, in its draft or its live version.
fn dependents(
    db: &mut impl Queryable,
    definitions: &Definitions,
    drafts: &[Page],
    targets: &Targets,
) -> Result<Vec<Dependent>> {
    let mut pages: BTreeMap<String, Reference> = BTreeMap::new();
    for page in drafts {
        let fields = definitions
            .templates
            .get(&page.template_id)
            .map_or(&[][..], |t| &t.fields);
        pages.entry(page.id.to_string()).or_default().add_page(
            targets,
            page,
            fields,
            &definitions.component_types,
        );
    }
    // Visitors see the live version, whose fields and definitions the draft may have left behind.
    // Parses each row as it arrives, so the snapshots are never all in memory.
    let live = "SELECT data FROM snapshots UNION ALL SELECT data FROM member_snapshots UNION ALL SELECT data FROM full_versions";
    db.query_map(live, |raw: String| {
        let live: Content = parse(&raw)?;
        pages.entry(live.page.id.to_string()).or_default().add_page(
            targets,
            &live.page,
            &live.template.fields,
            &live
                .component_types
                .into_iter()
                .map(|c| (c.id.clone(), c))
                .collect(),
        );
        Ok(())
    })
    .map_err(db_error)?
    .into_iter()
    .collect::<Result<Vec<()>>>()?;

    let mut found: Vec<Dependent> = Vec::new();
    for page in drafts {
        let mut reference = pages.remove(page.id.as_str()).unwrap_or_default();
        // Inside the section, everything a page field picks moves along.
        reference.picks_page &= !targets.ids.contains(page.id.as_str());
        found.extend(reference.dependent(
            DependentKind::Page,
            page.id.as_str(),
            &page.title,
            Some(&page.slug),
        ));
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));

    let types: Vec<ItemType> = load_all(db, "item_types")?;
    let types: HashMap<&ItemTypeId, &ItemType> = types.iter().map(|t| (&t.id, t)).collect();
    let mut live: HashMap<ItemId, ItemContent> = db
        .query_map("SELECT data FROM item_snapshots", |raw: String| {
            let content: ItemContent = parse(&raw)?;
            Ok((content.item.id.clone(), content))
        })
        .map_err(db_error)?
        .into_iter()
        .collect::<Result<_>>()?;
    let mut items: Vec<Dependent> = Vec::new();
    for item in load_all::<Item>(db, "items")? {
        let mut reference = Reference::default();
        if let Some(kind) = types.get(&item.type_id) {
            reference.add(targets, &kind.fields, &item.fields);
        }
        if let Some(live) = live.remove(&item.id) {
            reference.add(targets, &live.item_type.fields, &live.item.fields);
        }
        items.extend(reference.dependent(DependentKind::Item, item.id.as_str(), &item.name, None));
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    found.extend(items);
    Ok(found)
}
