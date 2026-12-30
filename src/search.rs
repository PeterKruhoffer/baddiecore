//! Finding draft content by its words: `GET /api/admin/search`, and the text and
//! snippets that the MCP search tool shares with it.
use axum::{
    Extension,
    extract::{Query, State},
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    ApiError, AppState, Component, ComponentType, Field, FieldKind, Fields, Json, PageId, Result,
    SitePath, TemplateId, auth,
    db::{db_error, parse},
    definitions::load_by_id,
    fields::visit_values,
    richtext::Icon,
    workflow::Access,
};

const MAX_COMPONENTS: usize = 100;

#[derive(Deserialize)]
pub(crate) struct Search {
    query: String,
}

#[derive(Serialize)]
pub(crate) struct FoundComponents {
    /// Matching components, of which `components` holds the first.
    total: usize,
    components: Vec<FoundComponent>,
}

#[derive(Serialize)]
struct FoundComponent {
    page_id: PageId,
    component_id: String,
    component_type: String,
    snippet: String,
}

/// The query's words in lowercase.
pub(crate) fn terms_of(query: &str) -> Result<Vec<String>> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return Err(ApiError::bad("query needs at least one word"));
    }
    Ok(terms)
}

/// Finds components in the drafts the member may open. Every word must be in the component or
/// in its page's title or path, and at least one in the component itself.
pub(crate) async fn components(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Query(search): Query<Search>,
) -> Result<Json<FoundComponents>> {
    let terms = terms_of(&search.query)?;
    state
        .read_as(editor, move |db, access| {
            let types = load_by_id::<ComponentType>(db)?;
            let mut found = FoundComponents {
                total: 0,
                components: Vec::new(),
            };
            visit_drafts(db, &access, "slug", |page| {
                let around = format!("{} {}", page.title, page.slug).to_lowercase();
                for component in page.components {
                    let kind = types.get(&component.type_id);
                    let name = kind.map_or("Unknown component", |kind| &kind.name);
                    let text = text_of(kind.map_or(&[], |kind| &kind.fields), &component.fields);
                    let own = format!("{name} {text}").to_lowercase();
                    let mut in_own = terms.iter().map(|term| own.contains(term));
                    if !in_own.any(|found| found)
                        || !terms
                            .iter()
                            .all(|term| own.contains(term) || around.contains(term))
                    {
                        continue;
                    }
                    found.total += 1;
                    if found.components.len() < MAX_COMPONENTS {
                        found.components.push(FoundComponent {
                            page_id: page.id.clone(),
                            component_id: component.id,
                            component_type: name.into(),
                            snippet: snippet(&text, &terms),
                        });
                    }
                }
            })?;
            Ok(Json(found))
        })
        .await
}

/// What the searches read of a page draft. Only `PAGE_DATA` gives its audience correctly, so
/// that is left out. With `PAGE_DATA`, a search of pages for members took three times as long,
/// because MySQL rewrites the JSON of each.
#[derive(Deserialize)]
pub(crate) struct SearchedPage {
    pub(crate) id: PageId,
    pub(crate) title: String,
    pub(crate) slug: SitePath,
    pub(crate) template_id: TemplateId,
    pub(crate) components: Vec<Component>,
    #[serde(default)]
    pub(crate) fields: Fields,
    pub(crate) revision: i64,
}

/// Gives `visit` each page draft that `access` may open, in the order of the column `order`.
/// One page at a time, so the drafts are never all in memory.
pub(crate) fn visit_drafts(
    db: &mut impl Queryable,
    access: &Access,
    order: &str,
    mut visit: impl FnMut(SearchedPage),
) -> Result<()> {
    let rows = db
        .query_iter(format!("SELECT data FROM pages ORDER BY {order}"))
        .map_err(db_error)?;
    for row in rows {
        let raw: String = mysql::from_row(row.map_err(db_error)?);
        let page: SearchedPage = parse(&raw)?;
        if access.allows(&page.slug) {
            visit(page);
        }
    }
    Ok(())
}

