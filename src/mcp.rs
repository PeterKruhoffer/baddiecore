//! `/mcp`: the Model Context Protocol over HTTP, written by hand on Axum. It is
//! stateless: each POST is one JSON-RPC message, answered with one JSON object.
//! It speaks revision 2026-07-28, which names its version in every request, and
//! the older revisions that open with `initialize`.
//!
//! Tools call the admin's own handlers, so an agent meets the same validation,
//! grants and revision checks as the member it acts for. No tool publishes,
//! schedules, deletes, or manages members and keys: a person makes those changes.
use std::collections::{BTreeMap, HashMap};

use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use mysql::prelude::Queryable;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::{
    ApiError, AppState, Bootstrap, ComponentType, ComponentTypeId, FieldValue, Item, ItemType,
    ItemTypeId, Json, Omitted, Page, PageId, Result, SitePath, Template, TemplateId,
    agents::{self, Caller},
    db::{StoredData, db_error, load_data, load_whole_table, parse, require_page},
    definitions::{self, Base},
    headless, history, item_admin, items, media, pages, path_id,
    search::{snippet, terms_of, text_of, visit_drafts},
    workflow::{self, Access},
};

mod catalog;

use catalog::{INSTRUCTIONS, Needs, TOOLS, Tool};

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 2] = ["2025-11-25", "2025-06-18"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const MAX_RESULTS: usize = 50;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;

/// A JSON-RPC error with its HTTP status.
struct RpcError(StatusCode, i64, String, Option<Value>);

impl RpcError {
    fn bad(code: i64, message: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, code, message.into(), None)
    }
}

pub(crate) async fn handle(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    // Stops a web page from driving a server that only its visitor can reach.
    state.origin.check(&headers)?;
    let Some(caller) = agents::authenticate(&state, &headers).await? else {
        let mut response =
            ApiError(StatusCode::UNAUTHORIZED, "sign in required".into()).into_response();
        let challenge = agents::challenge(&state, &headers).ok();
        if let Some(value) = challenge.and_then(|challenge| challenge.parse().ok()) {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, value);
        }
        return Ok(response);
    };
    let (id, outcome) = match serde_json::from_slice::<Value>(&body) {
        Err(_) => (
            Value::Null,
            Err(RpcError::bad(PARSE_ERROR, "the body is not valid JSON")),
        ),
        Ok(message) => {
            let Some(method) = message["method"].as_str() else {
                return Ok(reply(
                    Value::Null,
                    Err(RpcError::bad(
                        INVALID_REQUEST,
                        "send one JSON-RPC request per POST",
                    )),
                ));
            };
            // Notifications, such as notifications/initialized, need no answer.
            let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
                return Ok(StatusCode::ACCEPTED.into_response());
            };
            let outcome = respond(&state, &headers, &caller, method, &message["params"]).await;
            (id.clone(), outcome)
        }
    };
    Ok(reply(id, outcome))
}

fn reply(id: Value, outcome: std::result::Result<Value, RpcError>) -> Response {
    let (status, mut body) = match outcome {
        Ok(result) => (StatusCode::OK, json!({"result": result})),
        Err(RpcError(status, code, message, data)) => {
            let mut error = json!({"code": code, "message": message});
            if let Some(data) = data {
                error["data"] = data;
            }
            (status, json!({"error": error}))
        }
    };
    body["jsonrpc"] = "2.0".into();
    body["id"] = id;
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn respond(
    state: &AppState,
    headers: &HeaderMap,
    caller: &Caller,
    method: &str,
    params: &Value,
) -> std::result::Result<Value, RpcError> {
    let modern = check_version(headers, method, params)?;
    let server = json!({"name": "baddiecore", "version": env!("CARGO_PKG_VERSION")});
    let mut result = match method {
        "initialize" if !modern => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = LEGACY.iter().find(|v| **v == asked).unwrap_or(&LEGACY[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": server,
                "instructions": INSTRUCTIONS,
            })
        }
        "server/discover" if modern => json!({
            "supportedVersions": supported(),
            "capabilities": {"tools": {}},
            "_meta": {"io.modelcontextprotocol/serverInfo": server},
            "instructions": INSTRUCTIONS,
            "ttlMs": 3_600_000,
            "cacheScope": "public",
        }),
        "ping" if !modern => json!({}),
        "tools/list" => list_tools(state, caller).await?,
        "tools/call" => call_tool(state, caller, params).await?,
        _ => {
            let status = if modern {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            };
            return Err(RpcError(
                status,
                METHOD_NOT_FOUND,
                format!("unknown method: {method}"),
                None,
            ));
        }
    };
    if modern {
        result["resultType"] = "complete".into();
    }
    Ok(result)
}

