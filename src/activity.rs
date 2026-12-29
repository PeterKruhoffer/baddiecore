//! What an open admin asks every 15 seconds: whether reviews or publications changed, who else has
//! what open, and which revision the draft on screen has by now. Never takes the `cms_lock` row.
use std::collections::BTreeSet;

use axum::{Extension, extract::State};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, ItemId, Json, PageId, Result, SitePath, auth,
    db::{PAGE_DATA, db_error},
    workflow::{self, Access, Names},
};

/// How long a tab that stopped asking counts as open. Browsers let a hidden tab ask only once a
/// minute, so a shorter time would make people come and go.
const GONE_AFTER_SECONDS: i64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
enum Opened {
    Page(PageId),
    Item(ItemId),
}

impl Opened {
    fn key(&self) -> (&'static str, &str) {
        match self {
            Self::Page(id) => ("page", id.as_str()),
            Self::Item(id) => ("item", id.as_str()),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Question {
    /// Tells the tabs of one member apart. The tab makes it up.
    tab: String,
    /// None when the tab shows something else, or closes.
    open: Option<Opened>,
}

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Person {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct OpenElsewhere {
    #[serde(flatten)]
    opened: Opened,
    by: Person,
}

#[derive(Debug, Serialize)]
struct Draft {
    revision: i64,
    /// Unix seconds. None for shared items, whose saves are not recorded.
    edited_at: Option<i64>,
    edited_by: Option<Person>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Activity {
    /// The newest entry of each history, which changes when anyone submits, decides or publishes.
    page_history: Option<i64>,
    item_history: Option<i64>,
    /// What other tabs have open, also this member's own, without pages the member may not see.
    open: BTreeSet<OpenElsewhere>,
    /// The stored draft of what this tab has open.
    draft: Option<Draft>,
}

pub(crate) async fn ask(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(Question { tab, open }): Json<Question>,
) -> Result<Json<Activity>> {
    let tab = uuid::Uuid::parse_str(&tab)
        .map_err(|error| ApiError::bad(format!("tab: {error}")))?
        .to_string();
    state
        .db
        .unlocked(move |db| {
            let (access, names) = workflow::access_with_names(db, editor)?;
            let draft = match &open {
                Some(open) => find_draft(db, &access, &names, open)?,
                None => None,
            };
            match open.filter(|_| draft.is_some()) {
                Some(open) => {
                    let (kind, id) = open.key();
                    db.exec_drop(
                        "REPLACE INTO open_tabs(member_id,tab,kind,open_id,seen_at) VALUES(?,?,?,?,UNIX_TIMESTAMP())",
                        (&access.id, &tab, kind, id),
                    )
                }
                None => db.exec_drop(
                    "DELETE FROM open_tabs WHERE member_id=? AND tab=?",
                    (&access.id, &tab),
                ),
            }
            .map_err(db_error)?;
            let open = open_elsewhere(db, &access, &names, &tab)?;
            let (page_history, item_history) = db
                .query_first(
                    "SELECT (SELECT MAX(id) FROM page_history),(SELECT MAX(id) FROM item_history)",
                )
                .map_err(db_error)?
                .unwrap_or_default();
            Ok(Json(Activity {
                page_history,
                item_history,
                open,
                draft,
            }))
        })
        .await
}

/// The draft as it is stored, or None when it is gone or the member may not see it.
fn find_draft(
    db: &mut impl Queryable,
    access: &Access,
    names: &Names,
    open: &Opened,
) -> Result<Option<Draft>> {
    match open {
        Opened::Page(id) => {
            let row: Option<(String, i64, Option<i64>, Option<String>)> = db
                .exec_first(
                    format!("SELECT slug,JSON_VALUE({PAGE_DATA},'$.revision' RETURNING SIGNED),edited_at,edited_by FROM pages LEFT JOIN draft_edits ON page_id=id WHERE id=?"),
                    (id,),
                )
                .map_err(db_error)?;
            Ok(row.filter(|(slug, ..)| may_see(access, slug)).map(
                |(_, revision, edited_at, edited_by)| Draft {
                    revision,
                    edited_at,
                    edited_by: edited_by.map(|id| Person {
                        name: names.get(&id).unwrap_or(&id).clone(),
                        id,
                    }),
                },
            ))
        }
        Opened::Item(id) => Ok(db
            .exec_first(
                "SELECT JSON_VALUE(data,'$.revision' RETURNING SIGNED) FROM items WHERE id=?",
                (id,),
            )
            .map_err(db_error)?
            .map(|revision| Draft {
                revision,
                edited_at: None,
                edited_by: None,
            })),
    }
}

fn may_see(access: &Access, slug: &str) -> bool {
    SitePath::parse(slug).is_some_and(|slug| access.allows(&slug))
}

struct Row {
    member: String,
    tab: String,
    kind: String,
    id: String,
    slug: Option<String>,
}

/// Reads the whole table, which has one row for each tab that is open now.
fn open_elsewhere(
    db: &mut impl Queryable,
    access: &Access,
    names: &Names,
    this_tab: &str,
) -> Result<BTreeSet<OpenElsewhere>> {
    let rows: Vec<(Row, bool)> = db
        .exec_map(
            "SELECT o.member_id,o.tab,o.kind,o.open_id,p.slug,o.seen_at<=UNIX_TIMESTAMP()-? FROM open_tabs o LEFT JOIN pages p ON o.kind='page' AND p.id=o.open_id",
            (GONE_AFTER_SECONDS,),
            |(member, tab, kind, id, slug, gone)| {
                let row = Row {
                    member,
                    tab,
                    kind,
                    id,
                    slug,
                };
                (row, gone)
            },
        )
        .map_err(db_error)?;
    let mut open = BTreeSet::new();
    for (row, gone) in rows {
        if gone {
            // By its key, so that this waits for no other tab. It may have asked again since.
            db.exec_drop(
                "DELETE FROM open_tabs WHERE member_id=? AND tab=? AND seen_at<=UNIX_TIMESTAMP()-?",
                (&row.member, &row.tab, GONE_AFTER_SECONDS),
            )
            .map_err(db_error)?;
            continue;
        }
        if row.member == access.id && row.tab == this_tab {
            continue;
        }
        let opened = match row.kind.as_str() {
            "page" if row.slug.is_some_and(|slug| may_see(access, &slug)) => {
                row.id.parse().ok().map(Opened::Page)
            }
            "item" => row.id.parse().ok().map(Opened::Item),
            _ => None,
        };
        // Someone who is no longer a member has no name here.
        if let (Some(opened), Some(name)) = (opened, names.get(&row.member)) {
            open.insert(OpenElsewhere {
                opened,
                by: Person {
                    name: name.clone(),
                    id: row.member,
                },
            });
        }
    }
    Ok(open)
}
