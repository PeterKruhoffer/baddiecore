//! The export format: one YAML file per page, shared item, definition or media file, named
//! after its ID. Git exports, packages and the Sitecore import all write it.
use std::{collections::HashSet, path::Path};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use super::{Error, nesting};
use crate::{
    Audience, Component, ComponentType, ComponentTypeId, Fields, Item, ItemId, ItemType,
    ItemTypeId, Page, PageId, SitePath, Template, TemplateId,
    audience::ShownTo,
    db::{StoredData, json},
    ids::is_safe_id,
    media::{LibraryItem, MediaDraft},
    seo::Seo,
};

/// Version 2 renamed blocks to components, and components to component types.
const SCHEMA_VERSION: u32 = 2;
pub(crate) const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct File<T> {
    schema_version: u32,
    pub(super) kind: String,
    data: T,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct PageDraft {
    pub(super) id: PageId,
    title: String,
    pub(super) slug: SitePath,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<SitePath>,
    template_id: TemplateId,
    pub(super) components: Vec<ComponentDraft>,
    #[serde(default, skip_serializing_if = "Seo::is_empty")]
    seo: Seo,
    #[serde(default, skip_serializing_if = "Fields::is_empty")]
    fields: Fields,
    /// Always exported. Missing in packages from before audiences and in hand-written ones,
    /// where it means "leave it as it is"; see `merge`.
    // YAML would otherwise write groups with a tag instead of as in JSON.
    #[serde(
        with = "serde_yaml_ng::with::singleton_map_recursive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) audience: Option<Audience>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct ComponentDraft {
    pub(super) id: String,
    type_id: ComponentTypeId,
    region: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    fields: Fields,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
    /// Always exported, as null for everyone. Missing in packages from before component versions
    /// and in hand-written ones, where it means "leave it as it is"; see `settle_audiences`.
    #[serde(with = "said", default, skip_serializing_if = "Option::is_none")]
    pub(super) shown_to: Option<Option<ShownTo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) version_of: Option<String>,
}

/// A value that is null when it is there, so that a missing one differs.
mod said {
    use serde::{Deserializer, Serializer};
    // YAML would otherwise write groups with a tag instead of as in JSON.
    use serde_yaml_ng::with::singleton_map_recursive as plain;

    use super::ShownTo;

