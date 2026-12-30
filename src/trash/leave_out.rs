//! What a draft from the trash can no longer hold, because the site changed while it was there.
use std::collections::{HashMap, HashSet};

use crate::{
    ComponentTypeId, Field, FieldKind, FieldValue, Fields, Page, search, validation::Definitions,
};

impl Definitions {
    /// Removes what a draft from the trash can no longer hold, because a page, item, option
    /// or field is gone or a region stopped taking a component, and describes each in `left_out`.
    pub(super) fn leave_out_missing(&self, page: &mut Page, left_out: &mut Vec<String>) {
        self.leave_out_misplaced(page, left_out);
        if let Some(template) = self.templates.get(&page.template_id) {
            let place = page.title.clone();
            self.leave_out_missing_values(&template.fields, &mut page.fields, &place, left_out);
        }
        for component in &mut page.components {
            if let Some(kind) = self.component_types.get(&component.type_id) {
                let place = format!("{}, {}", page.title, kind.name);
                self.leave_out_missing_values(
                    &kind.fields,
                    &mut component.fields,
                    &place,
                    left_out,
                );
            }
        }
    }

    /// Removes the components that their region no longer takes, with everything inside them.
    fn leave_out_misplaced(&self, page: &mut Page, left_out: &mut Vec<String>) {
        let types: HashMap<&str, &ComponentTypeId> = page
            .components
            .iter()
            .map(|component| (component.id.as_str(), &component.type_id))
            .collect();
        let mut counts: HashMap<(Option<&str>, &str), usize> = HashMap::new();
        let mut counted: HashSet<&str> = HashSet::new();
        let mut reasons: HashMap<String, String> = HashMap::new();
        for component in &page.components {
            let regions = match component.parent.as_deref() {
                None => self.templates.get(&page.template_id).map(|t| &t.regions),
                Some(id) => types
                    .get(id)
                    .and_then(|kind| self.component_types.get(*kind))
                    .map(|kind| &kind.regions),
            };
            let Some(regions) = regions else { continue };
            let name = &component.region;
            let reason = match regions.iter().find(|region| region.name == *name) {
                None => format!("the region {name} no longer exists"),
                Some(region) if !region.allowed_component_types.contains(&component.type_id) => {
                    format!("the region {name} no longer allows it")
                }
                Some(region) => {
                    let count = counts
                        .entry((component.parent.as_deref(), name))
                        .or_default();
                    // The versions of a component count as one; see `validate`.
                    *count += usize::from(counted.insert(component.versions()));
                    if *count <= region.max_components {
                        continue;
                    }
                    format!(
                        "the region {name} now takes at most {}",
                        region.max_components
                    )
                }
            };
            reasons.insert(component.id.clone(), reason);
        }
        if reasons.is_empty() {
            return;
        }
        let before = page.components.clone();
        page.remove_components(|component| reasons.contains_key(&component.id));
        let kept: HashSet<&str> = page.components.iter().map(|c| c.id.as_str()).collect();
        for component in before.iter().filter(|c| !kept.contains(c.id.as_str())) {
            let Some(kind) = self.component_types.get(&component.type_id) else {
                continue;
            };
            let text = search::snippet(&search::text_of(&kind.fields, &component.fields), &[]);
            let text = if text.is_empty() {
                text
            } else {
                format!(" “{text}”")
            };
            let reason = reasons
                .get(&component.id)
                .map_or("it is inside a component that is left out", String::as_str);
            left_out.push(format!("{}, {}{text}: {reason}", page.title, kind.name));
        }
    }

    /// `place` names the page, component or item that holds `values`.
    pub(super) fn leave_out_missing_values(
        &self,
        fields: &[Field],
        values: &mut Fields,
        place: &str,
        left_out: &mut Vec<String>,
    ) {
        values.retain(|name, _| {
            let known = fields.iter().any(|field| field.name == *name);
            if !known {
                left_out.push(format!("{place}: the field {name} no longer exists"));
            }
            known
        });
        for field in fields {
            let Some(value) = values.get_mut(&field.name) else {
                continue;
            };
            let reason = match (field.kind, value) {
                (FieldKind::Page, FieldValue::Text(id)) => (!id.is_empty()
                    && !self.pages.contains(id.as_str()))
                .then_some("links to a page that is gone"),
                (FieldKind::Item, FieldValue::Text(id)) => (!id.is_empty()
                    && !self.accepts_item(field, id))
                .then_some("uses a shared item that is gone"),
                (FieldKind::Select, FieldValue::Text(value)) => (!value.is_empty()
                    && !field.options.iter().any(|option| option.value == *value))
                .then_some("has a choice that no longer exists"),
                (FieldKind::Items, FieldValue::Ids(ids)) => {
                    let before = ids.len();
                    ids.retain(|id| self.accepts_item(field, id));
                    if ids.len() < before {
                        left_out.push(format!(
                            "{place}: {} uses shared items that are gone",
                            field.label
                        ));
                    }
                    None
                }
                (FieldKind::Group, FieldValue::Entries(entries)) => {
                    for (index, entry) in entries.iter_mut().enumerate() {
                        let place = format!("{place}, {} entry {}", field.label, index + 1);
                        self.leave_out_missing_values(&field.fields, entry, &place, left_out);
                    }
                    None
                }
                _ => None,
            };
            if let Some(reason) = reason {
                values.remove(&field.name);
                left_out.push(format!("{place}: {} {reason}", field.label));
            }
        }
    }
}
