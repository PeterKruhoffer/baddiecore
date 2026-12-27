//! Turns items exported from Sitecore into a content package for `baddiecore import`.
//! `map` proposes a mapping from what the export holds, a developer edits it, and `convert`
//! applies it. The package keeps Sitecore's IDs, so converting a newer export and importing
//! it again updates the same pages.
//!
//! Nothing is left out silently: whatever has no place in the package is in the report.

mod access;
mod export;
mod layout;
mod mapping;
mod propose;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{BufWriter, Seek, Write},
    path::Path,
};

use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;
use zip::ZipWriter;

use crate::{
    Audience, Component, ComponentType, Field, FieldKind, FieldValue, Fields, ItemType, ItemTypeId,
    Page, PageId, Region, Renderer, SelectOption, SitePath, Template,
    db::StoredData,
    definitions::{MAX_LEVELS, validate_url},
    html::{self, Target},
    ids,
    media::{self, Media, MediaDraft, MediaId},
    package,
    serialization::{self, Error},
};
use access::Readers;
use export::{Export, Item, parse_id, parse_ids};
use mapping::{FieldRule, Kind, Mapping, Ordered, RenderingRule, TemplateRule, TimeZone};

/// Proposes a mapping for the export in `directory`, as the text of a mapping file.
pub fn map(directory: &Path, language: &str, root: Option<&str>) -> Result<String, Error> {
    propose::propose(&Export::read(directory, language)?, language, root)
}

/// What a conversion produced and what it could not carry over.
#[derive(Default)]
pub struct Report {
    pub pages: usize,
    pub items: usize,
    pub media: usize,
    /// Old address and new path of pages whose address changes.
    moved: Vec<(String, String)>,
    losses: BTreeMap<(Severity, String), Vec<String>>,
    /// What not every visitor could read in Sitecore, by kind.
    restricted: BTreeMap<String, Vec<String>>,
    /// Whether the export says who may read anything at all.
    has_access_rules: bool,
    /// Items outside the site that nothing on it uses, counted by the branch they are in.
    pub outside: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Content,
    Styling,
}

impl Report {
    fn lose(&mut self, severity: Severity, what: impl Into<String>, line: String) {
        self.losses
            .entry((severity, what.into()))
            .or_default()
            .push(line);
    }

    /// How many pieces of content are not in the package.
    pub fn missing(&self) -> usize {
        let content = self
            .losses
            .iter()
            .filter(|(key, _)| key.0 == Severity::Content);
        content.map(|(_, lines)| lines.len()).sum()
    }

    /// How many pages, shared items, files and components' content in the package were not
    /// for every visitor.
    pub fn restricted(&self) -> usize {
        self.restricted.values().map(Vec::len).sum()
    }

    /// Kinds of missing content, the most common first.
    pub fn summary(&self) -> Vec<(usize, &str)> {
        let content = self
            .losses
            .iter()
            .filter(|(key, _)| key.0 == Severity::Content);
        let mut kinds: Vec<_> = content.map(|(key, l)| (l.len(), key.1.as_str())).collect();
        kinds.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        kinds
    }

    pub fn to_text(&self) -> String {
        let mut text = format!(
            "# Sitecore conversion report\n\n{} pages, {} shared items and {} media files are in the package.\n",
            self.pages, self.items, self.media
        );
        text.push_str("\n## Who could read it in Sitecore\n\n");
        text.push_str(if !self.restricted.is_empty() {
            "**These pages are for members only in the package, whatever role they needed.** Your site has to check that a visitor is signed in before it shows one. Baddiecore does not protect anything else: shared items and the content of components show on every page that uses them, and files are public as soon as they are imported, to anyone who has their address.\n"
        } else if self.has_access_rules {
            "No access rule in the export kept visitors from anything in the package. Rules on items that are not in the export, or in your site's own code, do not show here.\n"
        } else {
            "The export has no access rules, so this report cannot tell whether some pages were for members only. Check that before you publish.\n"
        });
        for (what, lines) in &self.restricted {
            text.push_str(&format!("\n### {what} ({})\n\n", lines.len()));
            for line in lines {
                text.push_str(&format!("- {line}\n"));
            }
        }
        text.push_str("\n## Content that is not in the package\n");
        if self.missing() == 0 {
            text.push_str("\nNone.\n");
        }
        for (key, lines) in &self.losses {
            if key.0 == Severity::Content {
                text.push_str(&format!("\n### {} ({})\n\n", key.1, lines.len()));
                for line in lines {
                    text.push_str(&format!("- {line}\n"));
                }
            }
        }
        if !self.outside.is_empty() {
            text.push_str("\n## Unused parts of the export\n\n");
            text.push_str("Items and files that no page here uses.\n\n");
            for (branch, count) in &self.outside {
                text.push_str(&format!("- {branch} ({count})\n"));
            }
        }
        text.push_str("\n## Styling and details that changed\n\n");
        text.push_str("The text is in the package. Each line gives a count and one example.\n\n");
        for (key, lines) in &self.losses {
            if key.0 == Severity::Styling {
                text.push_str(&format!("- {} ×{}: {}\n", key.1, lines.len(), lines[0]));
            }
        }
        if !self.moved.is_empty() {
            text.push_str(&format!(
                "\n## Addresses that change ({})\n\nPaths hold only a–z, 0–9, - and _. Redirect these in your frontend.\n\n",
                self.moved.len()
            ));
            for (old, new) in &self.moved {
                text.push_str(&format!("- {old} → {new}\n"));
            }
        }
        text
    }
}

/// Converts the export in `directory` to a new package at `file`.
pub fn convert(directory: &Path, mapping: &str, file: &Path) -> Result<Report, Error> {
    let mapping = Mapping::parse(mapping)?;
    let export = Export::read(directory, &mapping.language)?;
    let failed = |e: String| Error(format!("write {}: {e}", file.display()));
    let output = File::create_new(file).map_err(|e| failed(e.to_string()))?;
    let converted = Converter::new(&export, &mapping, ZipWriter::new(BufWriter::new(output)))
        .and_then(Converter::run);
    if converted.is_err() {
        // Never leave half a package that looks whole.
        let _ = std::fs::remove_file(file);
    }
    converted
}