fn supported() -> Vec<&'static str> {
    std::iter::once(MODERN).chain(LEGACY).collect()
}

/// Whether the request is of the 2026-07-28 revision. That revision requires the
/// headers to repeat the body, because proxies may route on them.
fn check_version(
    headers: &HeaderMap,
    method: &str,
    params: &Value,
) -> std::result::Result<bool, RpcError> {
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let sent = header("mcp-protocol-version");
    let unsupported = |version: &str| {
        RpcError(
            StatusCode::BAD_REQUEST,
            UNSUPPORTED_VERSION,
            "Unsupported protocol version".into(),
            Some(json!({"supported": supported(), "requested": version})),
        )
    };
    let Some(version) = params["_meta"][VERSION_KEY].as_str() else {
        return match sent {
            Some(MODERN) => Err(RpcError::bad(
                HEADER_MISMATCH,
                format!("Header mismatch: params._meta has no {VERSION_KEY}"),
            )),
            Some(version) if method != "initialize" && !LEGACY.contains(&version) => {
                Err(unsupported(version))
            }
            _ => Ok(false),
        };
    };
    let name = params["name"].as_str().filter(|_| method == "tools/call");
    for (header_name, sent, expected) in [
        (
            "MCP-Protocol-Version",
            sent.map(str::to_owned),
            Some(version),
        ),
        (
            "Mcp-Method",
            header("mcp-method").map(str::to_owned),
            Some(method),
        ),
        ("Mcp-Name", header("mcp-name").and_then(decode_header), name),
    ] {
        if expected.is_some() && sent.as_deref() != expected {
            return Err(RpcError::bad(
                HEADER_MISMATCH,
                format!("Header mismatch: {header_name} does not match the request body"),
            ));
        }
    }
    if version == MODERN {
        Ok(true)
    } else {
        Err(unsupported(version))
    }
}

/// Header values outside plain ASCII arrive as `=?base64?...?=`.
fn decode_header(value: &str) -> Option<String> {
    match value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="))
    {
        Some(encoded) => String::from_utf8(STANDARD.decode(encoded).ok()?).ok(),
        None => Some(value.to_owned()),
    }
}

/// The tools this caller may use, by its token and the member's current role.
async fn list_tools(state: &AppState, caller: &Caller) -> std::result::Result<Value, RpcError> {
    let access = state
        .read_as(caller.editor.clone(), |_, access| Ok(access))
        .await
        .map_err(|error| RpcError(error.0, INVALID_REQUEST, error.1, None))?;
    let tools: Vec<Value> = TOOLS
        .iter()
        .filter(|tool| match tool.needs {
            Needs::Read => true,
            Needs::Write => caller.write,
            Needs::Admin => caller.write && access.admin().is_ok(),
        })
        .map(Tool::definition)
        .collect();
    Ok(json!({"tools": tools, "ttlMs": 300_000, "cacheScope": "private"}))
}

/// Runs a tool. A failure it can recover from is a result with `isError`, which
/// clients show to the model; only an unknown tool is a protocol error.
async fn call_tool(
    state: &AppState,
    caller: &Caller,
    params: &Value,
) -> std::result::Result<Value, RpcError> {
    let name = params["name"].as_str().unwrap_or_default();
    let tool = TOOLS
        .iter()
        .find(|tool| tool.name == name)
        .ok_or_else(|| RpcError::bad(INVALID_PARAMS, format!("Unknown tool: {name}")))?;
    let (text, failed) = match run(state, caller, tool, params["arguments"].clone()).await {
        Ok(value) => (value.to_string(), false),
        Err(error) => (explain(error), true),
    };
    Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
}

