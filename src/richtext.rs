//! Tiptap JSON stored in the existing string-valued block fields. No raw HTML.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    ApiError, PageLink, Result,
    definitions::{validate_link, validate_url},
    ids::is_safe_id,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Bold,
    Italic,
    Underline,
    Strike,
    Heading,
    BulletList,
    OrderedList,
    Blockquote,
    Link,
    Table,
}

fn default_features() -> Vec<Feature> {
    use Feature::*;
    vec![
        Bold,
        Italic,
        Underline,
        Strike,
        Heading,
        BulletList,
        OrderedList,
        Blockquote,
        Link,
        Table,
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Icon {
    pub id: String,
    pub label: String,
    pub src: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_features")]
    pub features: Vec<Feature>,
    #[serde(default)]
    pub icons: Vec<Icon>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            features: default_features(),
            icons: vec![],
        }
    }
}

impl Config {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.features.iter().collect::<HashSet<_>>().len() != self.features.len() {
            return Err(ApiError::bad("richtext features must be unique"));
        }
        let mut ids = HashSet::new();
        for icon in &self.icons {
            if !is_safe_id(&icon.id) || !ids.insert(&icon.id) || icon.label.trim().is_empty() {
                return Err(ApiError::bad(
                    "richtext icons need unique safe IDs and labels",
                ));
            }
            validate_url(&icon.src)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    content: Vec<Node>,
    text: Option<String>,
    #[serde(default)]
    attrs: Map<String, Value>,
    #[serde(default)]
    marks: Vec<Mark>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    attrs: Map<String, Value>,
}

fn invalid() -> ApiError {
    ApiError::bad("invalid richtext document or disabled formatting")
}

pub(crate) fn validate(value: &str, config: Option<&Config>) -> Result<bool> {
    // Legacy copy stays plain text when a textarea becomes a richtext field.
    // Editor saves thereafter always use a JSON document.
    if !value.trim_start().starts_with('{') {
        return Ok(!value.trim().is_empty());
    }
    let node: Node = serde_json::from_str(value).map_err(|_malformed| invalid())?;
    if node.kind != "doc" {
        return Err(invalid());
    }
    validate_node(&node, config.unwrap_or(&Config::default()), 0)
}

/// Every link address in a stored value. Plain text and malformed documents have none.
pub(crate) fn links(value: &str) -> Vec<String> {
    link_values(value, "href")
}

/// The ID of each page that a link in a stored value names.
pub(crate) fn linked_pages(value: &str) -> Vec<String> {
    // Every read of a page asks this, and few values have such a link, so look before parsing.
    if !value.contains("\"page\"") {
        return Vec::new();
    }
    link_values(value, "page")
}

/// The address of each link in a stored value that names no page, so a person typed it.
pub(crate) fn typed_links(value: &str) -> Vec<String> {
    collect_links(value, |attrs| match attrs.get("page") {
        Some(Value::String(_)) => None,
        _ => attrs.remove("href"),
    })
}

/// The string that each link in a stored value has under `name`.
fn link_values(value: &str, name: &str) -> Vec<String> {
    collect_links(value, |attrs| attrs.remove(name))
}

fn collect_links(
    value: &str,
    read: impl Fn(&mut Map<String, Value>) -> Option<Value>,
) -> Vec<String> {
    fn collect(
        node: Node,
        read: &impl Fn(&mut Map<String, Value>) -> Option<Value>,
        found: &mut Vec<String>,
    ) {
        for mut mark in node.marks {
            if mark.kind == "link"
                && let Some(Value::String(value)) = read(&mut mark.attrs)
            {
                found.push(value);
            }
        }
        for child in node.content {
            collect(child, read, found);
        }
    }
    let mut found = Vec::new();
    if value.trim_start().starts_with('{')
        && let Ok(document) = serde_json::from_str(value)
    {
        collect(document, &read, &mut found);
    }
    found
}

/// Points each link that names a page at the page's address in `live`, which is sorted by ID.
/// What followed the old address, such as `#team`, stays. A link to a page that is not live
/// becomes plain text, or with `keep` stays as it is. `None` when the value names no page.
pub(crate) fn follow_pages(value: &str, live: &[PageLink], keep: bool) -> Option<String> {
    fn follow(node: &mut Value, live: &[PageLink], keep: bool) {
        if let Some(Value::Array(marks)) = node.get_mut("marks") {
            marks.retain_mut(|mark| {
                let Some(id) = mark["attrs"]["page"].as_str() else {
                    return true;
                };
                let Ok(at) = live.binary_search_by(|page| page.id.as_str().cmp(id)) else {
                    return keep;
                };
                let page = &live[at];
                let old = mark["attrs"]["href"].as_str().unwrap_or_default();
                let rest = old.find(['?', '#']).map_or("", |at| &old[at..]);
                mark["attrs"]["href"] = format!("{}{rest}", page.slug).into();
                true
            });
        }
        for child in node
            .get_mut("content")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            follow(child, live, keep);
        }
    }
    if linked_pages(value).is_empty() {
        return None;
    }
    let mut document: Value = serde_json::from_str(value).ok()?;
    follow(&mut document, live, keep);
    Some(document.to_string())
}

