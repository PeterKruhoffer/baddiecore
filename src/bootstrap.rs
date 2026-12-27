//! What the admin loads when it opens: every page, item, definition and file that the member may
//! see, with its status. `/overview` is the same without what pages and submissions hold.
use std::collections::{BTreeMap, HashSet};

use axum::{Extension, extract::State};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize, de};

use crate::{
    AppState, Component, ComponentType, Content, Item, ItemType, Json, Page, Result, SitePath,
    Template,
    audience::{Audience, GroupId},
    auth,
    db::{db_error, load_data, load_whole_table, parse},
    definitions, item_admin, media, member_groups, schedule, workflow,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bootstrap<Components = Vec<Component>, Submitted = Content> {
    pub pages: Vec<Page<Components>>,
    pub previously_published: Vec<String>,
    /// The latest save of each draft, latest first.
    pub edits: Vec<Edit>,
    /// The pages whose live version is for members, whatever their drafts say.
    pub live_for_members: Vec<String>,
    /// The groups of those that are live for certain groups only.
    pub live_groups: BTreeMap<String, Vec<GroupId>>,
    /// The pages for everyone with components in the draft that only some visitors see.
    pub personalized: Vec<String>,
    /// The groups that pages and components can be for.
    pub member_groups: member_groups::MemberGroups,
    pub templates: Vec<Template>,
    pub component_types: Vec<ComponentType>,
    pub item_types: Vec<ItemType>,
    pub items: Vec<Item>,
    pub item_reviews: Vec<item_admin::ItemReview>,
    /// Revisions by `templates/<id>`, `component-types/<id>` and `item-types/<id>`; see `definitions::revision`.
    pub definition_revisions: BTreeMap<String, String>,
    pub access: workflow::Access,
    pub reviews: Vec<workflow::Review<Submitted>>,
    pub schedules: Vec<schedule::Schedule>,
    pub expiries: Vec<schedule::Expiry>,
    pub media: Vec<media::LibraryItem>,
    /// Whether `BADDIE_PREVIEW_URL` is set, so the editor frames the app as its canvas.
    pub app_preview: bool,
    /// Where readers see published pages: the consuming app, or `/` for the built-in site.
    pub site_url: String,
    /// Whether the member has a password here, which they can change under Account.
    pub has_password: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Edit {
    pub page_id: String,
    /// Unix seconds.
    pub edited_at: i64,
    /// None for a push from Git, and for a save before this was recorded.
    pub edited_by: Option<String>,
}

/// `/bootstrap` passes on the components of every page unparsed, and `/overview` leaves out
/// what pages and submissions hold.
pub(crate) async fn read<Components, Submitted>(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<Bootstrap<Components, Submitted>>>
where
    Components: de::DeserializeOwned + Send + 'static,
    Submitted: de::DeserializeOwned + AsRef<SitePath> + Send + 'static,
{
    let app_preview = state.headless.has_preview_url();
    let site_url = state.headless.app_origin().unwrap_or_else(|| "/".into());
    state
        .read_as(editor, move |db, access| {
            let data = load_data(db, false)?;
            let mut pages: Vec<Page<Components>> = load_whole_table(db, "pages")?;
            pages.retain(|page| access.allows(&page.slug));
            let visible: HashSet<&str> = pages.iter().map(|page| page.id.as_str()).collect();
            let reviews: Vec<workflow::Review<Submitted>> = load_whole_table(db, "reviews")?;
            let reviews = reviews
                .into_iter()
                .filter(|review| {
                    access.allows(review.content.as_ref()) && visible.contains(review.id.as_str())
                })
                .collect();
            let schedules = schedule::load(db)?
                .into_iter()
                .filter(|schedule| visible.contains(schedule.page_id.as_str()))
                .collect();
            let expiries = schedule::expiries(db)?
                .into_iter()
                .filter(|expiry| visible.contains(expiry.page_id.as_str()))
                .collect();
            let mut edits = db
                .query_map(
                    "SELECT page_id,edited_at,edited_by FROM draft_edits ORDER BY edited_at DESC,page_id",
                    |(page_id, edited_at, edited_by)| Edit {
                        page_id,
                        edited_at,
                        edited_by,
                    },
                )
                .map_err(db_error)?;
            edits.retain(|edit| visible.contains(edit.page_id.as_str()));
            // Stops at each page's first publication, because the whole history of a busy site
            // takes seconds to read.
            let previously_published = db
                .query::<String, _>(
                    "SELECT id FROM pages WHERE (SELECT 1 FROM page_history WHERE page_id=pages.id AND JSON_VALUE(data,'$.event')='published' LIMIT 1)",
                )
                .map_err(db_error)?
                .into_iter()
                .filter(|id| visible.contains(id.as_str()))
                .collect();
            let mut live_for_members = Vec::new();
            let mut live_groups = BTreeMap::new();
            let live: Vec<(String, String)> = db
                .query("SELECT page_id,JSON_EXTRACT(summary,'$.page.audience') FROM member_snapshots")
                .map_err(db_error)?;
            for (id, audience) in live {
                if !visible.contains(id.as_str()) {
                    continue;
                }
                if let Audience::Groups(groups) = parse(&audience)? {
                    live_groups.insert(id.clone(), groups);
                }
                live_for_members.push(id);
            }
            let personalized = db
                .query::<String, _>("SELECT id FROM pages WHERE audience='parts'")
                .map_err(db_error)?
                .into_iter()
                .filter(|id| visible.contains(id.as_str()))
                .collect();
            let mut definition_revisions = BTreeMap::new();
            for item in &data.templates {
                let revision = definitions::revision(item)?;
                definition_revisions.insert(format!("templates/{}", item.id), revision);
            }
            for item in &data.component_types {
                let revision = definitions::revision(item)?;
                definition_revisions.insert(format!("component-types/{}", item.id), revision);
            }
            for item in &data.item_types {
                let revision = definitions::revision(item)?;
                definition_revisions.insert(format!("item-types/{}", item.id), revision);
            }
            Ok(Json(Bootstrap {
                item_types: data.item_types,
                items: load_whole_table(db, "items")?,
                item_reviews: load_whole_table(db, "item_reviews")?,
                pages,
                previously_published,
                edits,
                live_for_members,
                live_groups,
                personalized,
                member_groups: member_groups::load(db)?,
                templates: data.templates,
                component_types: data.component_types,
                definition_revisions,
                has_password: auth::has_password(db, &access.id)?,
                access,
                reviews,
                schedules,
                expiries,
                media: media::list(db)?,
                app_preview,
                site_url,
            }))
        })
        .await
}
