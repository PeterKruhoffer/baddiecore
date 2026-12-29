//! Who may do what, and page reviews: the organization with its members and groups, the
//! `Access` that `run_as` and `read_as` give each handler, and submitting and deciding.
use std::collections::{HashMap, HashSet};

use axum::{
    Extension,
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    ApiError, AppState, ComponentType, Content, Json, Page, PageId, Result, SitePath,
    audience::Asked,
    auth,
    db::Locked,
    db::{db_error, json, load_one, require_page},
    definitions::Definitions,
    headless::{PreviewLink, PreviewVersion},
    history::{self, Event, Via},
    media,
    pages::{Release, publish},
    path_id, schedule, uses,
    webhooks::{self, News, Webhooks},
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Reviewer,
    Editor,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub paths: Vec<SitePath>,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub paths: Vec<SitePath>,
    /// People for whom single sign-on sends this value belong to the group, and nobody
    /// else who uses it. Empty leaves the group to administrators.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub provider_group: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Organization {
    pub revision: i64,
    pub members: Vec<Member>,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Access {
    pub id: String,
    pub role: Role,
    pub paths: Vec<SitePath>,
}

fn forbidden() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "permission denied".into())
}

impl Access {
    pub fn allows(&self, path: &SitePath) -> bool {
        self.role != Role::Editor
            || self
                .paths
                .iter()
                .any(|scope| path == scope || path.is_descendant_of(scope))
    }
    pub(crate) fn page(&self, path: &SitePath) -> Result<()> {
        self.allows(path).then_some(()).ok_or_else(forbidden)
    }
    pub(crate) fn admin(&self) -> Result<()> {
        (self.role == Role::Admin)
            .then_some(())
            .ok_or_else(forbidden)
    }
    pub(crate) fn reviewer(&self) -> Result<()> {
        (self.role != Role::Editor)
            .then_some(())
            .ok_or_else(forbidden)
    }
}

fn organization(db: &mut impl Queryable) -> Result<Organization> {
    load_one(db, "organization", "installation")
}

/// What people call each member, by ID.
pub(crate) type Names = HashMap<String, String>;

fn names(org: &Organization) -> Names {
    let name = |m: &Member| {
        if m.name.trim().is_empty() {
            m.id.clone()
        } else {
            m.name.clone()
        }
    };
    org.members
        .iter()
        .map(|m| (m.id.clone(), name(m)))
        .collect()
}

/// What people call a member, or the ID of one who has left.
pub(crate) fn member_name(db: &mut impl Queryable, id: &str) -> Result<String> {
    Ok(names(&organization(db)?)
        .remove(id)
        .unwrap_or_else(|| id.into()))
}

fn resolve(org: Organization, id: String) -> Result<Access> {
    let member = org
        .members
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(forbidden)?;
    let mut paths = member.paths.clone();
    for group in org.groups.iter().filter(|g| member.groups.contains(&g.id)) {
        paths.extend(group.paths.clone());
    }
    Ok(Access {
        id,
        role: member.role.clone(),
        paths,
    })
}

