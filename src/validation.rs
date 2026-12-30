//! Checks pages and shared items against the templates, component types and item types they use.
//! `Definitions` loads those, with what else the check needs to know.
use std::collections::{BTreeSet, HashMap, HashSet};

use mysql::prelude::Queryable;

use crate::{
    ApiError, Component, ComponentType, ComponentTypeId, Field, FieldKind, FieldValue, Fields,
    Item, ItemType, ItemTypeId, Page, PageId, Result, Template, TemplateId,
    audience::{Audience, GroupId, ShownTo},
    dates::is_date,
    db::{IDS, db_error, json, require_component_type, require_template},
    fields::{page_ids, relink_values, visit_page, visit_values},
    media, member_groups, richtext, uses,
};

/// How deep components nest, counting one placed directly on the page as level 1.
/// `web/src/lib/components.ts` holds the same limit for the editor.
pub(crate) const MAX_LEVELS: usize = 5;

// One operation's definitions, shared by validation and snapshot construction.
// Never retained across transactions, so schema changes need no cache invalidation.
#[derive(Default)]
pub(crate) struct Definitions {
    pub(crate) templates: HashMap<TemplateId, Template>,
    pub(crate) component_types: HashMap<ComponentTypeId, ComponentType>,
    /// Existing media that the pages reference; see `media::in_value`. Missing IDs are absent.
    pub(crate) media: HashMap<media::MediaId, media::Media>,
    /// The pages being validated, and the existing ones that their page fields name.
    pub(crate) pages: HashSet<String>,
    /// The type of each existing item that an item field names.
    pub(crate) items: HashMap<String, String>,
    /// Empty when no page being validated names a group.
    pub(crate) member_groups: HashSet<GroupId>,
}

impl Definitions {
    pub(crate) fn load(db: &mut impl Queryable, pages: &[Page]) -> Result<Self> {
        let mut definitions = Self::load_types(db, pages)?;
        definitions.load_named(db, pages)?;
        Ok(definitions)
    }

    /// As `load`, but without what the pages name, which depends on what the definitions say.
    pub(crate) fn load_types(db: &mut impl Queryable, pages: &[Page]) -> Result<Self> {
        let mut definitions = Self::default();
        for page in pages {
            if !definitions.templates.contains_key(&page.template_id) {
                definitions.templates.insert(
                    page.template_id.clone(),
                    require_template(db, &page.template_id)?,
                );
            }
            for component in &page.components {
                if !definitions.component_types.contains_key(&component.type_id) {
                    definitions.component_types.insert(
                        component.type_id.clone(),
                        require_component_type(db, &component.type_id)?,
                    );
                }
            }
        }
        if pages
            .iter()
            .any(|page| page.member_groups().next().is_some())
        {
            let groups = member_groups::load(db)?.groups;
            definitions.member_groups = groups.into_iter().map(|group| group.id).collect();
        }
        Ok(definitions)
    }

    /// Loads the pages, items and media that `pages` name under the current definitions.
    pub(crate) fn load_named(&mut self, db: &mut impl Queryable, pages: &[Page]) -> Result<()> {
        self.pages
            .extend(pages.iter().map(|page| page.id.to_string()));
        let mut linked = BTreeSet::new();
        let mut used = BTreeSet::new();
        for page in pages {
            let page_fields = self
                .templates
                .get(&page.template_id)
                .map_or(&[][..], |t| &t.fields);
            visit_page(page, page_fields, &self.component_types, |field, value| {
                linked.extend(page_ids(field, value));
            });
            used.extend(uses::of_page(page, page_fields, &self.component_types));
        }
        self.find(db, linked, &used)?;
        self.load_media(db, pages)
    }

    /// Adds those of `pages` and `items` that exist. Asks only about the ones not known yet, so
    /// that checking the whole site does not look up each of its pages.
    fn find(
        &mut self,
        db: &mut impl Queryable,
        mut pages: BTreeSet<&str>,
        items: &BTreeSet<String>,
    ) -> Result<()> {
        pages.retain(|id| !self.pages.contains(*id));
        if !pages.is_empty() {
            let query = format!("SELECT p.id FROM {IDS} JOIN pages p ON p.id=ids.id");
            let found: Vec<String> = db.exec(query, (json(&pages)?,)).map_err(db_error)?;
            self.pages.extend(found);
        }
        let items: Vec<&String> = items
            .iter()
            .filter(|id| !self.items.contains_key(*id))
            .collect();
        if !items.is_empty() {
            let query = format!("SELECT i.id,i.type_id FROM {IDS} JOIN items i ON i.id=ids.id");
            let found: Vec<(String, String)> =
                db.exec(query, (json(&items)?,)).map_err(db_error)?;
            self.items.extend(found);
        }
        Ok(())
    }

