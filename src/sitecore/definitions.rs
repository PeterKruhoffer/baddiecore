//! The templates, component types and item types that the converted content needs.

use std::io::{Seek, Write};

use crate::{
    ComponentType, Field, FieldKind, ItemType, Region, Renderer, Template,
    db::StoredData,
    package,
    serialization::{Error, format},
};

use super::{
    Converter,
    mapping::{self, FieldRule, Ordered},
};

/// A definition that conversion collects while it meets values.
#[derive(Default)]
pub(super) struct Definition {
    name: String,
    fields: Vec<Field>,
    pub(super) regions: Vec<Region>,
}

impl<W: Write + Seek> Converter<'_, W> {
    pub(super) fn define(
        &mut self,
        owner: &(&'static str, String),
        name: Option<&str>,
        fallback: String,
        rules: &Ordered<FieldRule>,
    ) {
        let definition = self.definitions.entry(owner.clone()).or_default();
        if definition.name.is_empty() {
            definition.name = name.map_or(fallback, str::to_owned);
        }
        self.define_fields(owner, rules);
    }

    pub(super) fn define_fields(
        &mut self,
        owner: &(&'static str, String),
        rules: &Ordered<FieldRule>,
    ) {
        for (name, rule) in rules.0.iter().filter(|(_, rule)| !rule.skip) {
            self.define_field(owner, None, name, rule);
        }
    }

    pub(super) fn define_entries(
        &mut self,
        owner: &(&'static str, String),
        rule: &mapping::EntriesRule,
    ) {
        let definition = self.definitions.entry(owner.clone()).or_default();
        if !definition
            .fields
            .iter()
            .any(|field| field.name == rule.name)
        {
            let label = rule.label.as_deref().unwrap_or(&rule.name);
            definition
                .fields
                .push(new_field(&rule.name, label, FieldKind::Group));
        }
        for (name, field) in rule.fields.0.iter().filter(|(_, rule)| !rule.skip) {
            self.define_field(owner, Some(&rule.name), name, field);
        }
    }

    pub(super) fn define_field(
        &mut self,
        owner: &(&'static str, String),
        group: Option<&str>,
        source_name: &str,
        rule: &FieldRule,
    ) {
        let Some(kind) = rule.kind else { return };
        if self.defined(owner, group, &rule.name).is_some() {
            return;
        }
        let label = rule.label.as_deref().unwrap_or(source_name);
        let field = new_field(&rule.name, label, kind.field_kind());
        let definition = self.definitions.entry(owner.clone()).or_default();
        let fields = match group {
            None => &mut definition.fields,
            Some(group) => match definition.fields.iter_mut().find(|f| f.name == group) {
                Some(group) => &mut group.fields,
                None => return,
            },
        };
        fields.push(field);
        if let Some(text) = &rule.text
            && !fields.iter().any(|field| field.name == *text)
        {
            let label = format!("{label} text");
            fields.push(new_field(text, &label, FieldKind::Text));
        }
    }

    pub(super) fn defined(
        &mut self,
        owner: &(&'static str, String),
        group: Option<&str>,
        name: &str,
    ) -> Option<&mut Field> {
        let fields = &mut self.definitions.get_mut(owner)?.fields;
        let fields = match group {
            None => fields,
            Some(group) => &mut fields.iter_mut().find(|field| field.name == group)?.fields,
        };
        fields.iter_mut().find(|field| field.name == name)
    }

    pub(super) fn write_definitions(&mut self) -> Result<(), Error> {
        let mut data = StoredData::default();
        for ((group, id), definition) in std::mem::take(&mut self.definitions) {
            let Definition {
                name,
                mut fields,
                regions,
            } = definition;
            // A reference or a choice that no content made has nothing it could accept.
            let usable = |field: &Field| match field.kind {
                FieldKind::Item | FieldKind::Items => !field.item_types.is_empty(),
                FieldKind::Select => !field.options.is_empty(),
                _ => true,
            };
            fields.retain(usable);
            for field in &mut fields {
                field.fields.retain(usable);
            }
            fields.retain(|field| field.kind != FieldKind::Group || !field.fields.is_empty());
            let invalid = |e: &str| Error(e.to_owned());
            let description = "Imported from Sitecore".to_owned();
            match group {
                "templates" => data.templates.push(Template {
                    id: id.parse().map_err(invalid)?,
                    name,
                    description,
                    regions,
                    fields,
                    newest_first: false,
                }),
                "item-types" => data.item_types.push(ItemType {
                    id: id.parse().map_err(invalid)?,
                    name,
                    description,
                    fields,
                }),
                _ => data.component_types.push(ComponentType {
                    id: id.parse().map_err(invalid)?,
                    name,
                    description,
                    renderer: Renderer::External,
                    fields,
                    regions,
                }),
            }
        }
        let files = format::export_files(&data)?;
        package::write(&mut self.zip, &files).map_err(|e| Error(e.1))
    }
}

fn new_field(name: &str, label: &str, kind: FieldKind) -> Field {
    Field {
        name: name.into(),
        label: label.into(),
        kind,
        required: false,
        richtext: None,
        options: Vec::new(),
        fields: Vec::new(),
        item_types: Vec::new(),
        templates: Vec::new(),
        display_size: None,
        default: None,
    }
}
