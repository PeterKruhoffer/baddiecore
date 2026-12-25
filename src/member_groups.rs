//! The names of the groups that a page or component can be for, such as students. The CMS does
//! not know who is in one: the app that signs members in says so with each request.
use std::collections::{BTreeSet, HashSet};

use axum::{Extension, extract::State};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, Content, Json, Page, Result,
    audience::GroupId,
    auth,
    db::{PAGE_DATA, db_error, json, load_matching, parse},
    media::LibraryItem,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemberGroup {
    pub id: GroupId,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MemberGroups {
    pub revision: i64,
    pub groups: Vec<MemberGroup>,
}

/// They share the table of the organization, which holds what belongs to the whole installation.
pub(crate) fn load(db: &mut impl Queryable) -> Result<MemberGroups> {
    let raw: Option<String> = db
        .query_first("SELECT data FROM organization WHERE id='member_groups'")
        .map_err(db_error)?;
    raw.map_or_else(|| Ok(MemberGroups::default()), |raw| parse(&raw))
}

/// Where a draft, a live or scheduled version, a page in the trash or a file is for one of the
/// groups in `gone`.
fn in_use(db: &mut impl Queryable, gone: &HashSet<GroupId>) -> Result<BTreeSet<String>> {
    let ids: Vec<String> = gone
        .iter()
        .map(|id| format!("\"{}\"", String::from(id.clone())))
        .collect();
    let mentions = |raw: &str| ids.iter().any(|id| raw.contains(id));
    let mut pages: Vec<Page> =
        load_matching(db, &format!("SELECT {PAGE_DATA} FROM pages"), mentions)?;
    pages.extend(load_matching::<Page>(
        db,
        "SELECT data FROM trash WHERE kind='members'",
        mentions,
    )?);
    for table in [
        "member_snapshots",
        "full_versions",
        "scheduled_publications",
    ] {
        let found: Vec<Content> =
            load_matching(db, &format!("SELECT data FROM {table}"), mentions)?;
        pages.extend(found.into_iter().map(|content| content.page));
    }
    let mut users: BTreeSet<String> = pages
        .iter()
        .filter(|page| page.member_groups().any(|id| gone.contains(id)))
        .map(|page| page.slug.to_string())
        .collect();
    let files: Vec<LibraryItem> = load_matching(db, "SELECT data FROM media", mentions)?;
    users.extend(
        files
            .iter()
            .filter(|file| {
                file.media
                    .audience
                    .groups()
                    .iter()
                    .any(|id| gone.contains(id))
            })
            .map(|file| format!("file {}", file.media.filename)),
    );
    Ok(users)
}

/// Replaces the list. A group that a page still names cannot go, because nobody could then
/// tell whom that page is for.
pub(super) async fn save(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(mut new): Json<MemberGroups>,
) -> Result<Json<MemberGroups>> {
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let old = load(db)?;
            if new.revision != old.revision {
                return Err(ApiError::conflict("stale revision"));
            }
            let mut ids = HashSet::new();
            let mut names = HashSet::new();
            for group in &mut new.groups {
                group.name = group.name.trim().to_owned();
                if group.name.is_empty() || group.name.chars().count() > 80 {
                    return Err(ApiError::bad(
                        "a member group needs a name of up to 80 characters",
                    ));
                }
                if !ids.insert(group.id.clone()) || !names.insert(group.name.to_lowercase()) {
                    return Err(ApiError::bad(
                        "two member groups cannot have the same name or ID",
                    ));
                }
            }
            let gone: HashSet<GroupId> = old
                .groups
                .into_iter()
                .map(|group| group.id)
                .filter(|id| !ids.contains(id))
                .collect();
            if !gone.is_empty() {
                let users = in_use(db, &gone)?;
                if !users.is_empty() {
                    let users: Vec<String> = users.into_iter().collect();
                    return Err(ApiError::conflict(format!(
                        "a member group you removed is still used by {}",
                        users.join(", ")
                    )));
                }
            }
            new.revision += 1;
            db.exec_drop(
                "REPLACE INTO organization(id,data) VALUES('member_groups',?)",
                (json(&new)?,),
            )
            .map_err(db_error)?;
            Ok(Json(new))
        })
        .await
}