    /// What validating `items` needs, given their types. The items count as
    /// existing, so items saved together may reference each other.
    pub(crate) fn load_for_items(
        db: &mut impl Queryable,
        items: &[Item],
        types: &HashMap<ItemTypeId, ItemType>,
    ) -> Result<Self> {
        let mut definitions = Self::default();
        let mut linked = BTreeSet::new();
        let mut used = BTreeSet::new();
        for item in items {
            definitions
                .items
                .insert(item.id.to_string(), item.type_id.to_string());
            let Some(kind) = types.get(&item.type_id) else {
                continue;
            };
            visit_values(&kind.fields, &item.fields, &mut |field, value| {
                linked.extend(page_ids(field, value));
            });
            uses::collect(&kind.fields, &item.fields, &mut used);
            for id in media::referenced_values(&kind.fields, &item.fields) {
                if !definitions.media.contains_key(&id)
                    && let Some(found) = media::find(db, &id)?
                {
                    definitions.media.insert(id, found);
                }
            }
        }
        definitions.find(db, linked, &used)?;
        Ok(definitions)
    }

    pub(crate) fn validate_item(&self, item: &Item, kind: &ItemType) -> Result<()> {
        if item.name.trim().is_empty() {
            return Err(ApiError::bad("item name is required"));
        }
        validate_fields(&kind.fields, &item.fields, self, "")
    }

    /// Whether `id` is an existing item of a type that `field` accepts.
    pub(crate) fn accepts_item(&self, field: &Field, id: &str) -> bool {
        self.items
            .get(id)
            .is_some_and(|kind| field.item_types.iter().any(|t| t == kind.as_str()))
    }

    /// Points the page fields of `page` and its components at the new page of each old ID.
    pub(crate) fn relink(&self, page: &mut Page, ids: &HashMap<String, PageId>) {
        if let Some(template) = self.templates.get(&page.template_id) {
            relink_values(&template.fields, &mut page.fields, ids);
        }
        for component in &mut page.components {
            if let Some(component_type) = self.component_types.get(&component.type_id) {
                relink_values(&component_type.fields, &mut component.fields, ids);
            }
        }
    }

