//! The tools for shared items: finding, reading and writing them, and sending them to a reviewer.
use axum::extract::Path;
use mysql::prelude::Queryable;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{MAX_RESULTS, as_member, input};
use crate::{
    ApiError, AppState, Item, ItemTypeId, Json, Result,
    agents::Caller,
    db::{db_error, load_whole_table, parse},
    item_admin::{self, ItemReview},
    items, path_id,
};

#[derive(Deserialize)]
struct ItemsQuery {
    #[serde(default)]
    type_id: Option<ItemTypeId>,
    #[serde(default)]
    query: String,
}

pub(super) async fn list_items(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let input: ItemsQuery = input(arguments)?;
    let (items, reviews): (Vec<Item>, Vec<ItemReview>) = state
        .read_as(caller.editor.clone(), |db, _| {
            Ok((
                load_whole_table(db, "items")?,
                load_whole_table(db, "item_reviews")?,
            ))
        })
        .await?;
    let query = input.query.trim().to_lowercase();
    let mut found: Vec<&Item> = items
        .iter()
        .filter(|item| input.type_id.as_ref().is_none_or(|id| item.type_id == *id))
        .filter(|item| item.name.to_lowercase().contains(&query))
        .collect();
    found.sort_by_key(|item| item.name.to_lowercase());
    let total = found.len();
    let items: Vec<Value> = found
        .into_iter()
        .take(MAX_RESULTS)
        .map(|item| {
            let status = match item.published_revision {
                Some(revision) if revision == item.revision => "published",
                Some(_) => "published_with_draft_changes",
                None => "not_published",
            };
            let review = reviews.iter().find(|review| review.id == item.id);
            json!({
                "id": item.id,
                "type_id": item.type_id,
                "name": item.name,
                "revision": item.revision,
                "status": status,
                "review": review.map(|review| &review.status),
            })
        })
        .collect();
    Ok(json!({"total": total, "items": items}))
}

#[derive(Deserialize)]
struct ItemArgument {
    id: String,
}

pub(super) async fn get_item(state: &AppState, caller: &Caller, arguments: Value) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let id = input::<ItemArgument>(arguments)?.id;
    let uses = item_admin::live_uses(cms, member, Path(id.clone()))
        .await?
        .0;
    state
        .read_as(caller.editor.clone(), move |db, _| {
            let item = items::require_item(db, &path_id(&id)?)?;
            let review: Option<String> = db
                .exec_first("SELECT data FROM item_reviews WHERE id=?", (&id,))
                .map_err(db_error)?;
            let review = review.map(|raw| parse::<ItemReview>(&raw)).transpose()?;
            Ok(json!({
                "item": item,
                "review": review.map(|review| item_review_summary(&review)),
                "live_uses": uses,
            }))
        })
        .await
}

pub(super) async fn save_item(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let item: Item = if arguments.get("id").is_some() {
        let item: Item = input(arguments)?;
        let id = Path(item.id.to_string());
        item_admin::update(cms, member, id, Json(item)).await?.0
    } else if arguments.get("revision").is_some() {
        return Err(ApiError::bad("send the id that the revision belongs to"));
    } else {
        item_admin::create(cms, member, Json(input(arguments)?))
            .await?
            .1
            .0
    };
    Ok(json!({"id": item.id, "revision": item.revision}))
}

pub(super) async fn submit_item_for_review(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let (cms, member) = as_member(state, caller);
    let id = input::<ItemArgument>(arguments.clone())?.id;
    let review = item_admin::submit(cms, member, Path(id), Json(input(arguments)?))
        .await?
        .0;
    Ok(item_review_summary(&review))
}

fn item_review_summary(review: &ItemReview) -> Value {
    json!({
        "item_id": review.id,
        "revision": review.content.item.revision,
        "status": review.status,
        "submitted_by": review.submitted_by,
        "message": review.message,
        "feedback": review.feedback,
        "reviewed_by": review.reviewed_by,
    })
}
