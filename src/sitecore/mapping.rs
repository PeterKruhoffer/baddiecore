//! The mapping file: which Sitecore templates and renderings become which Baddiecore
//! templates, item types and component types, field by field.

use std::fmt;

use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};

use crate::{ComponentTypeId, FieldKind, ItemTypeId, TemplateId, serialization::Error};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mapping {
    /// The Sitecore language to convert, such as `da`.
    pub(super) language: String,
    /// The path of the item that becomes `/`.
    pub(super) root: String,
    /// Host names of the old site. Links to them become links to the imported pages.
    #[serde(default)]
    pub(super) hosts: Vec<String>,
    #[serde(default)]
    pub(super) time_zone: TimeZone,
    /// Region names for placeholders that should not keep their own.
    #[serde(default)]
    pub(super) placeholders: Ordered<String>,
    pub(super) templates: Ordered<TemplateRule>,
    #[serde(default)]
    pub(super) renderings: Ordered<RenderingRule>,
}

/// Sitecore stores times in UTC, so midnight in Denmark falls on the day before.
#[derive(Deserialize, Clone, Copy, PartialEq, Default)]
pub(super) enum TimeZone {
    #[default]
    #[serde(rename = "UTC")]
    Utc,
    #[serde(
        rename = "Europe/Copenhagen",
        alias = "Europe/Stockholm",
        alias = "Europe/Oslo",
        alias = "Europe/Berlin",
        alias = "Europe/Amsterdam",
        alias = "Europe/Paris"
    )]
    CentralEurope,
}

/// What the items of a Sitecore template become: pages, shared items, or nothing.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct TemplateRule {
    pub(super) page: Option<TemplateId>,
    pub(super) item: Option<ItemTypeId>,
    #[serde(default)]
    pub(super) skip: bool,
    /// The name editors see. Defaults to the Sitecore name.
    pub(super) name: Option<String>,
    /// The field that holds the page title or item name. Defaults to the display name.
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) seo: SeoRule,
    #[serde(default)]
    pub(super) fields: Ordered<FieldRule>,
}

/// The Sitecore fields that hold a page's search details.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct SeoRule {
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) image: Option<String>,
}

