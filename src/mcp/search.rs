//! The tool that finds text in pages, components and shared items.
use std::collections::HashMap;

use mysql::prelude::Queryable;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{MAX_RESULTS, input};
use crate::{
    AppState, ComponentType, ComponentTypeId, Item, Result,
    agents::Caller,
    db::{load_data, load_whole_table},
    search::{snippet, terms_of, text_of, visit_drafts},
    workflow::Access,
};

#[derive(Deserialize)]
struct SearchQuery {
    query: String,
}

pub(super) async fn search(state: &AppState, caller: &Caller, arguments: Value) -> Result<Value> {
    let query: SearchQuery = input(arguments)?;
    state
        .read_as(caller.editor.clone(), move |db, access| {
            find(db, &access, &query.query)
        })
        .await
}

fn find(db: &mut impl Queryable, access: &Access, query: &str) -> Result<Value> {
    let terms = terms_of(query)?;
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
