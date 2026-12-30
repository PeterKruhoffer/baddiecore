//! Walks the values that a page, component or shared item holds, by the fields that define them.
use std::collections::HashMap;

use crate::{ComponentType, ComponentTypeId, Field, FieldKind, FieldValue, Fields, Page, PageId};

/// `fields`, with the fields of each group's entries.
pub(crate) fn with_entry_fields(fields: &[Field]) -> impl Iterator<Item = &Field> {
    fields
        .iter()
        .flat_map(|f| std::iter::once(f).chain(&f.fields))
}

/// Calls `visit` with every field that has a value in `values`, including the
/// fields of each group entry, in definition order.
pub(crate) fn visit_values<'f, 'v>(
    fields: &'f [Field],
    values: &'v Fields,
    visit: &mut impl FnMut(&'f Field, &'v FieldValue),
) {
    for field in fields {
        let Some(value) = values.get(&field.name) else {
            continue;
        };
        visit(field, value);
        if let FieldValue::Entries(entries) = value {
            for entry in entries {
                visit_values(&field.fields, entry, visit);
            }
        }
    }
}

/// The page IDs in the value of a page or pages field; none for other kinds.
pub(crate) fn page_ids<'v>(
    field: &Field,
    value: &'v FieldValue,
) -> impl Iterator<Item = &'v str> + use<'v> {
    let ids = match (field.kind, value) {
        (FieldKind::Page, FieldValue::Text(id)) if !id.is_empty() => std::slice::from_ref(id),
        (FieldKind::Pages, FieldValue::Ids(ids)) => ids,
        _ => &[],
    };
    ids.iter().map(String::as_str)
}

/// Points page fields at the page that `ids` gives for their value, group entries included.
pub(crate) fn relink_values(fields: &[Field], values: &mut Fields, ids: &HashMap<String, PageId>) {
    for field in fields {
        match values.get_mut(&field.name) {
            Some(FieldValue::Text(id)) if field.kind == FieldKind::Page => {
                if let Some(new) = ids.get(id) {
                    *id = new.to_string();
                }
            }
            Some(FieldValue::Ids(linked)) if field.kind == FieldKind::Pages => {
                for id in linked {
                    if let Some(new) = ids.get(id) {
                        *id = new.to_string();
                    }
                }
            }
            Some(FieldValue::Entries(entries)) => {
                for entry in entries {
                    relink_values(&field.fields, entry, ids);
                }
            }
            _ => {}
        }
    }
}

/// Calls `visit` with each value in `page`'s page fields, defined by `page_fields`, and in its
/// components under `component_types`, group entries included. Components of unknown component
/// types are skipped.
pub(crate) fn visit_page<'v>(
    page: &'v Page,
    page_fields: &[Field],
    component_types: &HashMap<ComponentTypeId, ComponentType>,
    mut visit: impl FnMut(&Field, &'v FieldValue),
) {
    visit_values(page_fields, &page.fields, &mut visit);
    for component in &page.components {
        if let Some(component_type) = component_types.get(&component.type_id) {
            visit_values(&component_type.fields, &component.fields, &mut visit);
        }
    }
}