/// Adds the next step to errors whose message only makes sense in the admin.
fn explain(ApiError(status, message): ApiError) -> String {
    match (status, message.as_str()) {
        (StatusCode::CONFLICT, ApiError::STALE_REVISION) => "Not saved: someone saved a newer revision after you read it. Read it again with get_page, get_item, or get_schema for a definition, then apply your change to that version.".into(),
        (StatusCode::NOT_FOUND, "not found") => "Not found. get_site lists pages, list_items lists shared items, and get_schema lists templates, component types and item types.".into(),
        (StatusCode::FORBIDDEN, _) => "Permission denied. get_site returns your role and the paths you may edit; an administrator can change them.".into(),
        _ => message,
    }
}

async fn run(state: &AppState, caller: &Caller, tool: &Tool, arguments: Value) -> Result<Value> {
    if tool.needs != Needs::Read && !caller.write {
        return Err(ApiError::bad(
            "This connection is read-only. The user can connect again and choose read and write.",
        ));
    }
    let mut arguments = match arguments {
        Value::Null => Map::new(),
        Value::Object(arguments) => arguments,
        _ => return Err(ApiError::bad("arguments must be an object")),
    };
    tool.check(&arguments)?;
    arguments.values_mut().for_each(encode_richtext);
    let arguments = Value::Object(arguments);
    let editor = caller.editor.clone();
    let (cms, member) = (State(state.clone()), Extension(editor.clone()));
    match tool.name {
        "get_site" => get_site(crate::bootstrap(cms, member).await?.0),
        "search" => {
            let input = input(arguments)?;
            state
                .read_as(editor, move |db, access| search(db, &access, &input))
                .await
        }
        "get_schema" => {
            let data = state.read_as(editor, |db, _| load_data(db, false)).await?;
            get_schema(data, input(arguments)?)
        }
        "list_media" => {
            let media = state.read_as(editor, |db, _| media::list(db)).await?;
            list_media(&media, input(arguments)?)
        }
        "get_page" => {
            let id = find_page(state, caller, input(arguments)?).await?;
            state
                .read_as(editor, move |db, access| {
                    let page = require_page(db, &id)?;
                    access.page(&page.slug)?;
                    let review: Option<String> = db
                        .exec_first("SELECT data FROM reviews WHERE id=?", (&id,))
                        .map_err(db_error)?;
                    let review = review
                        .map(|raw| parse::<workflow::Review>(&raw))
                        .transpose()?
                        .filter(|review| access.allows(&review.content.page.slug));
                    Ok(json!({"page": page, "review": review.map(|r| review_summary(&r))}))
                })
                .await
        }
        "list_items" => {
            let (items, reviews) = state
                .read_as(editor, |db, _| {
                    Ok((
                        load_whole_table(db, "items")?,
                        load_whole_table(db, "item_reviews")?,
                    ))
                })
                .await?;
            list_items(&items, &reviews, input(arguments)?)
        }
        "get_item" => {
            let id = input::<ItemArgument>(arguments)?.id;
            let uses = item_admin::live_uses(cms, member, Path(id.clone()))
                .await?
                .0;
            state
                .read_as(editor, move |db, _| {
                    let item = items::require_item(db, &path_id(&id)?)?;
                    let review: Option<String> = db
                        .exec_first("SELECT data FROM item_reviews WHERE id=?", (&id,))
                        .map_err(db_error)?;
                    let review = review
                        .map(|raw| parse::<item_admin::ItemReview>(&raw))
                        .transpose()?;
                    Ok(json!({
                        "item": item,
                        "review": review.map(|review| item_review_summary(&review)),
                        "live_uses": uses,
                    }))
                })
                .await
        }
        "save_item" => {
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
        "submit_item_for_review" => {
            let id = input::<ItemArgument>(arguments.clone())?.id;
            let review = item_admin::submit(cms, member, Path(id), Json(input(arguments)?))
                .await?
                .0;
            Ok(item_review_summary(&review))
        }
        "get_history" => {
            let id = find_page(state, caller, input(arguments)?).await?;
            output(history::list(cms, member, Path(id.into())).await?.0)
        }
        "create_page" => {
            let page = pages::create_page(cms, member, Json(input(arguments)?))
                .await?
                .1
                .0;
            Ok(page_summary(&page))
        }
        "save_page" => {
            let update: pages::PageUpdate = input(arguments)?;
            let id = Path(update.page.id.to_string());
            Ok(page_summary(
                &pages::update_page(cms, member, id, Json(update)).await?.0,
            ))
        }
        "set_fields" => {
            let change: FieldChange = input(arguments)?;
            let id = find_page(state, caller, PageArgument { page: change.page }).await?;
            let mut page = state
                .read_as(editor, move |db, access| {
                    let page = require_page(db, &id)?;
                    access.page(&page.slug)?;
                    Ok(page)
                })
                .await?;
            let fields = match &change.component_id {
                None => &mut page.fields,
                Some(id) => {
                    &mut page
                        .components
                        .iter_mut()
                        .find(|component| component.id == *id)
                        .ok_or_else(|| {
                            ApiError::bad(format!(
                                "the page has no component {id}; get_page lists its components"
                            ))
                        })?
                        .fields
                }
            };
            for (name, value) in change.fields {
                match value {
                    Some(value) => fields.insert(name, value),
                    None => fields.remove(&name),
                };
            }
            // The save compares this with the stored revision under the lock, so a
            // save between the read above and that check still fails.
            page.revision = change.revision;
            let id = Path(page.id.to_string());
            Ok(page_summary(
                &pages::update_page(cms, member, id, Json(page.into()))
                    .await?
                    .0,
            ))
        }
        "preview_link" => {
            let id = find_page(state, caller, input(arguments)?).await?;
            output(
                headless::issue_preview(
                    cms,
                    member,
                    Path(id.into()),
                    axum::extract::Query(Default::default()),
                    axum::extract::Query(Default::default()),
                )
                .await?
                .0,
            )
        }
        "submit_for_review" => {
            let submission: Submission = input(arguments)?;
            let time = |name: &str, value: Option<String>| {
                value
                    .map(|time| {
                        unix_time(&time).ok_or_else(|| {
                            ApiError::bad(format!(
                                "{name} must be a time with a zone, such as 2026-12-31T09:00:00+01:00"
                            ))
                        })
                    })
                    .transpose()
            };
            let publish_at = time("publish_at", submission.publish_at)?;
            let unpublish_at = time("unpublish_at", submission.unpublish_at)?;
            let page = PageArgument {
                page: submission.page,
            };
            let id = find_page(state, caller, page).await?;
            let body = input(json!({
                "revision": submission.revision,
                "publish_at": publish_at,
                "unpublish_at": unpublish_at,
                "message": submission.message,
            }))?;
            let review = workflow::submit(cms, member, Path(id.into()), Json(body))
                .await?
                .0;
            Ok(review_summary(&review))
        }
        "save_component_type" => {
            let (item, base, dry_run) =
                definition::<ComponentType>(arguments, || ComponentTypeId::new().to_string())?;
            let item = definitions::save(state, editor, item, base, dry_run).await?;
            Ok(
                json!({"saved": !dry_run, "revision": definitions::revision(&item)?, "component_type": item}),
            )
        }
        "save_template" => {
            let (item, base, dry_run) =
                definition::<Template>(arguments, || TemplateId::new().to_string())?;
            let item = definitions::save(state, editor, item, base, dry_run).await?;
            Ok(
                json!({"saved": !dry_run, "revision": definitions::revision(&item)?, "template": item}),
            )
        }
        "save_item_type" => {
            let id = arguments["name"].as_str().map(ItemTypeId::from_name);
            let (item, base, dry_run) = definition::<ItemType>(arguments, || {
                id.unwrap_or_else(ItemTypeId::new).to_string()
            })?;
            let item = definitions::save(state, editor, item, base, dry_run).await?;
            Ok(
                json!({"saved": !dry_run, "revision": definitions::revision(&item)?, "item_type": item}),
            )
        }
        name => Err(ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("{name} is not implemented"),
        )),
    }
}