impl AppState {
    pub(super) async fn run_as<T, F>(&self, editor: auth::Editor, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Locked<'_>, Access) -> Result<T> + Send + 'static,
    {
        let result = self
            .db
            .run(move |db| {
                let access = access(db, editor)?;
                f(db, access)
            })
            .await;
        // Any committed write may have recorded a webhook delivery.
        if result.is_ok() {
            self.webhooks.wake();
        }
        result
    }

    /// Read-only editorial work on a consistent snapshot. It does not take the
    /// `cms_lock` row, so it neither waits for writes nor blocks them.
    pub(super) async fn read_as<T, F>(&self, editor: auth::Editor, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut mysql::Transaction<'_>, Access) -> Result<T> + Send + 'static,
    {
        self.db
            .snapshot(move |db| {
                let access = access(db, editor)?;
                f(db, access)
            })
            .await
    }
}

/// Resolves the editor's current access. Outside the lock this is only a pre-check;
/// recheck inside `run_as` before writing.
pub(crate) fn access(db: &mut impl Queryable, editor: auth::Editor) -> Result<Access> {
    resolve(organization(db)?, editor.id)
}

/// `access`, with the names of all members, which it reads anyway.
pub(crate) fn access_with_names(
    db: &mut impl Queryable,
    editor: auth::Editor,
) -> Result<(Access, Names)> {
    let org = organization(db)?;
    let names = names(&org);
    Ok((resolve(org, editor.id)?, names))
}

pub(super) fn initialize(db: &mut Locked<'_>) -> Result<()> {
    db.exec_drop(
        "INSERT IGNORE INTO organization(id,data) VALUES('installation',?)",
        (json(&Organization::default())?,),
    )
    .map_err(db_error)?;
    Ok(())
}

/// Creates the `admin` account only when no administrator has a password, so
/// a configured password never overrides administrators' later changes.
pub(super) fn bootstrap_admin(db: &mut Locked<'_>, password: Option<&str>) -> Result<()> {
    for member in organization(db)?.members {
        if member.role == Role::Admin && auth::has_password(db, &member.id)? {
            return Ok(());
        }
    }
    match password.filter(|p| !p.is_empty()) {
        Some(password) => reset_admin(db, "admin", &auth::hash_password_now(password)?),
        None => Err(ApiError::bad(
            "no administrator can sign in; set BADDIE_ADMIN_PASSWORD or run `baddiecore reset-admin <username>`",
        )),
    }
}

/// Makes `id` an administrator, adding the member if needed, and sets its password.
pub(super) fn reset_admin(db: &mut Locked<'_>, id: &str, hash: &str) -> Result<()> {
    let mut org = organization(db)?;
    match org.members.iter_mut().find(|m| m.id == id) {
        Some(member) => member.role = Role::Admin,
        None => org.members.push(Member {
            id: id.into(),
            name: id.into(),
            role: Role::Admin,
            paths: vec![],
            groups: vec![],
        }),
    }
    org.revision += 1;
    db.exec_drop(
        "UPDATE organization SET data=? WHERE id='installation'",
        (json(&org)?,),
    )
    .map_err(db_error)?;
    auth::store_password(db, id, hash)
}

pub(crate) fn member_ids(db: &mut impl Queryable) -> Result<Vec<String>> {
    Ok(organization(db)?
        .members
        .into_iter()
        .map(|m| m.id)
        .collect())
}

/// Makes the member match what single sign-on says about them, adding them if needed.
/// Their own path grants belong to the CMS and stay, and so do groups that name no
/// `provider_group`.
pub(crate) fn sync_member(
    db: &mut Locked<'_>,
    id: &str,
    name: &str,
    role: &Role,
    provider_groups: &[String],
) -> Result<()> {
    let mut org = organization(db)?;
    let old = org.members.iter().position(|m| m.id == id);
    let member = Member {
        id: id.into(),
        name: name.into(),
        role: role.clone(),
        paths: old.map_or_else(Vec::new, |at| org.members[at].paths.clone()),
        groups: org
            .groups
            .iter()
            .filter(|group| match group.provider_group.as_str() {
                "" => old.is_some_and(|at| org.members[at].groups.contains(&group.id)),
                name => provider_groups.iter().any(|given| given == name),
            })
            .map(|group| group.id.clone())
            .collect(),
    };
    match old {
        // An unchanged revision keeps an administrator's open Organization form valid.
        Some(at) if org.members[at] == member => return Ok(()),
        Some(at) => org.members[at] = member,
        None => org.members.push(member),
    }
    org.revision += 1;
    db.exec_drop(
        "UPDATE organization SET data=? WHERE id='installation'",
        (json(&org)?,),
    )
    .map_err(db_error)
}

#[derive(Deserialize)]
pub(super) struct NewPassword {
    password: String,
}

/// Administrators set a member's password. This ends the member's sessions.
pub(super) async fn set_password(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<NewPassword>,
) -> Result<StatusCode> {
    state
        .read_as(editor.clone(), |_, access| access.admin())
        .await?;
    let hash = auth::hash_password(input.password).await?;
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            if !organization(db)?.members.iter().any(|m| m.id == id) {
                return Err(ApiError::not_found());
            }
            auth::store_password(db, &id, &hash)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub(super) async fn get_organization(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
) -> Result<Json<OrganizationView>> {
    state
        .read_as(editor, |db, access| {
            access.admin()?;
            Ok(Json(OrganizationView {
                organization: organization(db)?,
                single_sign_on: auth::sso::members(db)?,
            }))
        })
        .await
}

#[derive(Serialize)]
pub(super) struct OrganizationView {
    #[serde(flatten)]
    organization: Organization,
    single_sign_on: Vec<auth::sso::SignedOn>,
}

pub(super) async fn save_organization(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(mut org): Json<Organization>,
) -> Result<Json<OrganizationView>> {
    state
        .run_as(editor, move |db, access| {
            access.admin()?;
            let old = organization(db)?;
            if org.revision != old.revision {
                return Err(ApiError::conflict("stale membership revision"));
            }
            let mut groups = HashSet::new();
            for group in &org.groups {
                if group.id.trim().is_empty()
                    || group.name.trim().is_empty()
                    || !groups.insert(&group.id)
                {
                    return Err(ApiError::bad(
                        "group IDs and names are required; IDs must be unique",
                    ));
                }
            }
            let mut members = HashSet::new();
            for member in &org.members {
                if member.id.trim().is_empty()
                    || member.name.trim().is_empty()
                    || !members.insert(&member.id)
                {
                    return Err(ApiError::bad(
                        "member IDs and names are required; IDs must be unique",
                    ));
                }
                if member.groups.iter().any(|g| !groups.contains(g)) {
                    return Err(ApiError::bad("unknown group"));
                }
            }
            if !org.members.iter().any(|m| m.role == Role::Admin)
                && old.members.iter().any(|m| m.role == Role::Admin)
            {
                return Err(ApiError::bad("keep at least one administrator"));
            }
            // Single sign-on can fail, so someone must be able to sign in without it.
            let has_way_in = |db: &mut Locked<'_>, org: &Organization| -> Result<bool> {
                for member in org.members.iter().filter(|m| m.role == Role::Admin) {
                    if auth::has_password(db, &member.id)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            if has_way_in(db, &old)? && !has_way_in(db, &org)? {
                return Err(ApiError::bad(
                    "keep at least one administrator who signs in with a password",
                ));
            }
            // Removed members lose their password and sessions immediately.
            for removed in old
                .members
                .iter()
                .filter(|m| !org.members.iter().any(|n| n.id == m.id))
            {
                auth::remove_account(db, &removed.id)?;
            }
            org.revision += 1;
            db.exec_drop(
                "UPDATE organization SET data=? WHERE id='installation'",
                (json(&org)?,),
            )
            .map_err(db_error)?;
            Ok(Json(OrganizationView {
                organization: org,
                single_sign_on: auth::sso::members(db)?,
            }))
        })
        .await
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Submitted,
    ChangesRequested,
    Approved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review<Submitted = Content> {
    pub id: PageId,
    pub submission_id: String,
    pub content: Submitted,
    pub submitted_by: String,
    /// What the submitter tells the reviewer.
    #[serde(default)]
    pub message: String,
    pub status: ReviewStatus,
    pub feedback: String,
    pub reviewed_by: Option<String>,
    /// Requested publication time in Unix seconds. Approval schedules the
    /// submission for this time, or publishes at once when it has passed.
    #[serde(default)]
    pub publish_at: Option<i64>,
    /// Requested expiry in Unix seconds. None keeps the expiry the live page has
    /// when the submission goes live.
    #[serde(default)]
    pub unpublish_at: Option<i64>,
}

/// What lists show of a submission. Reading one skips the rest of its content, which
/// is nearly all of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmittedPage {
    pub page: PageHeading,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageHeading {
    pub title: String,
    pub slug: SitePath,
    pub seo: crate::seo::Seo,
    pub revision: i64,
}

impl AsRef<SitePath> for Content {
    fn as_ref(&self) -> &SitePath {
        &self.page.slug
    }
}

impl AsRef<SitePath> for SubmittedPage {
    fn as_ref(&self) -> &SitePath {
        &self.page.slug
    }
}

/// The page's latest review with the whole submission.
pub(super) async fn read_review(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Review>> {
    state
        .read_as(editor, move |db, access| {
            access.page(&require_page(db, &path_id(&id)?)?.slug)?;
            let review: Review = load_one(db, "reviews", &id)?;
            access.page(&review.content.page.slug)?;
            Ok(Json(review))
        })
        .await
}

#[derive(Deserialize)]
pub(super) struct Submission {
    revision: i64,
    #[serde(flatten)]
    request: Request,
}
/// When the submitter wants the page online.
#[derive(Default, Deserialize)]
pub(crate) struct Request {
    #[serde(default)]
    publish_at: Option<i64>,
    #[serde(default)]
    unpublish_at: Option<i64>,
    #[serde(default)]
    message: String,
}

pub(super) fn current_content(db: &mut impl Queryable, mut page: Page) -> Result<Content> {
    page.remove_components(|component| component.hidden);
    let mut definitions = Definitions::load(db, std::slice::from_ref(&page))?;
    definitions.validate(&page)?;
    let template = definitions
        .templates
        .remove(&page.template_id)
        .ok_or_else(ApiError::not_found)?;
    let mut component_types: Vec<ComponentType> =
        definitions.component_types.into_values().collect();
    component_types.sort_by(|a, b| a.id.cmp(&b.id));
    let mut media: Vec<media::Media> = definitions.media.into_values().collect();
    media.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Content {
        page,
        template,
        component_types,
        media,
        links: Vec::new(),
        items: Vec::new(),
    })
}

pub(super) async fn submit(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Submission>,
) -> Result<Json<Review>> {
    let hooks = state.webhooks.clone();
    let origin = state.origin.configured();
    state
        .run_as(editor, move |db, access| {
            let page = require_page(db, &path_id(&id)?)?;
            access.page(&page.slug)?;
            if page.revision != input.revision {
                return Err(ApiError::stale_revision());
            }
            let origin = origin.as_deref();
            Ok(Json(submit_draft(
                db,
                &hooks,
                origin,
                &access,
                page,
                input.request,
            )?))
        })
        .await
}

/// Sends the current draft to review, in place of an earlier submission. Callers check
/// the member's grants and the revision.
pub(crate) fn submit_draft(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    origin: Option<&str>,
    access: &Access,
    page: Page,
    request: Request,
) -> Result<Review> {
    let Request {
        publish_at,
        unpublish_at,
        message,
    } = request;
    if let Some(publish_at) = publish_at {
        schedule::validate_time("publish time", publish_at)?;
    }
    schedule::validate_expiry(unpublish_at, publish_at)?;
    let review = Review {
        id: page.id.clone(),
        submission_id: Uuid::new_v4().to_string(),
        content: current_content(db, page)?,
        submitted_by: access.id.clone(),
        message: message.trim().into(),
        status: ReviewStatus::Submitted,
        feedback: String::new(),
        reviewed_by: None,
        publish_at,
        unpublish_at,
    };
    db.exec_drop(
        "INSERT INTO reviews(id,data) VALUES(?,?) ON DUPLICATE KEY UPDATE data=VALUES(data)",
        (&review.id, json(&review)?),
    )
    .map_err(db_error)?;
    uses::replace_content(db, uses::State::Review, &review.content)?;
    let mut entry = history::Entry::new(&review.content, Event::Submitted, &review.submitted_by);
    entry.message = review.message.clone();
    entry.publish_at = review.publish_at;
    entry.unpublish_at = review.unpublish_at;
    history::record(db, &entry, None)?;
    tell(db, hooks, origin, &review, &entry)?;
    Ok(review)
}

/// Tells people about the submission or decision that `entry` records.
fn tell(
    db: &mut Locked<'_>,
    hooks: &Webhooks,
    origin: Option<&str>,
    review: &Review,
    entry: &history::Entry,
) -> Result<()> {
    let mut about = webhooks::Event::new("", &review.id, vec![]);
    about.slug = Some(entry.slug.to_string());
    hooks.tell(
        db,
        about,
        News {
            event: &entry.event,
            title: &entry.title,
            revision: entry.revision,
            by: &entry.by,
            submitted_by: &review.submitted_by,
            message: match entry.event {
                Event::Submitted => &entry.message,
                _ => &entry.feedback,
            },
            publish_at: entry.publish_at,
            origin,
        },
    )
}

#[derive(Deserialize)]
pub(super) struct SubmissionPreview {
    submission_id: String,
}

/// Issues a preview token for exactly this submission, which later saves never change.
pub(super) async fn preview(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Query(visitor): Query<Asked>,
    Json(input): Json<SubmissionPreview>,
) -> Result<Json<PreviewLink>> {
    let keys = state.headless.clone();
    state
        .read_as(editor, move |db, access| {
            let review: Review = load_one(db, "reviews", &id)?;
            access.page(&require_page(db, &review.id)?.slug)?;
            let page = &review.content.page;
            access.page(&page.slug)?;
            if review.submission_id != input.submission_id {
                return Err(ApiError::conflict("another submission replaced this one"));
            }
            let version = PreviewVersion::Submission(input.submission_id);
            keys.preview_link(&page.id, &page.slug, version, visitor)
                .map(Json)
        })
        .await
}

/// A reviewer's answer to the submission of a page or a shared item.
#[derive(Deserialize)]
pub(crate) struct Decision {
    revision: i64,
    submission_id: String,
    pub(crate) feedback: String,
    pub(crate) approve: bool,
}

impl Decision {
    /// Fails unless the stored review still waits for an answer to what the reviewer saw.
    pub(crate) fn check_pending(
        &self,
        status: &ReviewStatus,
        submission_id: &str,
        revision: i64,
    ) -> Result<()> {
        if *status != ReviewStatus::Submitted
            || revision != self.revision
            || submission_id != self.submission_id
        {
            return Err(ApiError::conflict(
                "submission is no longer pending at this revision",
            ));
        }
        Ok(())
    }

    pub(crate) fn check_feedback(&self) -> Result<()> {
        if !self.approve && self.feedback.trim().is_empty() {
            return Err(ApiError::bad(
                "feedback is required when requesting changes",
            ));
        }
        Ok(())
    }
}

pub(super) async fn decide(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<Decision>,
) -> Result<Json<Review>> {
    let hooks = state.webhooks.clone();
    let origin = state.origin.configured();
    state
        .run_as(editor, move |db, access| {
            access.reviewer()?;
            let mut review: Review = load_one(db, "reviews", &id)?;
            let revision = review.content.page.revision;
            input.check_pending(&review.status, &review.submission_id, revision)?;
            let page = require_page(db, &path_id(&id)?)?;
            let current = current_content(db, page)?;
            // Media is compared by ID: its bytes never change, and alt text edits apply to every page.
            let Content {
                page,
                template,
                component_types,
                media,
                // Resolved when content is read, never stored.
                links: _,
                items: _,
            } = &review.content;
            let same_media = current
                .media
                .iter()
                .map(|m| &m.id)
                .eq(media.iter().map(|m| &m.id));
            if current.page != *page
                || current.template != *template
                || current.component_types != *component_types
                || !same_media
            {
                return Err(ApiError::conflict(
                    "draft or schema changed; submit again before reviewing",
                ));
            }
            input.check_feedback()?;
            let now = schedule::now();
            if input.approve && review.unpublish_at.is_some_and(|at| at <= now) {
                return Err(ApiError::conflict(
                    "the requested expiry has passed; request changes so the page can be submitted with a new one",
                ));
            }
            let scheduled_at = review.publish_at.filter(|&at| at > now);
            // Record the decision before the publication it causes.
            let mut entry = history::Entry::new(
                &review.content,
                if input.approve {
                    Event::Approved
                } else {
                    Event::ChangesRequested
                },
                &access.id,
            );
            entry.feedback = input.feedback.clone();
            entry.publish_at = scheduled_at.filter(|_| input.approve);
            entry.unpublish_at = review.unpublish_at.filter(|_| input.approve);
            history::record(db, &entry, None)?;
            tell(db, &hooks, origin.as_deref(), &review, &entry)?;
            if input.approve {
                match scheduled_at {
                    Some(at) => {
                        schedule::store(db, &current, at, review.unpublish_at, &access.id)?;
                    }
                    None => {
                        publish(
                            db,
                            &hooks,
                            current,
                            Release {
                                by: &access.id,
                                via: Via::Review,
                                at: now,
                                unpublish_at: review.unpublish_at,
                            },
                        )?;
                    }
                }
                review.status = ReviewStatus::Approved;
            } else {
                review.status = ReviewStatus::ChangesRequested;
            }
            review.feedback = input.feedback;
            review.reviewed_by = Some(access.id);
            db.exec_drop(
                "UPDATE reviews SET data=? WHERE id=?",
                (json(&review)?, &id),
            )
            .map_err(db_error)?;
            uses::clear(db, uses::Source::Page(&review.id), uses::State::Review)?;
            Ok(Json(review))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_and_individual_scopes_are_segment_aware_and_unknown_ids_are_denied() {
        let org = Organization {
            revision: 0,
            members: vec![Member {
                id: "user".into(),
                name: "Editor".into(),
                role: Role::Editor,
                paths: vec!["/news".parse().unwrap()],
                groups: vec!["team".into()],
            }],
            groups: vec![Group {
                id: "team".into(),
                name: "Team".into(),
                paths: vec!["/about/team".parse().unwrap()],
                provider_group: String::new(),
            }],
        };
        assert!(resolve(org.clone(), "admin".into()).is_err());
        let access = resolve(org, "user".into()).unwrap();
        for path in ["/news", "/news/a", "/about/team", "/about/team/a"] {
            assert!(access.allows(&path.parse().unwrap()));
        }
        for path in ["/", "/newspaper", "/about", "/about/teams", "/News"] {
            assert!(!access.allows(&path.parse().unwrap()));
        }
        assert!(access.admin().is_err());
        assert!(access.reviewer().is_err());
    }
}