/// The document without the links whose address `remove` picks, their words kept, or None when
/// it cannot be read.
pub(crate) fn without_links(value: &str, remove: &impl Fn(&str) -> bool) -> Option<String> {
    fn clean(node: &mut Value, remove: &impl Fn(&str) -> bool) {
        if let Some(marks) = node.get_mut("marks").and_then(Value::as_array_mut) {
            marks.retain(|mark| {
                mark["type"] != "link" || !mark["attrs"]["href"].as_str().is_some_and(remove)
            });
        }
        for child in node
            .get_mut("content")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            clean(child, remove);
        }
    }
    let mut document = serde_json::from_str(value).ok()?;
    clean(&mut document, remove);
    Some(document.to_string())
}

fn validate_node(node: &Node, config: &Config, depth: usize) -> Result<bool> {
    use Feature::*;
    if depth > 20 {
        return Err(invalid());
    }
    let feature = match node.kind.as_str() {
        "heading" => Some(Heading),
        "bulletList" => Some(BulletList),
        "orderedList" => Some(OrderedList),
        "blockquote" => Some(Blockquote),
        "table" => Some(Table),
        _ => None,
    };
    if feature.is_some_and(|f| !config.features.contains(&f)) {
        return Err(invalid());
    }
    let block = |n: &Node| {
        matches!(
            n.kind.as_str(),
            "paragraph" | "heading" | "bulletList" | "orderedList" | "blockquote"
        )
    };
    let cell = |n: &Node| matches!(n.kind.as_str(), "tableCell" | "tableHeader");
    let inline = |n: &Node| matches!(n.kind.as_str(), "text" | "hardBreak" | "icon");
    let valid_children = match node.kind.as_str() {
        "doc" => {
            depth == 0
                && !node.content.is_empty()
                && node.content.iter().all(|n| block(n) || n.kind == "table")
        }
        "paragraph" | "heading" => node.content.iter().all(inline),
        "blockquote" => !node.content.is_empty() && node.content.iter().all(block),
        "bulletList" | "orderedList" => {
            !node.content.is_empty() && node.content.iter().all(|n| n.kind == "listItem")
        }
        "listItem" => {
            node.content.first().is_some_and(|n| n.kind == "paragraph")
                && node.content.iter().all(block)
        }
        "table" => !node.content.is_empty() && node.content.iter().all(|n| n.kind == "tableRow"),
        "tableRow" => !node.content.is_empty() && node.content.iter().all(cell),
        "tableCell" | "tableHeader" => {
            !node.content.is_empty()
                && node
                    .content
                    .iter()
                    .all(|n| matches!(n.kind.as_str(), "paragraph" | "bulletList" | "orderedList"))
        }
        "text" => node.content.is_empty() && node.text.as_ref().is_some_and(|t| !t.is_empty()),
        "hardBreak" | "icon" => node.content.is_empty(),
        _ => false,
    };
    if !valid_children
        || (node.kind != "text" && node.text.is_some())
        || (!inline(node) && !node.marks.is_empty())
    {
        return Err(invalid());
    }
    if node.kind == "table"
        && node
            .content
            .iter()
            .any(|row| row.content.len() != node.content[0].content.len())
    {
        return Err(ApiError::bad(
            "every row of a richtext table needs the same number of cells",
        ));
    }
    match node.kind.as_str() {
        "table"
            if node.attrs.iter().all(|(name, value)| {
                name == "striped" && (value.is_null() || value.is_boolean())
            }) => {}
        // Tiptap writes these on every cell. Cells are never merged, so they say nothing.
        "tableCell" | "tableHeader" => {
            if !node.attrs.iter().all(|(name, value)| match name.as_str() {
                "colspan" | "rowspan" => value.is_null() || value.as_u64() == Some(1),
                "colwidth" => value.is_null(),
                _ => false,
            }) {
                return Err(ApiError::bad(
                    "richtext table cells take no attributes and cannot be merged",
                ));
            }
        }
        "heading"
            if node.attrs.len() == 1
                && matches!(node.attrs.get("level").and_then(Value::as_u64), Some(2 | 3)) => {}
        "orderedList"
            if node
                .attrs
                .keys()
                .all(|k| matches!(k.as_str(), "start" | "type"))
                && node
                    .attrs
                    .get("start")
                    .is_none_or(|v| v.as_u64().is_some_and(|n| n > 0 && n <= i32::MAX as u64))
                && node.attrs.get("type").is_none_or(|v| {
                    v.is_null() || matches!(v.as_str(), Some("1" | "a" | "A" | "i" | "I"))
                }) => {}
        "icon"
            if node.attrs.len() == 1
                && node
                    .attrs
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| config.icons.iter().any(|i| i.id == id)) => {}
        "heading" | "orderedList" | "icon" => return Err(invalid()),
        _ if !node.attrs.is_empty() => return Err(invalid()),
        _ => {}
    }
    let mut marks = HashSet::new();
    for mark in &node.marks {
        let feature = match mark.kind.as_str() {
            "bold" => Bold,
            "italic" => Italic,
            "underline" => Underline,
            "strike" => Strike,
            "link" => Link,
            _ => return Err(invalid()),
        };
        if !config.features.contains(&feature) || !marks.insert(feature) {
            return Err(invalid());
        }
        if feature == Link {
            if !mark.attrs.iter().all(|(name, value)| match name.as_str() {
                "href" | "target" | "rel" | "class" | "title" => {
                    value.is_null() || value.is_string()
                }
                "new_tab" => value.is_boolean(),
                "page" => value.is_null() || value.as_str().is_some_and(|id| !id.is_empty()),
                _ => false,
            }) {
                return Err(invalid());
            }
            validate_link(
                mark.attrs
                    .get("href")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?,
            )?;
        } else if !mark.attrs.is_empty() {
            return Err(invalid());
        }
    }
    let mut has_content =
        node.kind == "icon" || node.text.as_ref().is_some_and(|t| !t.trim().is_empty());
    for child in &node.content {
        has_content |= validate_node(child, config, depth + 1)?;
    }
    Ok(has_content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn document(inline: Value) -> String {
        json!({"type":"doc","content":[{"type":"paragraph","content":[inline]}]}).to_string()
    }

    #[test]
    fn validates_real_content_and_legacy_text_without_accepting_empty_markup() {
        assert!(validate("Existing <b>literal</b> copy", None).unwrap());
        assert!(!validate(&document(json!({"type":"text","text":" \n "})), None).unwrap());
        assert!(!validate(&document(json!({"type":"hardBreak"})), None).unwrap());
        assert!(
            validate(
                &document(json!({"type":"text","text":"Copy","marks":[{"type":"bold"}]})),
                None
            )
            .unwrap()
        );
        assert!(validate("{broken", None).is_err());
    }

    #[test]
    fn disabled_features_and_unregistered_icons_are_rejected() {
        let mut config = Config {
            features: vec![Feature::Italic],
            icons: vec![Icon {
                id: "star".into(),
                label: "Star".into(),
                src: "/assets/star.svg".into(),
            }],
        };
        let bold = document(json!({"type":"text","text":"Copy","marks":[{"type":"bold"}]}));
        assert!(validate(&bold, Some(&config)).is_err());
        assert!(
            validate(
                &document(json!({"type":"icon","attrs":{"id":"star"}})),
                Some(&config)
            )
            .unwrap()
        );
        assert!(
            validate(
                &document(json!({"type":"icon","attrs":{"id":"other"}})),
                Some(&config)
            )
            .is_err()
        );
        config.icons[0].src = "javascript:alert(1)".into();
        assert!(config.validate().is_err());
        config.icons[0].src = "mailto:mette@example.com".into();
        assert!(config.validate().is_err());
        config.icons[0].src = "//evil.test/icon.svg".into();
        assert!(config.validate().is_err());
        config.icons[0].src = "/assets/star.svg".into();
        config.icons.push(config.icons[0].clone());
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_unsafe_links_unknown_nodes_attributes_and_wrong_structure() {
        for href in [
            "javascript:alert(1)",
            "mailto:nobody",
            "tel:call-me",
            "mailto:a b@example.com",
            "//evil.test",
            "https://good.test\\@evil.test",
            "java\nscript:alert(1)",
        ] {
            assert!(validate(&document(json!({"type":"text","text":"Link","marks":[{"type":"link","attrs":{"href":href}}]})), None).is_err());
        }
        for href in [
            "/about",
            "https://example.com/path?q=1",
            "mailto:mette@example.com?subject=Hello",
            "mailto:?subject=Read%20this",
            "tel:+4533123456",
        ] {
            assert!(validate(&document(json!({"type":"text","text":"Link","marks":[{"type":"link","attrs":{"href":href,"target":"_blank","rel":"noopener noreferrer","class":null,"new_tab":true}}]})), None).unwrap());
        }
        for node in [
            json!({"type":"script","text":"alert(1)"}),
            json!({"type":"text","text":"Copy","attrs":{"onclick":"evil"}}),
            json!({"type":"paragraph"}),
            json!({"type":"text","text":"Copy","marks":[{"type":"code"}]}),
            json!({"type":"text","text":"Copy","marks":[{"type":"link","attrs":{"href":"/","new_tab":"yes"}}]}),
            json!({"type":"text","text":"Copy","marks":[{"type":"link","attrs":{"href":"/","page":""}}]}),
        ] {
            assert!(validate(&document(node), None).is_err());
        }
        assert!(
            validate(
                &json!({"type":"doc","content":[{"type":"heading","attrs":{"level":1}}]})
                    .to_string(),
                None
            )
            .is_err()
        );
        let mut nested = json!({"type":"paragraph"});
        for _ in 0..22 {
            nested = json!({"type":"blockquote","content":[nested]});
        }
        assert!(validate(&json!({"type":"doc","content":[nested]}).to_string(), None).is_err());
    }

    #[test]
    fn tables_have_even_rows_of_simple_cells_at_the_top_of_a_text() {
        let paragraph =
            |text: &str| json!({"type":"paragraph","content":[{"type":"text","text":text}]});
        let cell = |content: Value| json!({"type":"tableCell","content":[content]});
        let row = |cells: Vec<Value>| json!({"type":"tableRow","content":cells});
        let table = |rows: Vec<Value>| json!({"type":"table","content":rows});
        let check = |block: Value, config: Option<&Config>| {
            validate(&json!({"type":"doc","content":[block]}).to_string(), config)
        };
        let head = json!({"type":"tableHeader","attrs":{"colspan":1,"rowspan":1,"colwidth":null},
            "content":[paragraph("Year")]});
        let list = json!({"type":"bulletList","content":[{"type":"listItem","content":[paragraph("One")]}]});
        let good = table(vec![
            row(vec![head, cell(paragraph("Pay"))]),
            row(vec![cell(list), cell(json!({"type":"paragraph"}))]),
        ]);
        assert!(check(good.clone(), None).unwrap());
        let look = |attrs: Value| {
            let mut table = good.clone();
            table["attrs"] = attrs;
            check(table, None)
        };
        assert!(look(json!({"striped":true})).unwrap());
        assert!(look(json!({"striped":"red"})).is_err());
        assert!(look(json!({"style":"color:red"})).is_err());
        let empty = table(vec![row(vec![cell(json!({"type":"paragraph"}))])]);
        assert!(!check(empty, None).unwrap());

        let without = Config {
            features: vec![Feature::Bold],
            icons: vec![],
        };
        assert!(check(good.clone(), Some(&without)).is_err());

        let merged = json!({"type":"tableCell","attrs":{"colspan":2},"content":[paragraph("a")]});
        let link = json!({"type":"paragraph","content":[{"type":"text","text":"x","marks":[
            {"type":"link","attrs":{"href":"javascript:alert(1)"}}]}]});
        for bad in [
            table(vec![]),
            table(vec![row(vec![])]),
            table(vec![
                row(vec![cell(paragraph("a")), cell(paragraph("b"))]),
                row(vec![cell(paragraph("c"))]),
            ]),
            table(vec![row(vec![merged])]),
            table(vec![row(vec![json!({"type":"tableCell"})])]),
            table(vec![row(vec![cell(good.clone())])]),
            table(vec![row(vec![cell(
                json!({"type":"heading","attrs":{"level":2}}),
            )])]),
            table(vec![row(vec![cell(link)])]),
            json!({"type":"blockquote","content":[good]}),
            json!({"type":"bulletList","content":[{"type":"listItem","content":[paragraph("a"), good]}]}),
            row(vec![cell(paragraph("a"))]),
        ] {
            assert!(check(bad.clone(), None).is_err(), "{bad}");
        }
    }
}