fn input<T: DeserializeOwned>(arguments: Value) -> Result<T> {
    serde_json::from_value(arguments).map_err(|error| ApiError::bad(error.to_string()))
}

fn output(value: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("serialization failed: {error}"),
        )
    })
}

/// Rich text is stored as a string of JSON, but models often send the document
/// itself. Objects are never field values, so a document is unambiguous.
fn encode_richtext(value: &mut Value) {
    match value {
        Value::Object(map) if map.get("type").is_some_and(|kind| kind == "doc") => {
            *value = Value::String(value.to_string());
        }
        Value::Object(map) => map.values_mut().for_each(encode_richtext),
        Value::Array(items) => items.iter_mut().for_each(encode_richtext),
        _ => {}
    }
}

#[derive(Deserialize)]
struct PageArgument {
    page: String,
}

#[derive(Deserialize)]
struct ItemArgument {
    id: String,
}

#[derive(Deserialize)]
struct FieldChange {
    page: String,
    revision: i64,
    component_id: Option<String>,
    fields: BTreeMap<String, Option<FieldValue>>,
}

#[derive(Deserialize)]
struct Submission {
    page: String,
    revision: i64,
    #[serde(default)]
    publish_at: Option<String>,
    #[serde(default)]
    unpublish_at: Option<String>,
    #[serde(default)]
    message: String,
}