    pub(super) fn serialize<S: Serializer>(
        value: &Option<Option<ShownTo>>,
        output: S,
    ) -> Result<S::Ok, S::Error> {
        plain::serialize(&value.as_ref().and_then(Option::as_ref), output)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<Option<ShownTo>>, D::Error> {
        plain::deserialize(input).map(Some)
    }
}

impl From<&Page> for PageDraft {
    fn from(page: &Page) -> Self {
        Self {
            id: page.id.clone(),
            title: page.title.clone(),
            slug: page.slug.clone(),
            aliases: page.aliases.clone(),
            template_id: page.template_id.clone(),
            components: page
                .components
                .iter()
                .map(|b| ComponentDraft {
                    id: b.id.clone(),
                    type_id: b.type_id.clone(),
                    region: b.region.clone(),
                    parent: b.parent.clone(),
                    fields: b.fields.clone(),
                    hidden: b.hidden,
                    shown_to: Some(b.shown_to.clone()),
                    version_of: b.version_of.clone(),
                })
                .collect(),
            seo: page.seo.clone(),
            fields: page.fields.clone(),
            audience: Some(page.audience.clone()),
        }
    }
}

impl PageDraft {
    pub(super) fn page(
        self,
        audience: Audience,
        revision: i64,
        published_revision: Option<i64>,
    ) -> Page {
        Page {
            id: self.id,
            title: self.title,
            slug: self.slug,
            aliases: self.aliases,
            template_id: self.template_id,
            components: self
                .components
                .into_iter()
                .map(|b| Component {
                    id: b.id,
                    type_id: b.type_id,
                    region: b.region,
                    parent: b.parent,
                    fields: b.fields,
                    hidden: b.hidden,
                    shown_to: b.shown_to.flatten(),
                    version_of: b.version_of,
                })
                .collect(),
            seo: self.seo,
            fields: self.fields,
            audience,
            revision,
            published_revision,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemDraft {
    pub(super) id: ItemId,
    type_id: ItemTypeId,
    name: String,
    #[serde(default, skip_serializing_if = "Fields::is_empty")]
    fields: Fields,
}

impl From<&Item> for ItemDraft {
    fn from(item: &Item) -> Self {
        Self {
            id: item.id.clone(),
            type_id: item.type_id.clone(),
            name: item.name.clone(),
            fields: item.fields.clone(),
        }
    }
}

impl ItemDraft {
    pub(super) fn item(self, revision: i64, published_revision: Option<i64>) -> Item {
        Item {
            id: self.id,
            type_id: self.type_id,
            name: self.name,
            fields: self.fields,
            revision,
            published_revision,
        }
    }
}

pub(super) fn yaml<T: Serialize>(kind: &str, data: T) -> Result<Vec<u8>, Error> {
    serde_yaml_ng::to_string(&File {
        schema_version: SCHEMA_VERSION,
        kind: kind.into(),
        data,
    })
    .map(|s| s.into_bytes())
    .map_err(|e| Error(format!("could not serialize YAML: {e}")))
}

fn file_name(id: &str) -> String {
    if is_safe_id(id) {
        format!("{id}.yaml")
    } else {
        format!("id.{:x}.yaml", Sha256::digest(id.as_bytes()))
    }
}

/// One exported item: its group directory, id and YAML bytes.
pub(crate) type ExportFile<'a> = (&'static str, &'a str, Vec<u8>);

/// Encode items in the export layout, sorted by group and id. Shared by `pull` and packages.
pub(crate) fn export_files(data: &StoredData) -> Result<Vec<ExportFile<'_>>, Error> {
    let mut files = Vec::new();
    for item in &data.item_types {
        files.push(("item-types", item.id.as_str(), yaml("item_type", item)?));
    }
    for item in &data.items {
        files.push(item_file(item)?);
    }
    for item in &data.component_types {
        files.push((
            "component-types",
            item.id.as_str(),
            yaml("component_type", item)?,
        ));
    }
    for item in &data.templates {
        files.push(("templates", item.id.as_str(), yaml("template", item)?));
    }
    for item in &data.pages {
        files.push(page_file(item)?);
    }
    files.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    Ok(files)
}

/// The metadata of media files, as export files.
pub(crate) fn media_files(drafts: &[MediaDraft]) -> Result<Vec<ExportFile<'_>>, Error> {
    drafts
        .iter()
        .map(|draft| Ok(("media", draft.id.as_str(), yaml("media", draft)?)))
        .collect()
}

pub(crate) fn page_file(page: &Page) -> Result<ExportFile<'_>, Error> {
    let data = yaml("page", PageDraft::from(page))?;
    Ok(("pages", page.id.as_str(), data))
}

/// The file of a page that comes from another CMS. It says nothing about who sees a component,
/// so importing it again leaves what editors chose here.
pub(crate) fn converted_page_file(page: &Page) -> Result<ExportFile<'_>, Error> {
    let mut draft = PageDraft::from(page);
    for component in &mut draft.components {
        component.shown_to = None;
    }
    Ok(("pages", page.id.as_str(), yaml("page", draft)?))
}

pub(crate) fn item_file(item: &Item) -> Result<ExportFile<'_>, Error> {
    let data = yaml("item", ItemDraft::from(item))?;
    Ok(("items", item.id.as_str(), data))
}

