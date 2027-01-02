//! Turns items exported from Sitecore into a content package for `baddiecore import`.
//! `map` proposes a mapping from what the export holds, a developer edits it, and `convert`
//! applies it. The package keeps Sitecore's IDs, so converting a newer export and importing
//! it again updates the same pages.
//!
//! Nothing is left out silently: whatever has no place in the package is in the report.

mod access;
mod components;
mod definitions;
mod export;
mod layout;
mod library;
mod links;
mod mapping;
mod paths;
mod propose;
mod report;
mod values;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{BufWriter, Seek, Write},
    path::Path,
};

use uuid::Uuid;
use zip::ZipWriter;

use crate::{
    Audience, ItemTypeId, Page, PageId, SitePath, html,
    media::{MediaDraft, MediaId},
    package,
    serialization::{Error, format},
};
use access::Readers;
use definitions::Definition;
use export::{Export, Item, parse_id};
use library::{Stored, library_path};
use mapping::{Mapping, RenderingRule, TemplateRule};
use paths::{fold, is_within, new_path, page_id};
pub use report::Report;
use report::Severity;

/// Proposes a mapping for the export in `directory`, as the text of a mapping file.
pub fn map(directory: &Path, language: &str, root: Option<&str>) -> Result<String, Error> {
    propose::propose(&Export::read(directory, language)?, language, root)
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
        let files = format::media_files(&drafts)?;
        package::write(&mut self.zip, &files).map_err(|e| Error(e.1))?;
        self.zip
            .finish()
            .map_err(|e| Error(format!("write package: {e}")))?;
        Ok(self.report)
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
        let file = format::converted_page_file(&page)?;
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
        let file = format::item_file(&item)?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
