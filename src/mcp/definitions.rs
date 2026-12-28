//! The tools for templates, component types and item types: reading and saving them.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{input, output};
use crate::{
    ApiError, AppState, ComponentType, ComponentTypeId, ItemType, ItemTypeId, Result, Template,
    TemplateId,
    agents::Caller,
    db::load_data,
    definitions::{self, Base, SchemaChange},
};

#[derive(Deserialize)]
struct SchemaQuery {
    #[serde(default)]
    template_id: Option<TemplateId>,
}

pub(super) async fn get_schema(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let query: SchemaQuery = input(arguments)?;
    let mut data = state
        .read_as(caller.editor.clone(), |db, _| load_data(db, false))
        .await?;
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
    fn with_revision<T: Serialize>(items: &[T]) -> Result<Vec<Value>> {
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
            "richtext": "A Tiptap document, such as {\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"Hello\",\"marks\":[{\"type\":\"bold\"}]}]}]}. Nodes: paragraph, heading (attrs.level 2 or 3), bulletList, orderedList, listItem, blockquote, table, hardBreak. A table is directly in the doc and holds tableRow nodes, each with the same number of tableCell or tableHeader nodes, which hold paragraphs and lists: {\"type\":\"table\",\"content\":[{\"type\":\"tableRow\",\"content\":[{\"type\":\"tableHeader\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"Year\"}]}]}]}]}. Use tableHeader for the first row or column when it names the others. Cells cannot be merged. attrs.striped, true on the table, shades every other row. Marks: bold, italic, underline, strike, link (attrs.href, which takes what a url field takes, attrs.new_tab, true to open it in a new tab, and attrs.page, the ID of the page it leads to, so the link follows the page when it moves). A field's richtext.features limits these. get_page returns the document as a string.",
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

pub(super) async fn save_component_type(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let new_id = || ComponentTypeId::new().to_string();
    save::<ComponentType>(state, caller, arguments, "component_type", new_id).await
}

pub(super) async fn save_template(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let new_id = || TemplateId::new().to_string();
    save::<Template>(state, caller, arguments, "template", new_id).await
}

pub(super) async fn save_item_type(
    state: &AppState,
    caller: &Caller,
    arguments: Value,
) -> Result<Value> {
    let named = arguments["name"].as_str().map(ItemTypeId::from_name);
    let new_id = || named.unwrap_or_else(ItemTypeId::new).to_string();
    save::<ItemType>(state, caller, arguments, "item_type", new_id).await
}

/// `answer_key` is what the answer calls the saved definition.
async fn save<T>(
    state: &AppState,
    caller: &Caller,
    mut arguments: Value,
    answer_key: &str,
    new_id: impl FnOnce() -> String,
) -> Result<Value>
where
    T: Serialize + DeserializeOwned + Send + 'static,
    for<'a> SchemaChange<'a>: From<&'a T>,
{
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
    let dry_run = saving.dry_run;
    let saved: T = definitions::save(
        state,
        caller.editor.clone(),
        input(arguments)?,
        base,
        dry_run,
    )
    .await?;
    Ok(json!({"saved": !dry_run, "revision": definitions::revision(&saved)?, answer_key: saved}))
}