/// Resolves a path or ID. The caller checks access to the page itself.
async fn find_page(state: &AppState, caller: &Caller, input: PageArgument) -> Result<PageId> {
    let Some(path) = SitePath::parse(&input.page) else {
        return path_id(&input.page);
    };
    state
        .read_as(caller.editor.clone(), move |db, access| {
            access.page(&path)?;
            let id: Option<String> = db
                .exec_first("SELECT id FROM pages WHERE slug=?", (&path,))
                .map_err(db_error)?;
            path_id(&id.ok_or_else(ApiError::not_found)?)
        })
        .await
}

fn page_summary(page: &Page) -> Value {
    json!({"id": page.id, "slug": page.slug, "audience": page.audience, "revision": page.revision})
}

fn review_summary(review: &workflow::Review) -> Value {
    json!({
        "page_id": review.id,
        "revision": review.content.page.revision,
        "status": review.status,
        "submitted_by": review.submitted_by,
        "message": review.message,
        "feedback": review.feedback,
        "reviewed_by": review.reviewed_by,
        "publish_at": review.publish_at,
        "unpublish_at": review.unpublish_at,
    })
}

fn item_review_summary(review: &item_admin::ItemReview) -> Value {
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

#[derive(Deserialize)]
struct ItemsQuery {
    #[serde(default)]
    type_id: Option<ItemTypeId>,
    #[serde(default)]
    query: String,
}

fn list_items(
    items: &[Item],
    reviews: &[item_admin::ItemReview],
    input: ItemsQuery,
) -> Result<Value> {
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

fn get_site(data: Bootstrap<Omitted, workflow::SubmittedPage>) -> Result<Value> {
    let pages: Vec<Value> = data
        .pages
        .iter()
        .map(|page| {
            let status = match page.published_revision {
                Some(revision) if revision == page.revision => "published",
                Some(_) => "published_with_draft_changes",
                None if data
                    .previously_published
                    .iter()
                    .any(|id| page.id == id.as_str()) =>
                {
                    "unpublished"
                }
                None => "never_published",
            };
            let review = data.reviews.iter().find(|review| review.id == page.id);
            let schedule = data.schedules.iter().find(|item| item.page_id == page.id);
            let expiry = data.expiries.iter().find(|item| item.page_id == page.id);
            json!({
                "id": page.id,
                "title": page.title,
                "slug": page.slug,
                "template_id": page.template_id,
                "audience": page.audience,
                "live_for_members": page.published_revision.map(|_| {
                    data.live_for_members.iter().any(|id| page.id == id.as_str())
                }),
                "revision": page.revision,
                "status": status,
                "review": review.map(|review| &review.status),
                "scheduled_for": schedule.map(|schedule| schedule.publish_at),
                "unpublish_at": expiry.map(|expiry| expiry.unpublish_at),
            })
        })
        .collect();
    let templates: Vec<Value> = data
        .templates
        .iter()
        .map(|template| json!({"id": template.id, "name": template.name}))
        .collect();
    Ok(
        json!({"you": data.access, "pages": pages, "templates": templates, "member_groups": data.member_groups.groups}),
    )
}

#[derive(Deserialize)]
struct SearchQuery {
    query: String,
}

fn search(db: &mut impl Queryable, access: &Access, input: &SearchQuery) -> Result<Value> {
    let terms = terms_of(&input.query)?;
    let matches = |text: &str| {
        let text = text.to_lowercase();
        terms.iter().all(|term| text.contains(term))
    };
    let data = load_data(db, false)?;
    let component_types: HashMap<&ComponentTypeId, &ComponentType> =
        data.component_types.iter().map(|c| (&c.id, c)).collect();
    let mut total = 0;
    let mut results = Vec::new();
    // Writing a result costs more than finding it, so only returned ones are written.
    let mut found = |result: &dyn Fn() -> Value| {
        total += 1;
        if results.len() < MAX_RESULTS {
            results.push(result());
        }
    };
    visit_drafts(db, access, "id", |page| {
        let template = data.templates.iter().find(|t| t.id == page.template_id);
        let text = text_of(template.map_or(&[], |t| &t.fields), &page.fields);
        if matches(&format!("{} {} {text}", page.title, page.slug)) {
            found(&|| {
                json!({
                    "page_id": page.id, "slug": page.slug, "title": page.title,
                    "revision": page.revision, "component_id": null, "snippet": snippet(&text, &terms),
                })
            });
        }
        for component in &page.components {
            let Some(component_type) = component_types.get(&component.type_id) else {
                continue;
            };
            let text = text_of(&component_type.fields, &component.fields);
            if matches(&text) {
                found(&|| {
                    json!({
                        "page_id": page.id, "slug": page.slug, "title": page.title,
                        "revision": page.revision, "component_id": component.id,
                        "component_type": component_type.name, "snippet": snippet(&text, &terms),
                    })
                });
            }
        }
    })?;
    for item in &load_whole_table::<Item>(db, "items")? {
        let kind = data.item_types.iter().find(|t| t.id == item.type_id);
        let text = text_of(kind.map_or(&[], |t| &t.fields), &item.fields);
        if matches(&format!("{} {text}", item.name)) {
            found(&|| {
                json!({
                    "item_id": item.id, "name": item.name, "type_id": item.type_id,
                    "revision": item.revision, "snippet": snippet(&text, &terms),
                })
            });
        }
    }
    Ok(json!({"total": total, "results": results}))
}

#[derive(Deserialize)]
struct SchemaQuery {
    #[serde(default)]
    template_id: Option<TemplateId>,
}

fn get_schema(mut data: StoredData, query: SchemaQuery) -> Result<Value> {
    if let Some(id) = query.template_id {
        data.templates.retain(|template| template.id == id);
        let template = data.templates.first().ok_or_else(ApiError::not_found)?;
        let allowed = definitions::with_nested_types(
            template
                .regions
                .iter()
                .flat_map(|region| &region.allowed_component_types),
            &data.component_types,
        );
        data.component_types
            .retain(|component_type| allowed.contains(&component_type.id));
    }
    fn with_revision<T: serde::Serialize>(items: &[T]) -> Result<Vec<Value>> {
        items
            .iter()
            .map(|item| {
                let mut value = output(item)?;
                value["revision"] = definitions::revision(item)?.into();
                // Stored templates omit an empty list, but save_template requires one.
                if value.get("fields").is_none() {
                    value["fields"] = json!([]);
                }
                Ok(value)
            })
            .collect()
    }
    let mut component_types = with_revision(&data.component_types)?;
    for component_type in &mut component_types {
        // As for fields: stored without an empty list, which save_component_type requires.
        if component_type.get("regions").is_none() {
            component_type["regions"] = json!([]);
        }
    }
    Ok(json!({
        "templates": with_revision(&data.templates)?,
        "component_types": component_types,
        "item_types": with_revision(&data.item_types)?,
        "values": {
            "text": "String. textarea may hold line breaks.",
            "url": "String: a path such as /about, the path of a file from list_media, an http(s) URL, or a mailto: or tel: address.",
            "richtext": "A Tiptap document, such as {\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"Hello\",\"marks\":[{\"type\":\"bold\"}]}]}]}. Nodes: paragraph, heading (attrs.level 2 or 3), bulletList, orderedList, listItem, blockquote, hardBreak. Marks: bold, italic, underline, strike, link (attrs.href, which takes what a url field takes, attrs.new_tab, true to open it in a new tab, and attrs.page, the ID of the page it leads to, so the link follows the page when it moves). A field's richtext.features limits these. get_page returns the document as a string.",
            "media": "String: an image id from list_media.",
            "file": "String: a PDF id from list_media.",
            "boolean": "true or false.",
            "number": "A JSON number.",
            "date": "String such as 2026-12-31.",
            "select": "String: the value, not the label, of one of the field's options.",
            "page": "String: a page id from get_site. Choose one whose template is in the field's templates, when it has any.",
            "pages": "An ordered list of such page ids, each once.",
            "item": "String: the id, from list_items, of an item whose type the field's item_types include.",
            "items": "An ordered list of such item ids, each once.",
            "group": "A list of objects, each holding the group's own fields.",
        },
    }))
}

#[derive(Deserialize)]
struct MediaQuery {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    kind: Option<MediaKind>,
}

/// The kind of field that accepts a file.
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum MediaKind {
    Media,
    File,
}

fn list_media(media: &[media::LibraryItem], input: MediaQuery) -> Result<Value> {
    let query = input.query.unwrap_or_default().trim().to_lowercase();
    let mut found: Vec<Value> = media
        .iter()
        .filter(|item| {
            input
                .kind
                .as_ref()
                .is_none_or(|kind| (*kind == MediaKind::Media) == item.media.is_image())
        })
        .filter(|item| {
            format!(
                "{}\n{}\n{}",
                item.media.filename, item.media.alt, item.folder
            )
            .to_lowercase()
            .contains(&query)
        })
        .map(|item| {
            json!({
                "id": item.media.id,
                "filename": item.media.filename,
                "alt": item.media.alt,
                "folder": item.folder,
                "content_type": item.media.content_type,
                "path": item.media.path(),
                "audience": item.media.audience,
            })
        })
        .collect();
    let total = found.len();
    found.truncate(MAX_RESULTS);
    Ok(json!({"total": total, "media": found}))
}

/// Splits a definition from the arguments about saving it.
fn definition<T: DeserializeOwned>(
    mut arguments: Value,
    new_id: impl FnOnce() -> String,
) -> Result<(T, Base, bool)> {
    #[derive(Deserialize)]
    struct Saving {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        revision: Option<String>,
        #[serde(default)]
        dry_run: bool,
    }
    let saving: Saving = input(arguments.clone())?;
    if saving.id.is_none() {
        if saving.revision.is_some() {
            return Err(ApiError::bad("send the id that the revision belongs to"));
        }
        arguments["id"] = new_id().into();
    }
    let base = saving.revision.map_or(Base::New, Base::Revision);
    Ok((input(arguments)?, base, saving.dry_run))
}

/// Unix seconds of an RFC 3339 time such as `2026-12-31T09:00:00+01:00`.
/// Seconds are optional; the zone is not.
fn unix_time(value: &str) -> Option<i64> {
    let (date, time) = value.split_once(['T', ' '])?;
    if !definitions::is_date(date) {
        return None;
    }
    let number = |text: &str, max: i64| {
        (text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<i64>().ok())
            .flatten()
            .filter(|n| *n <= max)
    };
    let (time, offset) = if let Some(time) = time.strip_suffix(['Z', 'z']) {
        (time, 0)
    } else {
        let at = time.rfind(['+', '-'])?;
        let (hours, minutes) = time[at + 1..].split_once(':')?;
        let offset = number(hours, 23)? * 3600 + number(minutes, 59)? * 60;
        (
            &time[..at],
            if time[at..].starts_with('-') {
                -offset
            } else {
                offset
            },
        )
    };
    let mut parts = time.split(':');
    let (hour, minute) = (number(parts.next()?, 23)?, number(parts.next()?, 59)?);
    let second = parts.next().map_or(Some(0), |second| number(second, 59))?;
    if parts.next().is_some() {
        return None;
    }
    // Days since 1970-01-01, counting years from March so leap days come last.
    let part = |range: std::ops::Range<usize>| date[range].parse::<i64>().ok();
    let (year, month, day) = (part(0..4)?, part(5..7)?, part(8..10)?);
    let year = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days =
        year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + day_of_year
            - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_need_a_zone_and_convert_across_leap_days() {
        // Expected values from GNU date: date -d <time> +%s
        for (time, expected) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2024-02-29T23:59:59Z", 1_709_251_199),
            ("2024-03-01T00:00Z", 1_709_251_200),
            ("2026-12-31T09:00:00+01:00", 1_798_704_000),
            ("2026-12-31T09:00:00-05:30", 1_798_727_400),
        ] {
            assert_eq!(unix_time(time), Some(expected), "{time}");
        }
        for bad in [
            "2026-12-31T09:00:00",
            "2026-02-30T09:00:00Z",
            "2026-12-31T24:00:00Z",
            "2026-12-31",
            "tomorrow",
        ] {
            assert_eq!(unix_time(bad), None, "{bad}");
        }
    }
}