/// Finds the item a data source names: by ID, by path, or by a path below the page.
fn data_source<'a>(export: &'a Export, page: &Item, source: &str) -> Option<&'a Item> {
    let source = source.trim();
    if let Some(id) = parse_id(source) {
        return export.get(id);
    }
    if let Some(below) = source
        .strip_prefix("local:")
        .or(source.strip_prefix("page:"))
    {
        return export.at_path(&format!("{}/{}", page.path, below.trim_matches('/')));
    }
    source
        .starts_with("/sitecore/")
        .then(|| export.at_path(source))?
}

/// Whether `path` is `root` or below it.
fn is_within(path: &str, root: &str) -> bool {
    path.get(..root.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(root))
        && matches!(path.as_bytes().get(root.len()), None | Some(b'/'))
}

/// A definition that conversion collects while it meets values.
#[derive(Default)]
struct Definition {
    name: String,
    fields: Vec<Field>,
    regions: Vec<Region>,
}

/// Where media ended up in the package.
#[derive(Clone)]
struct Stored {
    id: MediaId,
    is_image: bool,
    path: String,
}

struct Converter<'a, W: Write + Seek> {
    export: &'a Export,
    mapping: &'a Mapping,
    zip: ZipWriter<W>,
    templates: HashMap<Uuid, &'a TemplateRule>,
    renderings: HashMap<Uuid, (&'a str, &'a RenderingRule)>,
    /// The new path of every page.
    pages: HashMap<Uuid, SitePath>,
    /// Pages by the address they had, folded by `fold`.
    addresses: HashMap<String, Uuid>,
    items: HashMap<Uuid, &'a ItemTypeId>,
    /// Media items by folded path below the media library.
    library: HashMap<String, Uuid>,
    /// Media met so far; `None` for a file the package cannot hold.
    media: HashMap<Uuid, Option<Stored>>,
    drafts: BTreeMap<MediaId, MediaDraft>,
    /// Definitions by group and ID, such as `templates/article`.
    definitions: BTreeMap<(&'static str, String), Definition>,
    /// Items whose content the package holds.
    used: HashSet<Uuid>,
    report: Report,
}

impl<'a, W: Write + Seek> Converter<'a, W> {
    fn new(export: &'a Export, mapping: &'a Mapping, zip: ZipWriter<W>) -> Result<Self, Error> {
        let mut converter = Self {
            export,
            mapping,
            zip,
            templates: HashMap::new(),
            renderings: HashMap::new(),
            pages: HashMap::new(),
            addresses: HashMap::new(),
            items: HashMap::new(),
            library: HashMap::new(),
            media: HashMap::new(),
            drafts: BTreeMap::new(),
            definitions: BTreeMap::new(),
            used: HashSet::new(),
            report: Report::default(),
        };
        let items = export.sorted();
        for (key, rule) in &mapping.templates.0 {
            let id = find_named(&items, key, "template", |item| {
                item.template == export::TEMPLATE
            })?;
            converter.templates.insert(id, rule);
        }
        for (key, rule) in &mapping.renderings.0 {
            let id = find_named(&items, key, "rendering", |item| {
                is_within(&item.path, "/sitecore/layout")
            })?;
            converter.renderings.insert(id, (key, rule));
        }
        for path in &export.repeated {
            let line = path.clone();
            let what = "item in more than one file (the last file counts)";
            converter.report.lose(Severity::Styling, what, line);
        }
        Ok(converter)
    }

    fn run(mut self) -> Result<Report, Error> {
        let items = self.export.sorted();
        self.plan_pages(&items);
        for item in &items {
            if let Some(kind) = self
                .templates
                .get(&item.template)
                .and_then(|r| r.item.as_ref())
                && self.wanted(item, "shared item")
            {
                self.items.insert(item.id, kind);
            }
            if item.has_blob()
                && let Some(path) = library_path(&item.path)
            {
                self.library.insert(fold(path), item.id);
            }
        }
        let aliases = self.aliases(&items);
        for item in &items {
            if let Some(path) = self.pages.get(&item.id).cloned() {
                let aliases = aliases.get(&item.id).cloned().unwrap_or_default();
                self.page(item, path, aliases)?;
            } else if let Some(kind) = self.items.get(&item.id).copied() {
                self.item(item, kind)?;
            }
        }
        self.report_unused(&items);
        self.report_access(&items);
        self.write_definitions()?;
        let drafts: Vec<MediaDraft> = std::mem::take(&mut self.drafts).into_values().collect();
        self.report.media = drafts.len();
        let files = serialization::media_files(&drafts)?;
        package::write(&mut self.zip, &files).map_err(|e| Error(e.1))?;
        self.zip
            .finish()
            .map_err(|e| Error(format!("write package: {e}")))?;
        Ok(self.report)
    }

    fn lose(&mut self, what: impl Into<String>, line: impl Into<String>) {
        self.report.lose(Severity::Content, what, line.into());
    }

    fn change(&mut self, what: impl Into<String>, line: impl Into<String>) {
        self.report.lose(Severity::Styling, what, line.into());
    }

    /// Standard values hold defaults, not content, and an item needs a version to be shown.
    fn wanted(&mut self, item: &Item, what: &str) -> bool {
        if !is_within(&item.path, "/sitecore/content") {
            return false;
        }
        if !item.has_version {
            self.used.insert(item.id);
            let what = format!("{what} without a version in {}", self.mapping.language);
            self.lose(what, item.path.clone());
        }
        item.has_version
    }