    fn load_media(&mut self, db: &mut impl Queryable, pages: &[Page]) -> Result<()> {
        for page in pages {
            let page_fields = self
                .templates
                .get(&page.template_id)
                .map_or(&[][..], |t| &t.fields);
            for id in media::referenced(page, page_fields, &self.component_types) {
                if !self.media.contains_key(&id)
                    && let Some(item) = media::find(db, &id)?
                {
                    self.media.insert(id, item);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate(&self, page: &Page) -> Result<()> {
        if page.title.trim().is_empty() {
            return Err(ApiError::bad("title is required"));
        }
        let mut aliases = HashSet::new();
        for alias in &page.aliases {
            if alias == &page.slug || !aliases.insert(alias) {
                return Err(ApiError::bad(
                    "aliases must be unique and different from the page path",
                ));
            }
        }
        if let Some(image) = &page.seo.image
            && !self.media.get(image).is_some_and(media::Media::is_image)
        {
            return Err(ApiError::bad(
                "social image must reference an uploaded image",
            ));
        }
        let names_no_group = matches!(&page.audience, Audience::Groups(groups) if groups.is_empty())
            || page
                .components
                .iter()
                .any(|c| matches!(&c.shown_to, Some(ShownTo::Groups(groups)) if groups.is_empty()));
        if names_no_group {
            return Err(ApiError::bad("choose at least one member group"));
        }
        if let Some(id) = page
            .member_groups()
            .find(|id| !self.member_groups.contains(id))
        {
            return Err(ApiError::bad(format!(
                "there is no member group {}; an administrator adds it under Organization",
                String::from(id.clone())
            )));
        }
        let template = self
            .templates
            .get(&page.template_id)
            .ok_or_else(ApiError::not_found)?;
        validate_fields(&template.fields, &page.fields, self, "")?;
        let mut components: HashMap<&str, &Component> = HashMap::new();
        for component in &page.components {
            if component.id.trim().is_empty()
                || components.insert(&component.id, component).is_some()
            {
                return Err(ApiError::bad("component ids must be non-empty and unique"));
            }
        }
        // Two components may have regions of the same name, so a count belongs to one place.
        let mut counts: HashMap<(Option<&str>, &str), usize> = HashMap::new();
        // A visitor gets one of the versions of a component, so together they count as one.
        let mut places: HashMap<&str, (Option<&str>, &str)> = HashMap::new();
        for component in &page.components {
            let regions = match &component.parent {
                None => &template.regions,
                Some(_) => &self.parent_type(component, &components)?.regions,
            };
            let region = regions
                .iter()
                .find(|r| r.name == component.region)
                .ok_or_else(|| ApiError::bad(format!("unknown region: {}", component.region)))?;
            if !region.allowed_component_types.contains(&component.type_id) {
                return Err(ApiError::bad(format!(
                    "component type {} is not allowed in region {}",
                    component.type_id, component.region
                )));
            }
            let place = (component.parent.as_deref(), component.region.as_str());
            let count = counts.entry(place).or_default();
            match places.insert(component.versions(), place) {
                None => *count += 1,
                Some(other) if other == place => {}
                Some(_) => {
                    return Err(ApiError::bad(
                        "the versions of a component must be in the same region",
                    ));
                }
            }
            if *count > region.max_components {
                return Err(ApiError::bad(format!(
                    "region {} exceeds maximum",
                    region.name
                )));
            }
            let component_type = self
                .component_types
                .get(&component.type_id)
                .ok_or_else(ApiError::not_found)?;
            validate_component(component, component_type, self)?;
        }
        Ok(())
    }

    /// The type of the component that `component` is in, after checking that following
    /// parents from there ends at the page within `MAX_LEVELS`.
    fn parent_type(
        &self,
        component: &Component,
        components: &HashMap<&str, &Component>,
    ) -> Result<&ComponentType> {
        let parent_of = |child: &Component| {
            let id = child.parent.as_deref()?;
            Some(components.get(id).copied().ok_or_else(|| {
                ApiError::bad(format!(
                    "component {} is inside {id}, which is not on the page",
                    child.id
                ))
            }))
        };
        let mut ancestors = 0;
        let mut at = component;
        while let Some(parent) = parent_of(at) {
            at = parent?;
            ancestors += 1;
            if ancestors >= MAX_LEVELS {
                return Err(ApiError::bad(format!(
                    "component {} is more than {MAX_LEVELS} levels deep, or inside itself",
                    component.id
                )));
            }
        }
        let parent = parent_of(component).ok_or_else(ApiError::not_found)??;
        self.component_types
            .get(&parent.type_id)
            .ok_or_else(ApiError::not_found)
    }
}

fn validate_component(
    component: &Component,
    component_type: &ComponentType,
    definitions: &Definitions,
) -> Result<()> {
    validate_fields(&component_type.fields, &component.fields, definitions, "")
}

/// What item fields hold, for errors.
const ITEM_SHAPE: &str = "existing shared items of a type it accepts";

/// `prefix` names the enclosing group entry in errors, such as `faq entry 2 `.
fn validate_fields(
    fields: &[Field],
    values: &Fields,
    definitions: &Definitions,
    prefix: &str,
) -> Result<()> {
    for key in values.keys() {
        if !fields.iter().any(|f| &f.name == key) {
            return Err(ApiError::bad(format!("unknown field: {prefix}{key}")));
        }
    }
    for field in fields {
        let name = format!("{prefix}{}", field.name);
        let wrong_type = |shape: &str| ApiError::bad(format!("field {name} must be {shape}"));
        let empty = match (field.kind, values.get(&field.name)) {
            (_, None) => true,
            (FieldKind::Boolean, Some(FieldValue::Boolean(_))) => false,
            (FieldKind::Boolean, Some(_)) => return Err(wrong_type("true or false")),
            (FieldKind::Number, Some(FieldValue::Number(_))) => false,
            (FieldKind::Number, Some(_)) => return Err(wrong_type("a number")),
            (FieldKind::Group, Some(FieldValue::Entries(entries))) => {
                for (index, entry) in entries.iter().enumerate() {
                    let prefix = format!("{name} entry {} ", index + 1);
                    validate_fields(&field.fields, entry, definitions, &prefix)?;
                }
                entries.is_empty()
            }
            (FieldKind::Group, Some(_)) => return Err(wrong_type("a list of entries")),
            // JSON cannot tell an empty list of IDs from an empty group.
            (FieldKind::Pages | FieldKind::Items, Some(FieldValue::Entries(entries)))
                if entries.is_empty() =>
            {
                true
            }
            (FieldKind::Pages | FieldKind::Items, Some(FieldValue::Ids(ids))) => {
                let mut seen = HashSet::new();
                for id in ids {
                    if field.kind == FieldKind::Pages {
                        if !definitions.pages.contains(id) {
                            return Err(wrong_type("existing pages"));
                        }
                    } else if !definitions.accepts_item(field, id) {
                        return Err(wrong_type(ITEM_SHAPE));
                    }
                    if !seen.insert(id) {
                        return Err(ApiError::bad(format!("field {name} lists {id} twice")));
                    }
                }
                ids.is_empty()
            }
            (FieldKind::Pages, Some(_)) => return Err(wrong_type("a list of page IDs")),
            (FieldKind::Items, Some(_)) => return Err(wrong_type("a list of item IDs")),
            (_, Some(FieldValue::Text(text))) => !validate_text(field, &name, text, definitions)?,
            (_, Some(_)) => return Err(wrong_type("a string")),
        };
        if field.required && empty {
            return Err(ApiError::bad(format!("field {name} is required")));
        }
    }
    Ok(())
}

/// Validates the string value of a text-like field; returns whether it has content.
fn validate_text(field: &Field, name: &str, text: &str, definitions: &Definitions) -> Result<bool> {
    let value = text.trim();
    let uploaded = || media::MediaId::parse(value).and_then(|id| definitions.media.get(&id));
    let check_links = || {
        if media::in_value(field, text)
            .iter()
            .all(|id| definitions.media.contains_key(id))
        {
            return Ok(());
        }
        Err(ApiError::bad(format!(
            "field {name} links to a file that is not in the media library"
        )))
    };
    if field.kind == FieldKind::Richtext {
        let has_content = richtext::validate(text, field.richtext.as_ref())?;
        return check_links().map(|()| has_content);
    }
    if value.is_empty() {
        return Ok(false);
    }
    let valid = match field.kind {
        FieldKind::Url => {
            validate_link(value)?;
            return check_links().map(|()| true);
        }
        FieldKind::Media => uploaded().is_some_and(media::Media::is_image),
        FieldKind::File => uploaded().is_some_and(|media| !media.is_image()),
        FieldKind::Date => is_date(value),
        FieldKind::Select => field.options.iter().any(|option| option.value == text),
        FieldKind::Page => definitions.pages.contains(text),
        FieldKind::Item => definitions.accepts_item(field, text),
        _ => true,
    };
    if valid {
        return Ok(true);
    }
    Err(ApiError::bad(match field.kind {
        FieldKind::Media => format!("field {name} must reference an uploaded image"),
        FieldKind::File => format!("field {name} must reference an uploaded PDF"),
        FieldKind::Date => format!("field {name} must be a date such as 2026-12-31"),
        FieldKind::Select => format!("field {name} must be one of its options"),
        FieldKind::Item => format!("field {name} must be {ITEM_SHAPE}"),
        _ => format!("field {name} must reference an existing page"),
    }))
}

/// Where a link may point: what `validate_url` takes, or an email address or phone number.
pub(crate) fn validate_link(value: &str) -> Result<()> {
    let written = value.bytes().all(|b| !b.is_ascii_control())
        && !value.contains(|c: char| c.is_whitespace() || c == '\\');
    let known = value.split_once(':').is_some_and(|(scheme, rest)| {
        // `mailto:?subject=…` lets the reader choose who gets the message.
        (scheme.eq_ignore_ascii_case("mailto") && (rest.starts_with('?') || rest.contains('@')))
            || (scheme.eq_ignore_ascii_case("tel") && rest.contains(|c: char| c.is_ascii_digit()))
    });
    if written && known {
        return Ok(());
    }
    validate_url(value).map_err(|_not_a_url| {
        ApiError::bad(
            "a link must be a relative path, an http/https URL, or a mailto: or tel: address",
        )
    })
}

pub(crate) fn validate_url(value: &str) -> Result<()> {
    if value
        .chars()
        .any(|character| character.is_control() || character.is_whitespace() || character == '\\')
    {
        return Err(ApiError::bad(
            "URL must be a relative path or an http/https URL",
        ));
    }
    if value.starts_with('/') && !value.starts_with("//") {
        return Ok(());
    }
    let parsed = value.parse::<axum::http::Uri>().ok();
    if parsed.as_ref().is_some_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri
                .authority()
                .is_some_and(|authority| !authority.host().is_empty())
    }) {
        Ok(())
    } else {
        Err(ApiError::bad(
            "URL must be a relative path or an http/https URL",
        ))
    }
}