/// The words a reader would see in these values: no media, file, page or item values.
/// A date reads as `YYYY-MM-DD`, as it is stored.
/// Any whitespace may be between them, which `snippet` tidies for the few texts it shows.
pub(crate) fn text_of(fields: &[Field], values: &Fields) -> String {
    let mut text = String::new();
    visit_values(fields, values, &mut |field, value| {
        let Some(value) = value.as_str() else { return };
        match field.kind {
            FieldKind::Media | FieldKind::File | FieldKind::Page | FieldKind::Item => return,
            FieldKind::Richtext => match serde_json::from_str::<Value>(value) {
                Ok(document @ Value::Object(_)) => {
                    let icons = field
                        .richtext
                        .as_ref()
                        .map_or(&[][..], |config| &config.icons);
                    richtext_text(&document, icons, &mut text);
                }
                _ => text.push_str(value),
            },
            FieldKind::Select => {
                let option = field.options.iter().find(|option| option.value == value);
                text.push_str(option.map_or(value, |option| &option.label));
            }
            _ => text.push_str(value),
        }
        text.push(' ');
    });
    text
}

fn richtext_text(node: &Value, icons: &[Icon], text: &mut String) {
    if let Some(value) = node["text"].as_str() {
        text.push_str(value);
    }
    for child in node["content"].as_array().into_iter().flatten() {
        richtext_text(child, icons, text);
    }
    if node["type"] == "icon"
        && let Some(icon) = icons.iter().find(|icon| node["attrs"]["id"] == icon.id)
    {
        text.push_str(&icon.label);
    }
    // Text runs of one paragraph join; other nodes are separate words.
    if node["type"] != "text" {
        text.push(' ');
    }
}

/// About 140 characters around the first match.
pub(crate) fn snippet(text: &str, terms: &[String]) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let characters: Vec<char> = text.chars().collect();
    let lower: Vec<String> = characters
        .iter()
        .map(|c| c.to_lowercase().to_string())
        .collect();
    let at = (0..lower.len())
        .find(|&start| {
            let rest = lower[start..].iter().take(60).map(String::as_str);
            let rest: String = rest.collect();
            terms.iter().any(|term| rest.starts_with(term.as_str()))
        })
        .unwrap_or(0);
    let start = at.saturating_sub(35);
    let end = (start + 140).min(characters.len());
    let middle: String = characters[start..end].iter().collect();
    format!(
        "{}{middle}{}",
        if start > 0 { "…" } else { "" },
        if end < characters.len() { "…" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_text_reads_as_words_and_icon_labels_without_its_json() {
        let fields: Vec<Field> = serde_json::from_value(serde_json::json!([
            {"name": "body", "label": "Body", "kind": "richtext", "required": false, "richtext":
                {"icons": [{"id": "brand-star", "label": "Site star", "src": "/assets/star.svg"}]}}
        ]))
        .unwrap();
        let document = serde_json::json!({"type": "doc", "content": [{"type": "paragraph", "content": [
            {"type": "text", "text": "Copen"},
            {"type": "text", "text": "hagen", "marks": [{"type": "bold"}]},
            {"type": "hardBreak"},
            {"type": "icon", "attrs": {"id": "brand-star"}},
        ]}]});
        let values =
            serde_json::from_value(serde_json::json!({"body": document.to_string()})).unwrap();
        let text = text_of(&fields, &values);
        assert_eq!(snippet(&text, &["site".into()]), "Copenhagen Site star");
    }
    #[test]
    fn dates_are_found_and_ids_are_not() {
        let fields: Vec<Field> = serde_json::from_value(serde_json::json!([
            {"name": "events", "label": "Events", "kind": "group", "required": false, "fields": [
                {"name": "day", "label": "Day", "kind": "date", "required": false},
                {"name": "link", "label": "Link", "kind": "page", "required": false}]}
        ]))
        .unwrap();
        let values = serde_json::from_value(serde_json::json!({
            "events": [{"day": "2027-01-31", "link": "page-id"}, {"day": "2027-02-01"}]
        }))
        .unwrap();
        let text = text_of(&fields, &values);
        assert_eq!(snippet(&text, &["2027".into()]), "2027-01-31 2027-02-01");
    }
    #[test]
    fn snippets_cut_on_characters() {
        let text = format!("{}Ærø færge {}", "å".repeat(100), "ø".repeat(200));
        let cut = snippet(&text, &["færge".into()]);
        assert!(cut.starts_with('…') && cut.ends_with('…'));
        assert!(cut.contains("færge"), "{cut}");
    }
}