    fn plan_pages(&mut self, items: &[&'a Item]) {
        let root = self.mapping.root.trim_end_matches('/');
        let mut taken = HashSet::new();
        for item in items {
            let rule = self.templates.get(&item.template);
            if !is_within(&item.path, root)
                || rule.is_none_or(|rule| rule.page.is_none())
                || !self.wanted(item, "page")
            {
                continue;
            }
            let old = &item.path[root.len()..];
            if old.split('/').any(|name| name == "*") {
                self.used.insert(item.id);
                self.lose("wildcard page", item.path.clone());
                continue;
            }
            let mut path = new_path(old, item.id);
            let mut base = path.to_string();
            let mut number = 2;
            while !taken.insert(path.clone()) {
                // `/` and the longest paths have no room for a number, but an ID always has.
                let next = SitePath::parse(&format!("{}-{number}", base.trim_end_matches('/')));
                path = next.unwrap_or_else(|| {
                    base = format!("/{}", item.id);
                    SitePath::parse(&base).unwrap_or_else(SitePath::root)
                });
                number += 1;
            }
            let address = match old.to_lowercase().replace(' ', "-") {
                old if old.is_empty() => "/".to_owned(),
                old => old,
            };
            if path != address.as_str() {
                self.report.moved.push((address, path.to_string()));
            }
            // The first of two pages with one address had it.
            self.addresses.entry(fold(old)).or_insert(item.id);
            self.pages.insert(item.id, path);
        }
    }

    /// Paths from Sitecore's own list of aliases, by the page they lead to.
    fn aliases(&mut self, items: &[&'a Item]) -> HashMap<Uuid, Vec<SitePath>> {
        let mut found: HashMap<Uuid, Vec<SitePath>> = HashMap::new();
        let mut taken: HashSet<SitePath> = self.pages.values().cloned().collect();
        for item in items.iter().filter(|item| item.template == export::ALIAS) {
            let below = item.path.split_once("/Aliases/").map(|(_, below)| below);
            let Some(below) = below else { continue };
            let link = self.export.value(item, "Linked item").unwrap_or_default();
            let page = layout::first_element(link)
                .and_then(|link| parse_id(&link("id")?))
                .filter(|id| self.pages.contains_key(id));
            let alias = SitePath::parse(&format!("/{}", below.to_lowercase()));
            match (page, alias) {
                (Some(page), Some(alias)) if taken.insert(alias.clone()) => {
                    found.entry(page).or_default().push(alias);
                }
                _ => self.lose("alias", format!("/{below} → {}", link.trim())),
            }
        }
        found
    }

    fn page(
        &mut self,
        item: &'a Item,
        slug: SitePath,
        aliases: Vec<SitePath>,
    ) -> Result<(), Error> {
        let rule = self.templates[&item.template];
        let Some(template_id) = rule.page.clone() else {
            return Ok(());
        };
        let at = slug.to_string();
        let owner = ("templates", template_id.to_string());
        self.define(
            &owner,
            rule.name.as_deref(),
            self.template_name(item),
            &rule.fields,
        );
        self.used.insert(item.id);
        let read = |name: &Option<String>| {
            let value = self.export.value(item, name.as_deref()?)?.trim();
            (!value.is_empty()).then_some(value)
        };
        let title = read(&rule.title)
            .map(html::to_text)
            .unwrap_or_else(|| self.display_name(item));
        let mut seo = crate::seo::Seo::default();
        seo.title = read(&rule.seo.title).map(html::to_text).unwrap_or_default();
        seo.description = read(&rule.seo.description)
            .map(html::to_text)
            .unwrap_or_default();
        if let Some(raw) = read(&rule.seo.image) {
            let stored = self.field_media(raw, &at, "search image");
            seo.image = stored.filter(|m| m.is_image).map(|m| m.id);
        }
        let mut known: Vec<&str> = [&rule.title, &rule.seo.title, &rule.seo.description]
            .into_iter()
            .chain([&rule.seo.image])
            .filter_map(Option::as_deref)
            .collect();
        let fields = self.fields(&owner, None, item, &rule.fields, &mut known, &at);
        if self
            .export
            .system(item, export::NEVER_PUBLISH)
            .is_some_and(|v| v.trim() == "1")
        {
            self.lose("page that Sitecore never publishes", at.clone());
        }
        if let Some(until) = self.export.system(item, export::VALID_TO)
            && !until.trim().is_empty()
        {
            self.lose("expiry", format!("{at}: valid to {}", until.trim()));
        }
        let components = self.components(item, &owner, &at);
        let page = Page {
            id: PageId::parse(&page_id(item.id, &slug)).ok_or_else(|| Error("page ID".into()))?,
            title,
            slug,
            aliases,
            template_id,
            components,
            seo,
            fields,
            audience: match access::readers(self.export, item) {
                Readers::Everyone => Audience::Public,
                Readers::SignedIn | Readers::Named(_) => Audience::Members,
            },
            revision: 1,
            published_revision: None,
        };
        self.report.pages += 1;
        let file = serialization::converted_page_file(&page)?;
        package::write(&mut self.zip, &[file]).map_err(|e| Error(e.1))
    }

    fn item(&mut self, item: &'a Item, kind: &ItemTypeId) -> Result<(), Error> {
        let rule = self.templates[&item.template];
        let owner = ("item-types", kind.to_string());
        self.define(
            &owner,
            rule.name.as_deref(),
            self.template_name(item),
            &rule.fields,
        );
        self.used.insert(item.id);
        let title = rule.title.as_deref();
        let name = title
            .and_then(|field| self.export.value(item, field))
            .map(html::to_text)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| self.display_name(item));
        let at = format!("item {name}");
        let mut known: Vec<&str> = title.into_iter().collect();
        let fields = self.fields(&owner, None, item, &rule.fields, &mut known, &at);
        let item = crate::Item {
            id: item
                .id
                .to_string()
                .parse()
                .map_err(|e: &str| Error(e.into()))?,
            type_id: kind.clone(),
            name,
            fields,
            revision: 1,
            published_revision: None,
        };
        self.report.items += 1;
        let file = serialization::item_file(&item)?;
        package::write(&mut self.zip, &[file]).map_err(|e| Error(e.1))
    }

    fn template_name(&self, item: &Item) -> String {
        let template = self.export.get(item.template);
        template.map_or_else(|| item.template.to_string(), |t| t.name().to_owned())
    }

    fn display_name(&self, item: &Item) -> String {
        let name = self.export.own_system(item, export::DISPLAY_NAME);
        let name = name.map(str::trim).filter(|name| !name.is_empty());
        name.unwrap_or(item.name()).to_owned()
    }

    fn components(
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

    /// Converts the fields of `item` that have a rule, and reports the others with a value.
    /// `group` names the group field that the result is an entry of.
    fn fields(
        &mut self,
        owner: &(&'static str, String),
        group: Option<&str>,
        item: &'a Item,
        rules: &'a Ordered<FieldRule>,
        known: &mut Vec<&'a str>,
        at: &str,
    ) -> Fields {
        let mut fields = Fields::new();
        for (name, rule) in &rules.0 {
            known.push(name);
            if rule.skip {
                continue;
            }
            let raw = match self.export.value(item, name) {
                Some(raw) if !raw.trim().is_empty() => raw,
                _ => continue,
            };
            self.field(owner, group, rule, raw, at, name, &mut fields);
        }
        for name in self.export.filled(item) {
            if !known.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                let template = self.template_name(item);
                self.lose(
                    format!("field {name} of {template}, which has no mapping"),
                    at,
                );
            }
        }
        fields
    }

    /// Adds the value of one field to `fields`, or reports why it cannot.
    #[allow(clippy::too_many_arguments)]
    fn field(
        &mut self,
        owner: &(&'static str, String),
        group: Option<&str>,
        rule: &FieldRule,
        raw: &str,
        at: &str,
        name: &str,
        fields: &mut Fields,
    ) {
        let Some(kind) = rule.kind else { return };
        let at = format!("{at}, {name}");
        let trimmed = raw.trim();
        let value = match kind {
            Kind::Text => {
                let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                Some(FieldValue::Text(line))
            }
            Kind::Textarea => Some(FieldValue::Text(trimmed.to_owned())),
            Kind::Richtext => self.richtext(raw, &at).map(FieldValue::Text),
            Kind::Boolean => Some(FieldValue::Boolean(
                trimmed == "1" || trimmed.eq_ignore_ascii_case("true"),
            )),
            Kind::Number => match trimmed.parse() {
                Ok(number) => Some(FieldValue::Number(number)),
                Err(_) => {
                    self.lose("value that is not a number", format!("{at}: {trimmed}"));
                    None
                }
            },
            Kind::Date => match local_date(trimmed, self.mapping.time_zone) {
                Some((date, time)) => {
                    if time != "00:00" {
                        self.change("time of day", format!("{at}: {date} {time}"));
                    }
                    Some(date.into())
                }
                // Sitecore writes the year 1 for "no date".
                None if trimmed.starts_with("0001") => None,
                None => {
                    self.lose("value that is not a date", format!("{at}: {trimmed}"));
                    None
                }
            },
            Kind::Media | Kind::File => {
                let stored = self.field_media(raw, &at, "file");
                match stored {
                    Some(stored) if stored.is_image == (kind == Kind::Media) => {
                        Some(stored.id.as_str().into())
                    }
                    Some(stored) => {
                        let wanted = if stored.is_image { "a PDF" } else { "an image" };
                        self.lose(
                            format!("file in a field that takes {wanted}"),
                            format!("{at}: {}", stored.path),
                        );
                        None
                    }
                    None => None,
                }
            }
            Kind::Url | Kind::Page => {
                let (value, text) = self.link(raw, kind, &at);
                if let Some(text) = text {
                    match &rule.text {
                        Some(name) => {
                            fields.insert(name.clone(), text.into());
                        }
                        None => self.change("link text", format!("{at}: {text}")),
                    }
                }
                value.map(FieldValue::Text)
            }
            Kind::Pages => {
                let mut ids: Vec<String> = Vec::new();
                for id in parse_ids(raw) {
                    if let Some(path) = self.pages.get(&id) {
                        let page = page_id(id, path);
                        if !ids.contains(&page) {
                            ids.push(page);
                        }
                    } else {
                        self.lose_reference(id, &at);
                    }
                }
                (!ids.is_empty()).then_some(FieldValue::Ids(ids))
            }
            Kind::Item | Kind::Items => {
                let mut ids: Vec<String> = Vec::new();
                for id in parse_ids(raw) {
                    let Some(kind) = self.items.get(&id).copied() else {
                        self.lose_reference(id, &at);
                        continue;
                    };
                    let accepted = self.defined(owner, group, &rule.name);
                    if let Some(accepted) = accepted.map(|field| &mut field.item_types)
                        && !accepted.contains(kind)
                    {
                        accepted.push(kind.clone());
                        accepted.sort();
                    }
                    if !ids.contains(&id.to_string()) {
                        ids.push(id.to_string());
                    }
                }
                if ids.is_empty() && parse_ids(raw).is_empty() {
                    self.lose("value that names no item", format!("{at}: {trimmed}"));
                }
                match kind {
                    _ if ids.is_empty() => None,
                    Kind::Items => Some(FieldValue::Ids(ids)),
                    _ => {
                        for extra in ids.iter().skip(1) {
                            self.lose("item after the first", format!("{at}: {extra}"));
                        }
                        ids.into_iter().next().map(FieldValue::Text)
                    }
                }
            }
            Kind::Select => {
                // A list that holds IDs is still clearer by name.
                let id = parse_id(trimmed).and_then(|id| self.export.get(id));
                let value = id.map_or(trimmed, |item| item.name()).to_owned();
                let options = self.defined(owner, group, &rule.name);
                if let Some(options) = options.map(|field| &mut field.options)
                    && !options.iter().any(|option| option.value == value)
                {
                    options.push(SelectOption {
                        value: value.clone(),
                        label: value.clone(),
                    });
                    options.sort_by(|a, b| a.value.cmp(&b.value));
                }
                Some(value.into())
            }
        };
        let Some(value) = value else { return };
        if fields.contains_key(&rule.name) {
            let what = "second value for one field";
            self.lose(what, format!("{at}: {}", shorten(trimmed)));
            return;
        }
        fields.insert(rule.name.clone(), value);
    }

    fn lose_reference(&mut self, id: Uuid, at: &str) {
        let (what, target) = match self.export.get(id) {
            Some(item) => (
                "reference to something that is not in the package",
                item.path.clone(),
            ),
            None => ("reference to an item the export lacks", id.to_string()),
        };
        self.lose(what, format!("{at}: {target}"));
    }

    fn richtext(&mut self, raw: &str, at: &str) -> Option<String> {
        let mut dead = Vec::new();
        let (document, losses) = html::to_richtext(raw, &mut |href| {
            let (target, note) = self.address(href);
            dead.extend(note);
            target
        });
        for address in dead {
            self.lose(
                "link to a page that is not in the package",
                format!("{at}: {address}"),
            );
        }
        // Sitecore's rules, for one, are elements without text, so all of the value is gone.
        if document.is_none() && losses.iter().any(|loss| loss.what.starts_with("element ")) {
            self.lose("markup without text", format!("{at}: {}", shorten(raw)));
            return None;
        }
        for loss in losses {
            let mut what = loss.what;
            let mut line = match loss.detail.as_str() {
                "" => at.to_owned(),
                detail => format!("{at}: {detail}"),
            };
            if what == "image" {
                // Editors can place the image themselves once it is in the library.
                let source = loss.detail.split(" (").next().unwrap_or_default();
                let stored = self.media_at(source).and_then(|id| self.stored(id, ""));
                if let Some(draft) = stored.and_then(|s| self.drafts.get(&s.id)) {
                    what = "image in text (the file is in the media library)".into();
                    line = format!("{at}: {} in {}", draft.filename, draft.folder);
                } else {
                    what = "image in text (no file)".into();
                }
            }
            let severity = if loss.content {
                Severity::Content
            } else {
                Severity::Styling
            };
            self.report.lose(severity, what, line);
        }
        document
    }

    /// Where a link in rich text leads, and the address when nothing answers there.
    fn address(&mut self, href: &str) -> (Target, Option<String>) {
        let href = href.trim();
        let lower = href.to_ascii_lowercase();
        if let Some(at) = lower.find("link.aspx?_id=") {
            let rest = &href[at + "link.aspx?_id=".len()..];
            let end = rest.find(['&', '#', '?']).unwrap_or(rest.len());
            let fragment = rest.find('#').map_or("", |at| &rest[at..]);
            let Some(id) = parse_id(&rest[..end]) else {
                return (Target::Nowhere, None);
            };
            if let Some(path) = self.pages.get(&id) {
                let target = Target::Page {
                    id: page_id(id, path),
                    address: format!("{path}{fragment}"),
                };
                return (target, None);
            }
            if let Some(stored) = self.stored(id, "") {
                return (Target::To(stored.path), None);
            }
            return (Target::Nowhere, None);
        }
        let own = Url::parse(href).ok().filter(|url| {
            let host = url.host_str().unwrap_or_default();
            let mut hosts = self.mapping.hosts.iter();
            hosts.any(|own| own.eq_ignore_ascii_case(host))
        });
        let local = match &own {
            Some(url) => url[url::Position::BeforePath..].to_owned(),
            None => href.to_owned(),
        };
        if own.is_some() || !lower.contains("://") {
            if let Some(id) = self.media_at(&local) {
                return match self.stored(id, "") {
                    Some(stored) => (Target::To(stored.path), None),
                    None => (Target::Nowhere, None),
                };
            }
            if local.starts_with('/') && !local.starts_with("//") {
                let end = local.find(['?', '#']).unwrap_or(local.len());
                let (path, suffix) = local.split_at(end);
                if let Some(id) = self.addresses.get(&fold(path)) {
                    let path = &self.pages[id];
                    let target = Target::Page {
                        id: page_id(*id, path),
                        address: format!("{path}{suffix}"),
                    };
                    return (target, None);
                }
                let kept = encode(&local);
                if validate_url(&kept).is_ok() {
                    return (Target::To(kept), Some(local));
                }
            }
            return (Target::Nowhere, None);
        }
        match Url::parse(href) {
            Ok(url) if validate_url(url.as_str()).is_ok() => (Target::To(url.into()), None),
            _ => (Target::Nowhere, None),
        }
    }

    /// The value and the text of a link field, for a `url` or `page` field.
    fn link(&mut self, raw: &str, kind: Kind, at: &str) -> (Option<String>, Option<String>) {
        let Some(link) = layout::first_element(raw) else {
            // Fields such as Droptree hold an ID, and Internal Link a path.
            let raw = raw.trim();
            let named = data_source_by_name(self.export, raw);
            let Some(id) = parse_id(raw).or(named.map(|item| item.id)) else {
                self.lose("link", format!("{at}: {raw}"));
                return (None, None);
            };
            return (self.link_to(id, "", kind, at), None);
        };
        let text = link("text").map(|text| text.trim().to_owned());
        // What Sitecore's link dialog leaves behind when nobody filled in an address.
        let url = link("url")
            .filter(|url| !matches!(url.trim(), "#" | "http://" | "https://" | "http://#"))
            .unwrap_or_default();
        let id = link("id").as_deref().and_then(parse_id);
        let linktype = link("linktype").unwrap_or_default().to_ascii_lowercase();
        let mut suffix = String::new();
        if let Some(query) = link("querystring") {
            suffix.push_str(&format!("?{}", query.trim_start_matches('?')));
        }
        if let Some(anchor) = link("anchor") {
            suffix.push_str(&format!("#{}", anchor.trim_start_matches('#')));
        }
        // Older links name the item by path instead of ID.
        let id = id.or_else(|| data_source_by_name(self.export, &url).map(|item| item.id));
        let value = match id {
            Some(id) if linktype != "external" => self.link_to(id, &encode(&suffix), kind, at),
            _ if url.is_empty() => {
                if linktype == "anchor" {
                    self.lose("link", format!("{at}: {suffix}"));
                }
                None
            }
            _ if kind == Kind::Page => {
                self.lose("link in a field that takes a page", format!("{at}: {url}"));
                None
            }
            _ => {
                let (target, dead) = self.address(&url);
                if let Some(address) = dead {
                    let what = "link to a page that is not in the package";
                    self.lose(what, format!("{at}: {address}"));
                }
                match target {
                    Target::To(address) | Target::Page { address, .. } => Some(address),
                    Target::Nowhere => {
                        self.lose("link", format!("{at}: {url}"));
                        None
                    }
                }
            }
        };
        (value, text)
    }

    fn link_to(&mut self, id: Uuid, suffix: &str, kind: Kind, at: &str) -> Option<String> {
        if let Some(path) = self.pages.get(&id).cloned() {
            if kind == Kind::Url {
                return Some(format!("{path}{suffix}"));
            }
            if !suffix.is_empty() {
                self.change(
                    "place on a page that a link leads to",
                    format!("{at}: {suffix}"),
                );
            }
            return Some(page_id(id, &path));
        }
        let is_media = self.export.get(id).is_some_and(Item::has_blob);
        if is_media && kind == Kind::Url {
            return self.stored(id, "").map(|stored| stored.path);
        }
        self.lose_reference(id, at);
        None
    }

    /// The media that an image or file field shows.
    fn field_media(&mut self, raw: &str, at: &str, what: &str) -> Option<Stored> {
        let (id, alt) = match layout::first_element(raw) {
            Some(element) => {
                let id = element("mediaid").as_deref().and_then(parse_id);
                let id = id.or_else(|| self.media_at(&element("src")?));
                let id = id.or_else(|| {
                    let path = element("mediapath")?;
                    self.library.get(&fold(&path)).copied()
                });
                (id, element("alt").unwrap_or_default())
            }
            None => (parse_id(raw), String::new()),
        };
        let Some(id) = id else {
            // An editor who clears an image leaves an empty element.
            if raw.contains("src=") || !raw.trim_start().starts_with('<') {
                self.lose(
                    format!("{what} without an ID"),
                    format!("{at}: {}", shorten(raw)),
                );
            }
            return None;
        };
        if !self.media.contains_key(&id) && self.export.get(id).is_none() {
            self.lose("media that the export does not hold", format!("{at}: {id}"));
            return None;
        }
        let stored = self.stored(id, alt.trim())?;
        let draft = self.drafts.get(&stored.id).map(|draft| draft.alt.clone());
        if let Some(kept) = draft.filter(|kept| !alt.trim().is_empty() && kept != alt.trim()) {
            self.change(
                "alt text of one use (the file has one alt text)",
                format!("{at}: \"{}\" is \"{kept}\"", alt.trim()),
            );
        }
        Some(stored)
    }

    /// The media item that an address such as `-/media/images/boat.ashx?w=300` names.
    fn media_at(&self, address: &str) -> Option<Uuid> {
        let lower = address.to_ascii_lowercase();
        let start = ["-/media/", "~/media/", "-/jssmedia/", "~/jssmedia/"]
            .iter()
            .find_map(|prefix| Some(lower.find(prefix)? + prefix.len()))?;
        // An address on another site is not one of ours.
        let before = &lower[..start];
        if before.contains("://")
            && !self
                .mapping
                .hosts
                .iter()
                .any(|h| before.contains(&h.to_ascii_lowercase()))
        {
            return None;
        }
        let rest = &address[start..];
        let path = rest.split(['?', '#']).next()?;
        let path = path.rsplit_once('.').map_or(path, |(path, _)| path);
        parse_id(path).or_else(|| self.library.get(&fold(path)).copied())
    }

    /// Puts a media item into the package the first time something uses it.
    fn stored(&mut self, id: Uuid, alt: &str) -> Option<Stored> {
        if !self.media.contains_key(&id) {
            let stored = match self.store(id) {
                Ok(stored) => Some(stored),
                Err(reason) => {
                    let item = self.export.get(id);
                    let path = item.map_or_else(|| id.to_string(), |item| item.path.clone());
                    self.lose("media file", format!("{path}: {reason}"));
                    None
                }
            };
            self.media.insert(id, stored);
        }
        let stored = self.media[&id].clone()?;
        // An image without an alt text of its own gets the first one a page gives it.
        if let Some(draft) = self.drafts.get_mut(&stored.id)
            && draft.alt.is_empty()
        {
            draft.alt = alt.to_owned();
        }
        Some(stored)
    }

    fn store(&mut self, id: Uuid) -> Result<Stored, String> {
        let item = self.export.get(id).ok_or("the export does not hold it")?;
        self.used.insert(id);
        if !item.has_blob() {
            return Err("its file is not in the export".into());
        }
        let bytes = self.export.blob(item).map_err(|e| e.0)?;
        if bytes.len() > media::MAX_BYTES {
            return Err(format!("larger than {} MB", media::MAX_BYTES >> 20));
        }
        let content_type =
            media::sniff(&bytes).ok_or("only PDFs and PNG, JPEG, GIF, WebP and AVIF images fit")?;
        // Browsers keep media forever, so a replaced file needs an ID of its own.
        let mut hash = Sha256::new();
        hash.update(id.as_bytes());
        hash.update(&bytes);
        let mut half = [0; 16];
        half.copy_from_slice(&hash.finalize()[..16]);
        let media_id = uuid::Builder::from_custom_bytes(half)
            .into_uuid()
            .to_string();
        let media_id = MediaId::parse(&media_id).ok_or("unusable ID")?;
        let extension = self.export.value(item, "Extension").unwrap_or_default();
        let filename = match extension.trim().trim_start_matches('.') {
            "" => item.name().to_owned(),
            extension => format!("{}.{extension}", item.name()),
        };
        let folder = library_path(&item.path)
            .and_then(|path| path.rsplit_once('/'))
            .map_or("", |(folder, _)| folder);
        let folder = match folder.chars().count() {
            0..=80 => folder,
            _ => folder.rsplit('/').next().unwrap_or(folder),
        };
        let mut draft = MediaDraft {
            id: media_id.clone(),
            filename: filename
                .chars()
                .rev()
                .take(200)
                .collect::<Vec<_>>()
                .iter()
                .rev()
                .collect(),
            alt: self
                .export
                .value(item, "Alt")
                .unwrap_or_default()
                .trim()
                .to_owned(),
            folder: folder.chars().take(80).collect(),
            audience: None,
        };
        draft.normalize(content_type).map_err(|e| e.1)?;
        let media = Media {
            id: media_id.clone(),
            filename: draft.filename.clone(),
            content_type: content_type.into(),
            size: 0,
            alt: String::new(),
            uploaded_by: String::new(),
            created_at: 0,
            width: None,
            height: None,
            audience: crate::Audience::Public,
        };
        package::write_media(&mut self.zip, &media_id, &bytes).map_err(|e| e.1)?;
        self.drafts.insert(media_id.clone(), draft);
        Ok(Stored {
            id: media_id,
            is_image: media.is_image(),
            path: media.path(),
        })
    }

    fn define(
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

    fn define_fields(&mut self, owner: &(&'static str, String), rules: &Ordered<FieldRule>) {
        for (name, rule) in rules.0.iter().filter(|(_, rule)| !rule.skip) {
            self.define_field(owner, None, name, rule);
        }
    }

    fn define_entries(&mut self, owner: &(&'static str, String), rule: &mapping::EntriesRule) {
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

    fn define_field(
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

    fn defined(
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

    fn write_definitions(&mut self) -> Result<(), Error> {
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
        let files = serialization::export_files(&data)?;
        package::write(&mut self.zip, &files).map_err(|e| Error(e.1))
    }

    /// Names what the package makes readable for more people than Sitecore did.
    fn report_access(&mut self, items: &[&'a Item]) {
        for item in items {
            let rules = self.export.own_system(item, export::SECURITY);
            self.report.has_access_rules |= rules.is_some_and(|rules| !rules.trim().is_empty());
            let is_page = |rule: &&TemplateRule| rule.page.is_some();
            let (kind, name) = if let Some(path) = self.pages.get(&item.id) {
                ("page", path.to_string())
            } else if self.items.contains_key(&item.id) {
                ("shared item", item.path.clone())
            } else if let Some(Some(stored)) = self.media.get(&item.id) {
                ("file", format!("{} at {}", item.path, stored.path))
            } else if self.used.contains(&item.id)
                && item.has_version
                && !item.has_blob()
                && !self.templates.get(&item.template).is_some_and(is_page)
            {
                ("content of a component", item.path.clone())
            } else {
                continue;
            };
            let (what, line) = match access::readers(self.export, item) {
                Readers::Everyone => continue,
                Readers::SignedIn => ("only for visitors who signed in", name),
                Readers::Named(accounts) => (
                    "with rules for certain roles or users",
                    format!("{name}: {}", accounts.join(", ")),
                ),
            };
            let lines = self.report.restricted.entry(format!("{kind} {what}"));
            lines.or_default().push(line);
        }
    }

    /// Names every item with content of its own that nothing took.
    /// Other sites in the same export would bury the ones that matter, so those are counted.
    fn report_unused(&mut self, items: &[&'a Item]) {
        let root = self.mapping.root.trim_end_matches('/');
        let site = root.rsplit_once('/').map_or(root, |(site, _)| site);
        for item in items {
            if item.has_blob() && !self.used.contains(&item.id) {
                let library = "/sitecore/media library".to_owned();
                *self.report.outside.entry(library).or_default() += 1;
                continue;
            }
            if self.used.contains(&item.id)
                || !is_within(&item.path, "/sitecore/content")
                || self
                    .templates
                    .get(&item.template)
                    .is_some_and(|rule| rule.skip)
                || self.export.filled(item).next().is_none()
            {
                continue;
            }
            if !is_within(&item.path, site) {
                let shared = item.path.split('/').zip(site.split('/'));
                let shared = shared
                    .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
                    .count();
                let branch: Vec<&str> = item.path.split('/').take(shared + 1).collect();
                *self.report.outside.entry(branch.join("/")).or_default() += 1;
                continue;
            }
            let what = format!("item of template {}", self.template_name(item));
            self.lose(what, item.path.clone());
        }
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

/// The item a mapping key names, by ID or by name.
fn find_named(
    items: &[&Item],
    key: &str,
    what: &str,
    is_kind: impl Fn(&Item) -> bool,
) -> Result<Uuid, Error> {
    if let Some(id) = parse_id(key) {
        return Ok(id);
    }
    let named = |item: &&&Item| item.name().eq_ignore_ascii_case(key) && is_kind(item);
    let found: Vec<&&Item> = items.iter().filter(named).collect();
    match found[..] {
        [one] => Ok(one.id),
        [] => Err(Error(format!(
            "mapping: the export has no {what} named {key}; write its ID instead"
        ))),
        _ => Err(Error(format!(
            "mapping: {what} {key} could be any of these; write the ID instead:\n  {}",
            found
                .iter()
                .map(|item| format!("{} {}", item.id, item.path))
                .collect::<Vec<_>>()
                .join("\n  ")
        ))),
    }
}

fn data_source_by_name<'a>(export: &'a Export, path: &str) -> Option<&'a Item> {
    let path = path.trim();
    if path.is_empty() || !path.starts_with('/') {
        return None;
    }
    export
        .at_path(path)
        .or_else(|| export.at_path(&format!("/sitecore/content{path}")))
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

/// Pages keep their Sitecore ID, apart from the start page: a new CMS has a page at `/`
/// that can be edited but not moved, so the start page becomes that one.
fn page_id(id: Uuid, path: &SitePath) -> String {
    if *path == SitePath::root() {
        "home".into()
    } else {
        id.to_string()
    }
}

fn library_path(path: &str) -> Option<&str> {
    let prefix = "/sitecore/media library/";
    is_within(path, prefix.trim_end_matches('/')).then(|| path.get(prefix.len()..))?
}

/// The path for a page that was at `old`, a path of item names below the start item.
fn new_path(old: &str, id: Uuid) -> SitePath {
    let mut segments = Vec::new();
    for name in old.split('/').filter(|name| !name.is_empty()) {
        let segment = ids::path_segment(name);
        segments.push(if segment.is_empty() {
            id.to_string()[..8].to_owned()
        } else {
            segment
        });
    }
    let parse = |segments: &[String]| SitePath::parse(&format!("/{}", segments.join("/")));
    parse(&segments).unwrap_or_else(|| {
        // The first segment is one the server needs, such as `media`.
        if let Some(first) = segments.first_mut() {
            first.push_str("-page");
        }
        parse(&segments)
            .unwrap_or_else(|| SitePath::parse(&format!("/{id}")).unwrap_or_else(SitePath::root))
    })
}

/// Makes addresses that Sitecore answers alike equal: case, spaces, hyphens, extension
/// and percent-encoding do not count.
fn fold(path: &str) -> String {
    let path = path.trim_matches('/');
    let path = match path.rsplit_once('.') {
        Some((path, "aspx" | "html")) => path,
        _ => path,
    };
    let decoded = url::form_urlencoded::parse(path.replace('+', "%2B").as_bytes())
        .next()
        .map_or_else(String::new, |(key, value)| match value.is_empty() {
            true => key.into_owned(),
            false => format!("{key}={value}"),
        });
    decoded.to_lowercase().replace([' ', '_'], "-")
}

/// Percent-encodes what an address may not hold. What is encoded already stays.
fn encode(address: &str) -> String {
    let mut result = String::with_capacity(address.len());
    for c in address.chars() {
        if c.is_ascii_graphic()
            && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')
        {
            result.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                result.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    result
}

fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(100) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// The calendar date and time of day in `zone` for a Sitecore date such as
/// `20261223T230000Z`. Older values have no `Z` and are local already.
fn local_date(value: &str, zone: TimeZone) -> Option<(String, String)> {
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = value.get(range)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let (year, month, day) = (number(0..4)?, number(4..6)?, number(6..8)?);
    let (hour, minute) = match value.get(8..9) {
        None => (0, 0),
        Some("T") => (number(9..11)?, number(11..13)?),
        Some(_) => return None,
    };
    let mut minutes = days_from_civil(year, month, day) * 1440 + hour * 60 + minute;
    if value.ends_with(['Z', 'z']) && zone == TimeZone::CentralEurope {
        // Summer time runs from 01:00 UTC on the last Sunday of March to that of October.
        let last_sunday = |month| {
            let last = days_from_civil(year, month, 31);
            (last - (last + 4).rem_euclid(7)) * 1440 + 60
        };
        let summer = (last_sunday(3)..last_sunday(10)).contains(&minutes);
        minutes += if summer { 120 } else { 60 };
    }
    let (days, time) = (minutes.div_euclid(1440), minutes.rem_euclid(1440));
    let (year, month, day) = civil_from_days(days);
    let date = format!("{year:04}-{month:02}-{day:02}");
    let valid = crate::definitions::is_date(&date) && year > 1;
    // A day that does not exist, such as 20260231, would come back as another one.
    let exists = civil_from_days(days_from_civil(number(0..4)?, number(4..6)?, number(6..8)?))
        == (number(0..4)?, number(4..6)?, number(6..8)?);
    (valid && exists).then(|| (date, format!("{:02}:{:02}", time / 60, time % 60)))
}

/// Days since 1970-01-01, by Howard Hinnant's algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    (year + era * 400 + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_calendar_of_the_time_zone() {
        for (value, utc, copenhagen) in [
            ("20261223T230000Z", "2026-12-23 23:00", "2026-12-24 00:00"),
            ("20260630T220000Z", "2026-06-30 22:00", "2026-07-01 00:00"),
            // The hours around the changes of 2026-03-29 and 2026-10-25.
            ("20260329T005900Z", "2026-03-29 00:59", "2026-03-29 01:59"),
            ("20260329T010000Z", "2026-03-29 01:00", "2026-03-29 03:00"),
            ("20261025T005900Z", "2026-10-25 00:59", "2026-10-25 02:59"),
            ("20261025T010000Z", "2026-10-25 01:00", "2026-10-25 02:00"),
            ("20241231T233000Z", "2024-12-31 23:30", "2025-01-01 00:30"),
            ("20240229T120000", "2024-02-29 12:00", "2024-02-29 12:00"),
            ("20260704", "2026-07-04 00:00", "2026-07-04 00:00"),
        ] {
            for (zone, expected) in [(TimeZone::Utc, utc), (TimeZone::CentralEurope, copenhagen)] {
                let (date, time) = local_date(value, zone).unwrap();
                assert_eq!(format!("{date} {time}"), expected, "{value}");
            }
        }
        for bad in [
            "",
            "tomorrow",
            "20260231T000000Z",
            "2026-07-04",
            "00010101T000000Z",
        ] {
            assert!(local_date(bad, TimeZone::CentralEurope).is_none(), "{bad}");
        }
    }

    #[test]
    fn pages_that_share_an_address_each_get_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let export = dir.path().join("export");
        std::fs::create_dir(&export).unwrap();
        let id = Uuid::from_u128;
        let long = |length: usize| {
            let start = format!("/{}", "a".repeat(1000));
            format!("{start}/{}", "b".repeat(length - start.len() - 1))
        };
        let shared = [
            "".to_owned(),
            "/Nyt".into(),
            long(2045),
            long(2047),
            long(2048),
        ];
        // The third page of each address has the ID that the second one falls back to as
        // its name, so the fallback can be taken too.
        for n in 0..shared.len() * 3 {
            let below = match n % 3 {
                2 if n < 3 => format!("/{}", id(2)),
                _ => shared[n / 3].clone(),
            };
            let own = id(n as u128 + 1);
            let text = format!(
                "ID: \"{own}\"\nParent: \"{own}\"\nTemplate: \"{}\"\nPath: /sitecore/content/Home{below}\nLanguages:\n- Language: da\n  Versions:\n  - Version: 1\n",
                id(99)
            );
            std::fs::write(export.join(format!("{n:02}.yml")), text).unwrap();
        }
        let mapping = format!(
            "language: da\nroot: /sitecore/content/Home\ntemplates: {{\"{}\": {{page: a}}}}",
            id(99)
        );
        let file = dir.path().join("p.zip");
        let report = convert(&export, &mapping, &file).unwrap();
        assert_eq!(report.pages, 15);
        let archive = std::fs::File::open(&file).unwrap();
        let mut archive = zip::ZipArchive::new(archive).unwrap();
        let mut slugs = HashSet::new();
        for index in 0..archive.len() {
            let mut text = String::new();
            let mut entry = archive.by_index(index).unwrap();
            std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
            let slug = text.lines().find_map(|line| line.strip_prefix("  slug: "));
            slugs.extend(slug.map(str::to_owned));
        }
        assert_eq!(slugs.len(), 15);
        for path in ["/", "/nyt", "/nyt-2", "/nyt-3"] {
            assert!(slugs.contains(path), "{path}");
        }
        assert!(slugs.contains(&format!("/{}", id(2))));
    }

    #[test]
    fn paths_and_addresses() {
        let id = Uuid::nil();
        for (old, new) in [
            ("", "/"),
            ("/Nyheder/Løn og Å", "/nyheder/loen-og-aa"),
            ("/a_b/C-d, e!", "/a_b/c-d-e"),
            ("/Media/x", "/media-page/x"),
            ("/東京", "/00000000"),
        ] {
            assert_eq!(new_path(old, id), new, "{old}");
        }
        assert_eq!(fold("/Nyheder/L%C3%B8n og.aspx"), fold("nyheder/løn-og/"));
        assert_eq!(encode("/løn og?a=1#b%20"), "/l%C3%B8n%20og?a=1#b%20");
        assert!(is_within(
            "/sitecore/Content/home/a",
            "/sitecore/content/Home"
        ));
        assert!(!is_within(
            "/sitecore/content/homes",
            "/sitecore/content/home"
        ));
    }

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
