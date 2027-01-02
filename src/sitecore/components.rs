//! The components of a page, from the renderings in its layout.

use std::{
    collections::HashMap,
    io::{Seek, Write},
};

use uuid::Uuid;

use crate::{Component, FieldValue, Fields, Region, validation::MAX_LEVELS};

use super::{
    Converter,
    export::{Item, parse_id},
    layout,
    mapping::RenderingRule,
    paths::data_source,
    report::Severity,
};

impl<'a, W: Write + Seek> Converter<'a, W> {
    pub(super) fn components(
        &mut self,
        item: &'a Item,
        page: &(&'static str, String),
        at: &str,
    ) -> Vec<Component> {
        let layout = match layout::of_item(self.export, item) {
            Ok(layout) => layout,
            Err(error) => {
                self.lose("components", format!("{at}: {error}"));
                return Vec::new();
            }
        };
        if layout.other_devices {
            self.change("components for another device than the default", at);
        }
        let renderings = &layout.renderings;
        /// Where a rendering is: a region of the page, or of another rendering.
        #[derive(Clone)]
        struct Place {
            region: String,
            parent: Option<usize>,
        }
        let mut places = Vec::new();
        for (index, rendering) in renderings.iter().enumerate() {
            let (region, parent) = placement(renderings, index);
            let region = match self.mapping.placeholders.get(&region) {
                Some(name) => name.clone(),
                None => region,
            };
            if let Parent::Missing = parent {
                // Sitecore shows nothing in a placeholder whose rendering is gone.
                let what = "component in a placeholder that no longer exists";
                self.lose(what, format!("{at}: {}", rendering.placeholder));
                places.push(None);
                continue;
            }
            let parent = match parent {
                Parent::Rendering(parent) => Some(parent),
                _ => None,
            };
            places.push(Some(Place { region, parent }));
        }
        let rule_of = |converter: &Self, rendering: &layout::Rendering| {
            let id = rendering.id?;
            converter.renderings.get(&id).copied()
        };
        let is_skipped = |converter: &Self, index: usize| {
            rule_of(converter, &renderings[index]).is_some_and(|(_, rule)| rule.skip)
        };
        // A rendering inside one that is left out takes its place, and so on outwards.
        let settle = |converter: &Self, index: usize| -> Option<Place> {
            let mut place = places[index].clone()?;
            // Bounded, since broken data could place two renderings in each other.
            for _ in 0..renderings.len() {
                match place.parent {
                    Some(parent) if is_skipped(converter, parent) => {
                        place = places[parent].clone()?;
                    }
                    _ => return Some(place),
                }
            }
            None
        };
        let mut components: Vec<Component> = Vec::new();
        let mut kept: HashMap<usize, usize> = HashMap::new();
        let ids: Vec<String> = (renderings.iter().enumerate())
            .map(|(index, r)| {
                r.uid
                    .map_or(format!("component-{}", index + 1), |u| u.to_string())
            })
            .collect();
        for (index, rendering) in renderings.iter().enumerate() {
            let Some((key, rule)) = rule_of(self, rendering) else {
                let name = rendering
                    .id
                    .map(|id| match self.export.get(id) {
                        Some(item) => item.name().to_owned(),
                        None => id.to_string(),
                    })
                    .unwrap_or_else(|| "without a name".into());
                let what = format!("component {name}, which has no mapping");
                self.lose(what, format!("{at}, in {}", rendering.placeholder));
                continue;
            };
            let Some(component_type) = rule.component.clone() else {
                continue;
            };
            let Some(place) = settle(self, index) else {
                continue;
            };
            kept.insert(index, components.len());
            let known = parse_id(key).and_then(|id| self.export.get(id));
            let name = rule.name.as_deref().or(known.map(Item::name));
            let label = format!("{at}, {}", name.unwrap_or(key));
            if rendering.personalized {
                self.lose("personalization", label.clone());
            }
            let owner = ("component-types", component_type.to_string());
            let fields = self.component_fields(item, &owner, key, rule, rendering, &label);
            components.push(Component {
                id: ids[index].clone(),
                type_id: component_type,
                region: place.region,
                parent: place.parent.map(|parent| ids[parent].clone()),
                fields,
                hidden: false,
                shown_to: None,
                version_of: None,
            });
        }
        self.arrange(components, page, at)
    }

    /// Records the regions that `components` need, after moving those that sit deeper than
    /// Baddiecore allows, or inside a component that is missing.
    fn arrange(
        &mut self,
        mut components: Vec<Component>,
        page: &(&'static str, String),
        at: &str,
    ) -> Vec<Component> {
        let parents: HashMap<String, Option<String>> = components
            .iter()
            .map(|c| (c.id.clone(), c.parent.clone()))
            .collect();
        for component in &mut components {
            let mut ancestors: Vec<String> = Vec::new();
            let mut next = component.parent.clone();
            while let Some(id) = next {
                let Some(above) = parents.get(&id) else {
                    // Its parent has no mapping, so it moves up to the page.
                    ancestors.clear();
                    component.parent = None;
                    break;
                };
                if ancestors.contains(&id) {
                    component.parent = None;
                    break;
                }
                next = above.clone();
                ancestors.push(id);
            }
            if ancestors.len() >= MAX_LEVELS {
                component.parent = ancestors.get(ancestors.len() + 1 - MAX_LEVELS).cloned();
                let what = "component nested too deep, moved up";
                self.report.lose(
                    Severity::Styling,
                    what,
                    format!("{at}, {}", component.region),
                );
            }
        }
        let types: HashMap<String, String> = components
            .iter()
            .map(|c| (c.id.clone(), c.type_id.to_string()))
            .collect();
        let mut counts: HashMap<(Option<&str>, &str), usize> = HashMap::new();
        for component in &components {
            let count = counts
                .entry((component.parent.as_deref(), &component.region))
                .or_default();
            *count += 1;
            let owner = match &component.parent {
                Some(parent) => ("component-types", types[parent].clone()),
                None => page.clone(),
            };
            let regions = &mut self.definitions.entry(owner).or_default().regions;
            let at = regions
                .iter()
                .position(|region| region.name == component.region)
                .unwrap_or_else(|| {
                    regions.push(Region {
                        name: component.region.clone(),
                        allowed_component_types: Vec::new(),
                        max_components: 50,
                    });
                    regions.len() - 1
                });
            let region = &mut regions[at];
            region.max_components = region.max_components.max(*count);
            let allowed = &mut region.allowed_component_types;
            if !allowed.contains(&component.type_id) {
                allowed.push(component.type_id.clone());
                allowed.sort();
            }
        }
        components
    }

    fn component_fields(
        &mut self,
        page: &'a Item,
        owner: &(&'static str, String),
        key: &str,
        rule: &'a RenderingRule,
        rendering: &layout::Rendering,
        at: &str,
    ) -> Fields {
        self.define(owner, rule.name.as_deref(), key.to_owned(), &rule.fields);
        self.define_fields(owner, &rule.parameters);
        let mut fields = Fields::new();
        let source = data_source(self.export, page, &rendering.source);
        if let Some(field) = &rule.source {
            self.define_field(owner, None, "Content", field);
            let raw = source.map_or(rendering.source.clone(), |s| s.id.to_string());
            if !raw.trim().is_empty() {
                self.field(owner, None, field, &raw, at, "source", &mut fields);
            }
        } else if let Some(source) = source {
            if self.pages.contains_key(&source.id) || self.items.contains_key(&source.id) {
                // It is in the package already, so this copy is the only other one.
                let what = "component whose content is also a page or shared item (copied)";
                self.change(what, at);
            } else if !self.used.insert(source.id) {
                let what = "content that several components share (copied to each)";
                self.change(what, format!("{at}: {}", source.path));
            }
            fields = self.fields(owner, None, source, &rule.fields, &mut Vec::new(), at);
            if let Some(entries) = &rule.entries {
                self.define_entries(owner, entries);
                let mut values = Vec::new();
                for child in self.export.children(source.id) {
                    self.used.insert(child.id);
                    if child.has_version {
                        let name = Some(entries.name.as_str());
                        let at = format!("{at}, {}", child.name());
                        let rules = &entries.fields;
                        let entry = self.fields(owner, name, child, rules, &mut Vec::new(), &at);
                        if !entry.is_empty() {
                            values.push(entry);
                        }
                    }
                }
                if !values.is_empty() {
                    fields.insert(entries.name.clone(), FieldValue::Entries(values));
                }
            }
        } else if !rendering.source.trim().is_empty() {
            self.lose(
                "content that the export does not hold",
                format!("{at}: {}", rendering.source),
            );
        }
        for (name, raw) in url::form_urlencoded::parse(rendering.parameters.as_bytes()) {
            if raw.trim().is_empty() {
                continue;
            }
            match rule.parameters.get(&name) {
                Some(field) if field.skip => {}
                Some(field) => self.field(owner, None, field, &raw, at, &name, &mut fields),
                None => self.change(
                    format!("rendering parameter {name}"),
                    format!("{at}: {raw}"),
                ),
            }
        }
        fields
    }
}

enum Parent {
    Page,
    Rendering(usize),
    /// A placeholder of a rendering that is not on the page.
    Missing,
}

/// The region a rendering is in, and what that region belongs to. Sitecore writes nested
/// placeholders as a path: `/main/tabs-{UID}-0` names the rendering that owns the last one,
/// `/main/column-1-2` the number in that rendering's `DynamicPlaceholderId`, and
/// `/main/sidebar` neither.
fn placement(renderings: &[layout::Rendering], index: usize) -> (String, Parent) {
    let place = renderings[index].placeholder.trim_matches('/');
    let Some((outer, last)) = place.rsplit_once('/') else {
        // A dynamic placeholder can also stand alone, without the path to it.
        let (region, owner) = split_dynamic(place);
        return match owner {
            Some(uid) => (region, owner_of(renderings, index, uid)),
            None => (region, Parent::Page),
        };
    };
    let (region, owner) = split_dynamic(last);
    if let Some(uid) = owner {
        return (region, owner_of(renderings, index, uid));
    }
    let same = |other: &str| other.trim_matches('/').eq_ignore_ascii_case(outer);
    let candidates: Vec<usize> = (0..renderings.len())
        .filter(|other| *other != index && same(&renderings[*other].placeholder))
        .collect();
    if let Some((name, number)) = last.rsplit_once('-')
        && number.parse::<u32>().is_ok()
    {
        let numbered = candidates.iter().find(|candidate| {
            let parameters = renderings[**candidate].parameters.as_bytes();
            url::form_urlencoded::parse(parameters)
                .any(|(key, value)| key == "DynamicPlaceholderId" && value == number)
        });
        if let Some(numbered) = numbered {
            return (name.to_owned(), Parent::Rendering(*numbered));
        }
    }
    match candidates[..] {
        [one] => (region, Parent::Rendering(one)),
        // Several could own it. The nearest one before it is the likeliest.
        [first, ..] => {
            let before = candidates
                .iter()
                .rev()
                .find(|candidate| **candidate < index);
            (region, Parent::Rendering(*before.unwrap_or(&first)))
        }
        // The owner belongs to the page's design, which the page does not hold.
        [] => (region, Parent::Page),
    }
}

fn owner_of(renderings: &[layout::Rendering], index: usize, uid: Uuid) -> Parent {
    let owner = renderings.iter().position(|other| other.uid == Some(uid));
    owner
        .filter(|owner| *owner != index)
        .map_or(Parent::Missing, Parent::Rendering)
}

/// Splits `tabs-{UID}-0` into its region, `tabs`, and the owner. The first of several
/// placeholders with one name keeps the name, and later ones add their number.
fn split_dynamic(placeholder: &str) -> (String, Option<Uuid>) {
    let Some((name, rest)) = placeholder.split_once('{') else {
        return (placeholder.to_owned(), None);
    };
    let Some((uid, number)) = rest.split_once('}') else {
        return (placeholder.to_owned(), None);
    };
    let name = name.trim_end_matches(['-', '_']);
    match number.trim_start_matches(['-', '_']) {
        "" | "0" => (name.to_owned(), parse_id(uid)),
        number => (format!("{name}-{number}"), parse_id(uid)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_placeholders_find_their_owner() {
        let uid = |n: u128| Uuid::from_u128(n);
        let rendering = |n: u128, placeholder: &str, parameters: &str| layout::Rendering {
            uid: Some(uid(n)),
            placeholder: placeholder.into(),
            parameters: parameters.into(),
            ..Default::default()
        };
        let tabs = format!("/main/tabs-{{{}}}-", uid(1));
        let gone = format!("/main/tabs-{{{}}}-0", uid(99));
        let page = [
            rendering(1, "main", ""),
            rendering(2, &format!("{tabs}0"), ""),
            rendering(3, &format!("{tabs}1"), ""),
            rendering(4, "/side", "DynamicPlaceholderId=7"),
            rendering(5, "side", "DynamicPlaceholderId=8"),
            rendering(6, "/side/column-1-7", ""),
            rendering(7, "/side/column-1-8", ""),
            rendering(8, "/main/extra", ""),
            rendering(9, "/design/content", ""),
            rendering(10, &gone, ""),
        ];
        let show = |index| match placement(&page, index) {
            (region, Parent::Page) => format!("{region} of page"),
            (region, Parent::Rendering(parent)) => format!("{region} of {}", parent + 1),
            (region, Parent::Missing) => format!("{region} missing"),
        };
        let all: Vec<String> = (0..page.len()).map(show).collect();
        assert_eq!(
            all,
            [
                "main of page",
                "tabs of 1",
                "tabs-1 of 1",
                "side of page",
                "side of page",
                "column-1 of 4",
                "column-1 of 5",
                "extra of 1",
                "content of page",
                "tabs missing",
            ]
        );
    }
}