/// What a rendering becomes on the pages that place it.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RenderingRule {
    pub(super) component: Option<ComponentTypeId>,
    /// Leaves the rendering out. Renderings inside it move to where it was.
    #[serde(default)]
    pub(super) skip: bool,
    pub(super) name: Option<String>,
    /// A field that points to the data source, for one that many pages share.
    pub(super) source: Option<FieldRule>,
    /// Data source fields that are copied into the component.
    #[serde(default)]
    pub(super) fields: Ordered<FieldRule>,
    #[serde(default)]
    pub(super) parameters: Ordered<FieldRule>,
    /// A group field with an entry for each child of the data source.
    pub(super) entries: Option<EntriesRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EntriesRule {
    pub(super) name: String,
    pub(super) label: Option<String>,
    pub(super) fields: Ordered<FieldRule>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct FieldRule {
    #[serde(default)]
    pub(super) name: String,
    pub(super) kind: Option<Kind>,
    /// What editors see. Defaults to the Sitecore name.
    pub(super) label: Option<String>,
    /// For a `url` or `page` field, a text field for the link's text.
    pub(super) text: Option<String>,
    #[serde(default)]
    pub(super) skip: bool,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Text,
    Textarea,
    Richtext,
    Boolean,
    Number,
    Date,
    Media,
    File,
    Url,
    Page,
    /// A group field with one page per entry, since no field holds a list of pages.
    Pages,
    Item,
    Items,
    Select,
}

impl Kind {
    pub(super) fn field_kind(self) -> FieldKind {
        match self {
            Self::Text => FieldKind::Text,
            Self::Textarea => FieldKind::Textarea,
            Self::Richtext => FieldKind::Richtext,
            Self::Boolean => FieldKind::Boolean,
            Self::Number => FieldKind::Number,
            Self::Date => FieldKind::Date,
            Self::Media => FieldKind::Media,
            Self::File => FieldKind::File,
            Self::Url => FieldKind::Url,
            Self::Page => FieldKind::Page,
            Self::Pages => FieldKind::Group,
            Self::Item => FieldKind::Item,
            Self::Items => FieldKind::Items,
            Self::Select => FieldKind::Select,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Textarea => "textarea",
            Self::Richtext => "richtext",
            Self::Boolean => "boolean",
            Self::Number => "number",
            Self::Date => "date",
            Self::Media => "media",
            Self::File => "file",
            Self::Url => "url",
            Self::Page => "page",
            Self::Pages => "pages",
            Self::Item => "item",
            Self::Items => "items",
            Self::Select => "select",
        }
    }
}

impl Mapping {
    pub(super) fn parse(text: &str) -> Result<Self, Error> {
        let mapping: Self =
            serde_yaml_ng::from_str(text).map_err(|e| Error(format!("mapping: {e}")))?;
        for (key, rule) in &mapping.templates.0 {
            let roles = [rule.page.is_some(), rule.item.is_some(), rule.skip];
            if roles.into_iter().filter(|role| *role).count() != 1 {
                return Err(Error(format!(
                    "mapping: template {key} needs one of page, item and skip: true"
                )));
            }
            check(&rule.fields, &format!("template {key}"))?;
        }
        for (key, rule) in &mapping.renderings.0 {
            if rule.component.is_some() == rule.skip {
                return Err(Error(format!(
                    "mapping: rendering {key} needs either component or skip: true"
                )));
            }
            let label = format!("rendering {key}");
            check(&rule.fields, &label)?;
            check(&rule.parameters, &label)?;
            if let Some(source) = &rule.source {
                check_field("source", source, &label)?;
            }
            if let Some(entries) = &rule.entries {
                check(&entries.fields, &label)?;
                let nested = entries.fields.0.iter();
                if let Some((field, _)) = nested
                    .into_iter()
                    .find(|(_, f)| f.kind == Some(Kind::Pages))
                {
                    return Err(Error(format!(
                        "mapping: {label}: {field} cannot be pages inside entries"
                    )));
                }
            }
        }
        Ok(mapping)
    }
}

fn check(fields: &Ordered<FieldRule>, label: &str) -> Result<(), Error> {
    fields
        .0
        .iter()
        .try_for_each(|(name, rule)| check_field(name, rule, label))
}

fn check_field(name: &str, rule: &FieldRule, label: &str) -> Result<(), Error> {
    if !rule.skip && (rule.name.trim().is_empty() || rule.kind.is_none()) {
        return Err(Error(format!(
            "mapping: {label}: field {name} needs a name and a kind, or skip: true"
        )));
    }
    if rule.text.is_some() && !matches!(rule.kind, Some(Kind::Url | Kind::Page)) {
        return Err(Error(format!(
            "mapping: {label}: field {name} can have text only when its kind is url or page"
        )));
    }
    Ok(())
}

/// A YAML mapping in the order of the file, which is the order editors see fields in.
pub(super) struct Ordered<T>(pub(super) Vec<(String, T)>);

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Ordered<T> {
    /// Sitecore's names ignore case.
    pub(super) fn get(&self, name: &str) -> Option<&T> {
        let mut entries = self.0.iter();
        entries
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct Entries<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
            type Value = Ordered<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a mapping")
            }
            // `fields:` with nothing below it.
            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(Ordered::default())
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries: Vec<(String, T)> = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, T>()? {
                    if entries.iter().any(|(k, _)| k.eq_ignore_ascii_case(&key)) {
                        return Err(serde::de::Error::custom(format!("{key} appears twice")));
                    }
                    entries.push((key, value));
                }
                Ok(Ordered(entries))
            }
        }
        input.deserialize_any(Entries(std::marker::PhantomData))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_in_the_mapping_are_named() {
        let parse = |rules: &str| {
            Mapping::parse(&format!(
                "language: da\nroot: /sitecore/content/Home\n{rules}"
            ))
            .err()
            .map(|e| e.0)
        };
        assert_eq!(parse("templates: {Article: {page: article}}"), None);
        for (rules, expected) in [
            (
                "templates: {A: {page: a, item: a}}",
                "template A needs one of",
            ),
            ("templates: {A: {}}", "template A needs one of"),
            ("templates: {A: {page: a, feilds: {}}}", "feilds"),
            (
                "templates: {A: {page: a, fields: {T: {name: t}}}}",
                "field T needs a name and a kind",
            ),
            (
                "templates: {A: {page: a, fields: {T: {name: t, kind: html}}}}",
                "html",
            ),
            (
                "templates: {A: {skip: true}, a: {skip: true}}",
                "a appears twice",
            ),
            (
                "templates: {}\nrenderings: {R: {}}",
                "rendering R needs either",
            ),
            ("templates: {}\ntime_zone: Mars", "Mars"),
        ] {
            let error = parse(rules).unwrap_or_default();
            assert!(error.contains(expected), "{rules}: {error}");
        }
    }
}