/// The path of an exported item relative to the export root.
pub(crate) fn export_path(group: &str, id: &str) -> String {
    format!("{group}/{}", file_name(id))
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Parse an export file and re-encode it, so formatting-only edits are not changes.
pub(super) fn canonical(path: &str, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let (group, name) = path.split_once('/').unwrap_or_default();
    match group {
        "component-types" => yaml(
            "component_type",
            parse_item::<ComponentType>(path, name, bytes, "component_type")?,
        ),
        "item-types" => yaml(
            "item_type",
            parse_item::<ItemType>(path, name, bytes, "item_type")?,
        ),
        "templates" => yaml(
            "template",
            parse_item::<Template>(path, name, bytes, "template")?,
        ),
        _ => Err(Error(format!("unexpected file: {path}"))),
    }
}

pub(super) fn is_canonical_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some(stem) = name.strip_suffix(".yaml") else {
        return false;
    };
    is_safe_id(stem)
        || stem.strip_prefix("id.").is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// Parsed export items, ready to merge.
pub(crate) struct Items {
    pub(super) item_types: Vec<ItemType>,
    pub(super) component_types: Vec<ComponentType>,
    pub(super) templates: Vec<Template>,
    /// Drafts of shared items.
    pub(super) shared: Vec<ItemDraft>,
    pub(super) drafts: Vec<PageDraft>,
    /// Media metadata, which only file imports take. `merge` leaves it to them.
    pub(crate) media: Vec<MediaDraft>,
    /// Definitions to delete, by group and id.
    pub(super) deleted: Vec<(&'static str, String)>,
    /// Export paths added so far.
    pub(super) seen: HashSet<String>,
}

/// What one export path holds, for comparing a package with the database.
pub(crate) struct Entry {
    pub(crate) path: String,
    /// What people call it, such as `page /news`.
    pub(crate) label: String,
    pub(crate) hash: String,
}

impl Items {
    pub(crate) fn new() -> Self {
        Self {
            item_types: Vec::new(),
            component_types: Vec::new(),
            templates: Vec::new(),
            shared: Vec::new(),
            drafts: Vec::new(),
            media: Vec::new(),
            deleted: Vec::new(),
            seen: HashSet::new(),
        }
    }

    /// What the database holds.
    pub(crate) fn stored(data: StoredData, library: Vec<LibraryItem>) -> Self {
        Self {
            item_types: data.item_types,
            component_types: data.component_types,
            templates: data.templates,
            shared: data.items.iter().map(ItemDraft::from).collect(),
            drafts: data.pages.iter().map(PageDraft::from).collect(),
            media: library.iter().map(MediaDraft::from).collect(),
            ..Self::new()
        }
    }

    pub(crate) fn entries(&self) -> crate::Result<Vec<Entry>> {
        fn entry(
            group: &str,
            id: &str,
            label: String,
            data: &impl Serialize,
        ) -> crate::Result<Entry> {
            Ok(Entry {
                path: export_path(group, id),
                label,
                hash: digest(json(data)?.as_bytes()),
            })
        }
        let mut entries = Vec::new();
        for item in &self.item_types {
            let label = format!("item type {}", item.name);
            entries.push(entry("item-types", item.id(), label, item)?);
        }
        for item in &self.component_types {
            let label = format!("component type {}", item.name);
            entries.push(entry("component-types", item.id(), label, item)?);
        }
        for item in &self.templates {
            let label = format!("template {}", item.name);
            entries.push(entry("templates", item.id(), label, item)?);
        }
        for item in &self.media {
            let label = format!("media {}", item.filename);
            // As for pages below.
            let item = MediaDraft {
                audience: item.audience.clone().filter(|a| !a.is_public()),
                ..item.clone()
            };
            entries.push(entry("media", item.id(), label, &item)?);
        }
        for item in &self.shared {
            let label = format!("item {}", item.name);
            entries.push(entry("items", item.id(), label, item)?);
        }
        for page in &self.drafts {
            let label = format!("page {}", page.slug);
            // Without the usual audience, a page still has the hash that a server from before
            // audiences stored for it. The same goes for components that everyone sees.
            let mut components = page.components.clone();
            for component in &mut components {
                component.shown_to = component.shown_to.take().filter(Option::is_some);
            }
            let page = PageDraft {
                components,
                audience: page
                    .audience
                    .clone()
                    .filter(|audience| !audience.is_public()),
                ..page.clone()
            };
            entries.push(entry("pages", page.id(), label, &page)?);
        }
        Ok(entries)
    }

    /// Drops everything whose export path `keep` refuses.
    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        let keep = |group: &str, id: &str| keep(&export_path(group, id));
        self.item_types.retain(|x| keep("item-types", x.id()));
        self.component_types
            .retain(|x| keep("component-types", x.id()));
        self.templates.retain(|x| keep("templates", x.id()));
        self.media.retain(|x| keep("media", x.id()));
        self.shared.retain(|x| keep("items", x.id()));
        self.drafts.retain(|x| keep("pages", x.id()));
    }

    /// Every path and alias, with the ID of its page.
    pub(crate) fn page_paths(&self) -> impl Iterator<Item = (&str, &SitePath)> {
        self.drafts.iter().flat_map(|page| {
            std::iter::once(&page.slug)
                .chain(&page.aliases)
                .map(|path| (page.id(), path))
        })
    }
    /// Parse one file of the export layout, given as `group/filename`.
    pub(crate) fn add(&mut self, path: &str, bytes: &[u8]) -> Result<(), Error> {
        let (group, name) = path
            .split_once('/')
            .filter(|(_, name)| is_canonical_filename(Path::new(name)))
            .ok_or_else(|| Error(format!("unexpected file: {path}")))?;
        if !self.seen.insert(path.to_owned()) {
            return Err(Error(format!("duplicate file: {path}")));
        }
        match group {
            "component-types" => {
                self.component_types
                    .push(parse_item(path, name, bytes, "component_type")?);
            }
            "templates" => self
                .templates
                .push(parse_item(path, name, bytes, "template")?),
            "item-types" => self
                .item_types
                .push(parse_item(path, name, bytes, "item_type")?),
            "items" => self.shared.push(parse_item(path, name, bytes, "item")?),
            "pages" => self.drafts.push(parse_item(path, name, bytes, "page")?),
            "media" => self.media.push(parse_item(path, name, bytes, "media")?),
            _ => {
                check_version(path, bytes)?;
                return Err(Error(format!("unexpected file: {path}")));
            }
        }
        Ok(())
    }
    pub(crate) fn pages(&self) -> usize {
        self.drafts.len()
    }
}

/// Rejects a file of another format by its version, before its other keys look wrong. Every
/// file passes here first, so this also rejects one that takes too long to read in full.
pub(super) fn check_version(label: &str, bytes: &[u8]) -> Result<(), Error> {
    #[derive(Deserialize)]
    struct Version {
        schema_version: u32,
    }
    if nesting::is_too_deep(bytes) {
        return Err(Error(format!("nested too deeply: {label}")));
    }
    match serde_yaml_ng::from_slice(bytes) {
        Ok(Version { schema_version }) if schema_version != SCHEMA_VERSION => Err(Error(format!(
            "{label} uses export format {schema_version}, but this version reads format {SCHEMA_VERSION}; pull or download it again from an installation on this version"
        ))),
        _ => Ok(()),
    }
}

/// Whether `kept` has everything the file wrote. It may have more: optional keys the file left out.
fn holds(kept: &serde_yaml_ng::Value, written: &serde_yaml_ng::Value) -> bool {
    use serde_yaml_ng::Value::{Mapping, Sequence};
    match (kept, written) {
        (Mapping(kept), Mapping(written)) => written
            .iter()
            .all(|(key, value)| kept.get(key).is_some_and(|kept| holds(kept, value))),
        (Sequence(kept), Sequence(written)) => {
            kept.len() == written.len() && kept.iter().zip(written).all(|(k, w)| holds(k, w))
        }
        _ => kept == written,
    }
}

/// Parse one export file. `label` names it in errors; `name` is its filename, which must match the id.
fn parse_item<T: DeserializeOwned + Serialize + HasId>(
    label: &str,
    name: &str,
    bytes: &[u8],
    kind: &str,
) -> Result<T, Error> {
    check_version(label, bytes)?;
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_slice(bytes)
        .map_err(|e| Error(format!("malformed YAML: {label}: {e}")))?;
    let file: File<T> = serde_yaml_ng::from_value(value.clone())
        .map_err(|e| Error(format!("invalid file: {label}: {e}")))?;
    // Keep API models reusable while rejecting ignored or misspelled YAML keys,
    // including keys inside fields and regions.
    let kept =
        serde_yaml_ng::to_value(&file).map_err(|e| Error(format!("invalid file: {label}: {e}")))?;
    if !holds(&kept, &value) {
        return Err(Error(format!("unknown fields or invalid types: {label}")));
    }
    if file.kind != kind {
        return Err(Error(format!("wrong kind: {label}")));
    }
    if name != file_name(file.data.id()) {
        return Err(Error(format!("filename does not match id: {label}")));
    }
    Ok(file.data)
}

trait HasId {
    fn id(&self) -> &str;
}
impl HasId for ComponentType {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for Template {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for ItemType {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for ItemDraft {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for MediaDraft {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}
impl HasId for PageDraft {
    fn id(&self) -> &str {
        self.id.as_str()
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs};

    use super::*;

    #[test]
    fn filenames_are_stable_and_safe() {
        assert_eq!(file_name("homepage"), "homepage.yaml");
        assert_eq!(file_name("../ café").len(), 72);
        assert!(!file_name("../ café").contains('/'));
        assert_ne!(file_name("a/b"), file_name("a_b"));
        assert!(file_name(&"é".repeat(255)).len() < 255);
    }

    #[test]
    fn canonical_filename_shape_is_exact() {
        let hashed = file_name("not/a/direct/id");
        assert!(is_canonical_filename(Path::new("home.yaml")));
        assert!(is_canonical_filename(Path::new(&hashed)));
        assert!(!is_canonical_filename(Path::new("notes.txt")));
        assert!(!is_canonical_filename(Path::new("not canonical.yaml")));
        assert!(!is_canonical_filename(Path::new(
            "id.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.yaml"
        )));
    }

    #[test]
    fn deterministic_page_yaml() {
        let draft = PageDraft {
            id: "p".parse().unwrap(),
            title: "T".into(),
            slug: "/".parse().unwrap(),
            aliases: vec!["/welcome".parse().unwrap()],
            template_id: "t".parse().unwrap(),
            components: vec![ComponentDraft {
                id: "b".into(),
                type_id: "c".parse().unwrap(),
                region: "r".into(),
                parent: None,
                fields: BTreeMap::from([("z".into(), "1".into()), ("a".into(), "2".into())]),
                hidden: false,
                shown_to: Some(None),
                version_of: None,
            }],
            seo: Seo::default(),
            fields: BTreeMap::new(),
            audience: Some(Audience::Public),
        };
        let text = String::from_utf8(yaml("page", &draft).unwrap()).unwrap();
        assert!(text.find("a: '2'").unwrap() < text.find("z: '1'").unwrap());
        assert!(!text.contains("revision"));
        let parsed: File<PageDraft> = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(yaml("page", parsed.data).unwrap(), text.as_bytes());
    }
    #[test]
    fn rejects_unknown_yaml_fields() {
        let bad = b"schema_version: 2\nkind: page\ndata: {id: p, title: T, slug: /, template_id: t, components: [], extra: true}\n";
        assert!(serde_yaml_ng::from_slice::<File<PageDraft>>(bad).is_err());
    }

    #[test]
    fn rejects_unknown_nested_fields_wrong_filenames_and_versions() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("templates")).unwrap();
        let path = dir.path().join("templates/t.yaml");
        let good = "schema_version: 2\nkind: template\ndata:\n  id: t\n  name: T\n  description: ''\n  regions: [{name: main, allowed_component_types: [], max_components: 2}]\n";
        fs::write(&path, good).unwrap();
        assert!(canonical("templates/t.yaml", good.as_bytes()).is_ok());
        for bad in [
            good.replace("max_components: 2", "max_components: 2, typo: true"),
            good.replace("schema_version: 2", "schema_version: 7"),
            good.replace("id: t", "id: other"),
        ] {
            assert!(canonical("templates/t.yaml", bad.as_bytes()).is_err());
        }
    }
}
