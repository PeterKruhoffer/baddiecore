//! Reads items that Sitecore serialized as YAML: Sitecore Content Serialization
//! (`dotnet sitecore ser pull`), Unicorn, and the YAML format of Sitecore's own
//! serialization. All three write files as Rainbow does.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use uuid::{Uuid, uuid};

use crate::serialization::Error;

/// IDs that every Sitecore installation shares.
pub(super) const TEMPLATE: Uuid = uuid!("ab86861a-6030-46c5-b394-e8f99e8b87db");
const TEMPLATE_FIELD: Uuid = uuid!("455a3e98-a627-4b40-8035-e683a0331ac7");
pub(super) const ALIAS: Uuid = uuid!("54bcffb7-8f46-4948-ae74-da5b6b5afa86");
const FIELD_TYPE: Uuid = uuid!("ab162cc0-dc80-4abf-8871-998ee5d7ba32");
const FIELD_TITLE: Uuid = uuid!("19a69332-a23e-4e70-8d16-b2640cb24cc8");
const BASE_TEMPLATE: Uuid = uuid!("12c33f3f-86c5-43a5-aeb4-5598cec45116");
const STANDARD_VALUES: Uuid = uuid!("f7d48a55-2158-4f02-9356-756654404f73");
pub(super) const RENDERINGS: Uuid = uuid!("f1a1fe9e-a60c-4ddb-a3a0-bb5b29fe732e");
pub(super) const FINAL_RENDERINGS: Uuid = uuid!("04bf00db-f5fb-41f7-8ab7-22408372a981");
pub(super) const DISPLAY_NAME: Uuid = uuid!("b5e02ad9-d56f-4c41-a065-a133db87bdeb");
pub(super) const SORT_ORDER: Uuid = uuid!("ba3f86a2-4a1c-4d78-b63d-91c2779c1b5e");
pub(super) const NEVER_PUBLISH: Uuid = uuid!("9135200a-5626-4dd8-ab9d-d665b8c11748");
pub(super) const VALID_TO: Uuid = uuid!("4c346442-e859-4efd-89b2-44aedf467d21");
pub(super) const SECURITY: Uuid = uuid!("dec8d2d5-e3cf-48b6-a653-8e69e2716641");
const CREATED: Uuid = uuid!("25bed78c-4957-4165-998a-ca1b52f67497");
const UPDATED: Uuid = uuid!("d9cf14b1-fa16-4ba6-9288-e8a174d4d522");

/// The system fields, named `__…`, that a conversion can use.
const KEPT: [Uuid; 12] = [
    BASE_TEMPLATE,
    STANDARD_VALUES,
    RENDERINGS,
    FINAL_RENDERINGS,
    DISPLAY_NAME,
    SORT_ORDER,
    NEVER_PUBLISH,
    VALID_TO,
    SECURITY,
    CREATED,
    UPDATED,
    FIELD_TITLE,
];

pub(super) struct Item {
    pub(super) id: Uuid,
    parent: Uuid,
    pub(super) template: Uuid,
    pub(super) path: String,
    /// Whether the item has a version in the chosen language.
    pub(super) has_version: bool,
    /// Shared fields, then those of the language, then those of its latest version.
    fields: Vec<(Uuid, Box<str>)>,
    /// Index in `Export::files` of the file that holds the item's blob.
    blob: Option<usize>,
}

impl Item {
    pub(super) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub(super) fn has_blob(&self) -> bool {
        self.blob.is_some()
    }

    fn field(&self, id: Uuid) -> Option<&str> {
        let found = self.fields.iter().rev().find(|(field, _)| *field == id);
        found.map(|(_, value)| &**value)
    }
}

/// A field as its template defines it.
pub(super) struct FieldDefinition {
    pub(super) name: String,
    pub(super) title: Option<String>,
    pub(super) kind: String,
}

pub(super) struct Export {
    items: HashMap<Uuid, Item>,
    files: Vec<PathBuf>,
    /// Lowercase paths.
    paths: HashMap<String, Uuid>,
    children: HashMap<Uuid, Vec<Uuid>>,
    /// The names of fields, which files repeat beside each value.
    names: HashMap<Uuid, String>,
    /// Paths of items that more than one file holds. The last file counts.
    pub(super) repeated: Vec<String>,
}

impl Export {
    /// Reads every `.yml` and `.yaml` file below `directory`, keeping shared values and the
    /// latest version in `language`.
    pub(super) fn read(directory: &Path, language: &str) -> Result<Self, Error> {
        let mut export = Self {
            items: HashMap::new(),
            files: Vec::new(),
            paths: HashMap::new(),
            children: HashMap::new(),
            names: HashMap::new(),
            repeated: Vec::new(),
        };
        let mut files = Vec::new();
        find_files(directory, &mut files)?;
        files.sort();
        for file in files {
            let text = read_text(&file)?;
            let failed = |e: String| Error(format!("{}: {e}", file.display()));
            let Some(mut item) = parse_item(&text, language, &mut export.names).map_err(failed)?
            else {
                continue; // Roles, users and other files that hold no item.
            };
            if item.blob.is_some() {
                item.blob = Some(export.files.len());
                export.files.push(file);
            }
            if let Some(old) = export.items.insert(item.id, item) {
                export.repeated.push(old.path);
            }
        }
        if export.items.is_empty() {
            return Err(Error(format!(
                "{} holds no Sitecore items in YAML files",
                directory.display()
            )));
        }
        for item in export.items.values() {
            export.paths.insert(item.path.to_lowercase(), item.id);
            export
                .children
                .entry(item.parent)
                .or_default()
                .push(item.id);
        }
        let mut children = std::mem::take(&mut export.children);
        for ids in children.values_mut() {
            // Sitecore's default order. Items without a sort order count as 100.
            ids.sort_by_cached_key(|id| {
                let item = &export.items[id];
                let order = item.field(SORT_ORDER).and_then(|v| v.trim().parse().ok());
                (order.unwrap_or(100_i64), item.name().to_lowercase(), *id)
            });
        }
        export.children = children;
        Ok(export)
    }

    pub(super) fn get(&self, id: Uuid) -> Option<&Item> {
        self.items.get(&id)
    }

    /// Every item, by path.
    pub(super) fn sorted(&self) -> Vec<&Item> {
        let mut items: Vec<&Item> = self.items.values().collect();
        items.sort_by(|a, b| (&a.path, a.id).cmp(&(&b.path, b.id)));
        items
    }

    pub(super) fn at_path(&self, path: &str) -> Option<&Item> {
        let id = self.paths.get(&path.trim_end_matches('/').to_lowercase())?;
        self.get(*id)
    }

    /// In the order Sitecore shows them.
    pub(super) fn children(&self, id: Uuid) -> impl Iterator<Item = &Item> {
        let ids = self.children.get(&id).into_iter().flatten();
        ids.filter_map(|id| self.get(*id))
    }

    /// The value of a system field, from the item or its template's standard values.
    pub(super) fn system<'a>(&'a self, item: &'a Item, field: Uuid) -> Option<&'a str> {
        item.field(field)
            .or_else(|| self.standard(item.template, &|holder| holder.field(field)))
    }

    /// The value of the item itself for a system field.
    pub(super) fn own_system<'a>(&self, item: &'a Item, field: Uuid) -> Option<&'a str> {
        item.field(field)
    }

    /// The value that the template's standard values give a system field.
    pub(super) fn standard_system(&self, item: &Item, field: Uuid) -> Option<&str> {
        self.standard(item.template, &|holder| holder.field(field))
    }

    /// The value of the field called `name`, from the item or its template's standard values.
    pub(super) fn value<'a>(&'a self, item: &'a Item, name: &str) -> Option<&'a str> {
        self.own(item, name).or_else(|| {
            let value = self.standard(item.template, &|holder| self.own(holder, name))?;
            // Sitecore replaces this token when it creates an item.
            Some(if value.trim() == "$name" {
                item.name()
            } else {
                value
            })
        })
    }

    fn own<'a>(&self, item: &'a Item, name: &str) -> Option<&'a str> {
        let named = |id: &Uuid| {
            let known = self.names.get(id);
            known.is_some_and(|known| known.eq_ignore_ascii_case(name))
        };
        // Two base templates may each have a field of this name; one with a value counts.
        let mut found = None;
        for (id, value) in item.fields.iter().rev() {
            if named(id) {
                if !value.trim().is_empty() {
                    return Some(value);
                }
                found = Some(&**value);
            }
        }
        found
    }

    /// Names of the fields with a value in the item itself, without system fields.
    pub(super) fn filled<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = &'a str> {
        item.fields
            .iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(id, _)| self.names.get(id).map_or("", String::as_str))
            .filter(|name| !name.starts_with("__"))
    }

    fn standard<'a>(
        &'a self,
        template: Uuid,
        read: &dyn Fn(&'a Item) -> Option<&'a str>,
    ) -> Option<&'a str> {
        self.lineage(template).into_iter().find_map(|template| {
            let named = template.field(STANDARD_VALUES).and_then(parse_id);
            let holder = named.and_then(|id| self.get(id)).or_else(|| {
                self.children(template.id)
                    .find(|child| child.name().eq_ignore_ascii_case("__Standard Values"))
            })?;
            read(holder)
        })
    }

    /// The template and every template it inherits from, nearest first.
    fn lineage(&self, template: Uuid) -> Vec<&Item> {
        let mut found: Vec<&Item> = Vec::new();
        let mut seen = HashSet::new();
        let mut next = vec![template];
        while !next.is_empty() {
            let mut bases = Vec::new();
            for id in next {
                if let Some(item) = self.get(id).filter(|_| seen.insert(id)) {
                    bases.extend(item.field(BASE_TEMPLATE).into_iter().flat_map(parse_ids));
                    found.push(item);
                }
            }
            next = bases;
        }
        found
    }

    /// The fields of a template, inherited ones last. Empty when the export lacks it.
    pub(super) fn definitions(&self, template: Uuid) -> Vec<FieldDefinition> {
        let mut found: Vec<FieldDefinition> = Vec::new();
        for template in self.lineage(template) {
            for section in self.children(template.id) {
                for field in self.children(section.id) {
                    if field.template != TEMPLATE_FIELD
                        || field.name().starts_with("__")
                        || found.iter().any(|f| f.name == field.name())
                    {
                        continue;
                    }
                    found.push(FieldDefinition {
                        name: field.name().to_owned(),
                        title: field
                            .field(FIELD_TITLE)
                            .map(|title| title.trim().to_owned())
                            .filter(|title| !title.is_empty()),
                        kind: field
                            .field(FIELD_TYPE)
                            .unwrap_or_default()
                            .trim()
                            .to_owned(),
                    });
                }
            }
        }
        found
    }

    /// The bytes of a media item.
    pub(super) fn blob(&self, item: &Item) -> Result<Vec<u8>, Error> {
        let file = &self.files[item.blob.ok_or_else(|| Error("no file".into()))?];
        let text = read_text(file)?;
        let mut blob = None;
        let mut next = false;
        for entry in entries(&text) {
            match entry.key {
                "BlobID" => next = true,
                // The last one is the latest version's, when versions have files of their own.
                "Value" if std::mem::take(&mut next) => blob = Some(entry.value.text()),
                _ => {}
            }
        }
        let mut encoded = blob.unwrap_or_default().into_owned();
        encoded.retain(|c| !c.is_ascii_whitespace());
        STANDARD
            .decode(encoded)
            .map_err(|e| Error(format!("{}: unreadable file: {e}", file.display())))
    }
}

/// Reads one GUID as Sitecore writes it: with or without braces and hyphens.
pub(super) fn parse_id(value: &str) -> Option<Uuid> {
    Uuid::try_parse(value.trim()).ok()
}

/// The GUIDs in a list field, which are separated by bars, or by lines in YAML files.
pub(super) fn parse_ids(value: &str) -> Vec<Uuid> {
    value
        .split(['|', '\n', '\r'])
        .filter_map(parse_id)
        .collect()
}

fn find_files(directory: &Path, found: &mut Vec<PathBuf>) -> Result<(), Error> {
    let failed = |e: std::io::Error| Error(format!("read {}: {e}", directory.display()));
    for entry in fs::read_dir(directory).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let kind = entry.file_type().map_err(failed)?;
        let path = entry.path();
        if kind.is_dir() {
            find_files(&path, found)?;
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("yml") || e.eq_ignore_ascii_case("yaml"))
        {
            found.push(path);
        }
    }
    Ok(())
}

fn read_text(file: &Path) -> Result<String, Error> {
    fs::read_to_string(file).map_err(|e| Error(format!("read {}: {e}", file.display())))
}

fn parse_item(
    text: &str,
    language: &str,
    names: &mut HashMap<Uuid, String>,
) -> Result<Option<Item>, String> {
    #[derive(Clone, Copy, PartialEq)]
    enum Scope {
        Shared,
        Language,
        Version,
        /// Another language, or an older version.
        Other,
    }
    let (mut id, mut parent, mut template, mut path) = (None, None, None, None);
    let mut scope = Scope::Shared;
    let mut chosen = false;
    let mut latest = None;
    let mut blob = None;
    let (mut shared, mut unversioned, mut versioned) = (Vec::new(), Vec::new(), Vec::new());
    let mut field = None;
    let mut is_blob = false;
    for entry in entries(text) {
        if entry.indent == 0 && !entry.in_list {
            let value = || entry.value.text();
            match entry.key {
                "ID" => id = Some(guid(&value())?),
                "Parent" => parent = Some(guid(&value())?),
                "Template" => template = Some(guid(&value())?),
                "Path" => path = Some(value().into_owned()),
                _ => {}
            }
            if matches!(entry.key, "SharedFields" | "Languages") {
                field = None;
            }
            continue;
        }
        match entry.key {
            "Language" => {
                chosen = entry.value.text().eq_ignore_ascii_case(language);
                scope = if chosen {
                    Scope::Language
                } else {
                    Scope::Other
                };
            }
            "Version" => {
                let number: i64 = entry.value.text().trim().parse().unwrap_or(0);
                scope = Scope::Other;
                if chosen && latest.is_none_or(|latest| number > latest) {
                    latest = Some(number);
                    versioned.clear();
                    scope = Scope::Version;
                }
            }
            "ID" => {
                field = Some(guid(&entry.value.text())?);
                is_blob = false;
            }
            "Hint" => {
                if let Some(field) = field
                    && !names.contains_key(&field)
                {
                    names.insert(field, entry.value.text().into_owned());
                }
            }
            "BlobID" => is_blob = true,
            "Value" => {
                let Some(field) = field else { continue };
                if is_blob {
                    if scope != Scope::Other {
                        blob = Some(0);
                    }
                    continue;
                }
                let system = names.get(&field).is_some_and(|name| name.starts_with("__"));
                if system && !KEPT.contains(&field) {
                    continue;
                }
                let value = || (field, entry.value.text().into_owned().into_boxed_str());
                match scope {
                    Scope::Shared => shared.push(value()),
                    Scope::Language => unversioned.push(value()),
                    Scope::Version => versioned.push(value()),
                    Scope::Other => {}
                }
            }
            _ => {}
        }
    }
    let (Some(id), Some(parent), Some(template), Some(path)) = (id, parent, template, path) else {
        return Ok(None);
    };
    shared.append(&mut unversioned);
    shared.append(&mut versioned);
    shared.shrink_to_fit();
    Ok(Some(Item {
        id,
        parent,
        template,
        path: path.trim_end_matches('/').to_owned(),
        has_version: latest.is_some(),
        fields: shared,
        blob,
    }))
}

fn guid(value: &str) -> Result<Uuid, String> {
    parse_id(value).ok_or_else(|| format!("not a GUID: {value}"))
}

/// One `key: value` of a file.
struct Entry<'a> {
    /// Whether a `-` opens the entry.
    in_list: bool,
    indent: usize,
    key: &'a str,
    value: Raw<'a>,
}

/// A value as written, so that skipping an image costs no decoding.
enum Raw<'a> {
    Line(&'a str),
    /// The lines after a `|`, indentation included.
    Block(&'a str),
}

impl<'a> Raw<'a> {
    fn text(&self) -> Cow<'a, str> {
        match *self {
            Self::Line(line) => {
                let inside = |quote| {
                    line.strip_prefix(quote)
                        .and_then(|rest| rest.strip_suffix(quote))
                };
                if let Some(text) = inside('"') {
                    if text.contains('\\') {
                        return unescape(text).into();
                    }
                    return text.into();
                }
                match inside('\'') {
                    Some(text) => text.replace("''", "'").into(),
                    None => line.into(),
                }
            }
            Self::Block(block) => {
                let indent = block
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .map_or(0, spaces);
                let lines = block.lines().map(|line| line.get(indent..).unwrap_or(""));
                lines.collect::<Vec<_>>().join("\n").into()
            }
        }
    }
}

fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some('t') => result.push('\t'),
            Some(c @ ('"' | '\\' | '/')) => result.push(c),
            Some(c) => result.extend(['\\', c]),
            None => result.push('\\'),
        }
    }
    result
}

fn spaces(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Splits a file into its entries. Sitecore writes, and itself reads, only a small part of
/// YAML, and every value is text to it: a YAML parser would turn `007` into 7.
fn entries(text: &str) -> impl Iterator<Item = Entry<'_>> {
    let mut rest = text.trim_start_matches('\u{feff}');
    std::iter::from_fn(move || {
        loop {
            if rest.is_empty() {
                return None;
            }
            let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
            rest = after;
            let line = line.strip_suffix('\r').unwrap_or(line);
            let indent = spaces(line);
            let body = &line[indent..];
            let (in_list, body) = match body.strip_prefix("- ") {
                Some(body) => (true, body.trim_start_matches(' ')),
                None => (false, body),
            };
            if body.is_empty() || body.starts_with('#') || body == "---" {
                continue;
            }
            let Some((key, value)) = body.split_once(':') else {
                continue;
            };
            let value = value.strip_prefix(' ').unwrap_or(value);
            if !matches!(value.trim_end(), "|" | "|-" | "|+") {
                return Some(Entry {
                    in_list,
                    indent,
                    key,
                    value: Raw::Line(value),
                });
            }
            // The block holds every line indented deeper than its key.
            let key_indent = line.len() - body.len();
            let mut end = 0;
            let mut position = 0;
            for line in rest.split_inclusive('\n') {
                position += line.len();
                let blank = line.trim().is_empty();
                if !blank && spaces(line) <= key_indent {
                    break;
                }
                if !blank {
                    end = position;
                }
            }
            let block = &rest[..end];
            rest = &rest[end..];
            return Some(Entry {
                in_list,
                indent,
                key,
                value: Raw::Block(block),
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = "\u{feff}---\r
ID: \"110d559f-dea5-42ea-9c1c-8a5df7e70ef9\"\r
Parent: \"0de95ae4-41ab-4d01-9eb0-67441b7c2450\"\r
Template: \"76036f5e-cbce-46d1-af0a-4143f9b557aa\"\r
Path: /sitecore/content/Home: the start\r
DB: master\r
SharedFields:\r
- ID: \"40e50ed9-ba07-4702-992e-a912738d32dc\"\r
  Hint: Blob\r
  BlobID: \"25fdba8a-3e9f-465b-98f5-d5117b36965d\"\r
  Value: aGk=\r
- ID: \"11111111-0000-4000-8000-000000000001\"\r
  Hint: Number\r
  Value: 007.10\r
Languages:\r
- Language: da\r
  Fields:\r
  - ID: \"11111111-0000-4000-8000-000000000002\"\r
    Hint: Label\r
    Value: \"say \\\"hi\\\": now\"\r
  Versions:\r
  - Version: 10\r
    Fields:\r
    - ID: \"11111111-0000-4000-8000-000000000003\"\r
      Hint: Body\r
      Value: |\r
          <p>one</p>\r
\r
            two: 2\r
          - three\r
    - ID: \"11111111-0000-4000-8000-000000000004\"\r
      Hint: Empty\r
      Value: \r
  - Version: 9\r
    Fields:\r
    - ID: \"11111111-0000-4000-8000-000000000003\"\r
      Value: old\r
- Language: en\r
  Versions:\r
  - Version: 11\r
    Fields:\r
    - ID: \"11111111-0000-4000-8000-000000000003\"\r
      Hint: Body\r
      Value: English\r
";

    #[test]
    fn reads_the_latest_version_of_one_language_as_text() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("deep")).unwrap();
        fs::write(dir.path().join("deep/home.yml"), ITEM).unwrap();
        fs::write(dir.path().join("role.yml"), "---\nRole: |\n  x\\y\n").unwrap();
        let export = Export::read(dir.path(), "da").unwrap();
        let item = export.at_path("/sitecore/CONTENT/home: The Start").unwrap();
        let value = |name| export.value(item, name);
        assert_eq!(value("number"), Some("007.10"));
        assert_eq!(value("Label"), Some("say \"hi\": now"));
        assert_eq!(value("Body"), Some("<p>one</p>\n\n  two: 2\n- three"));
        assert_eq!(value("Empty"), Some(""));
        assert_eq!(value("Missing"), None);
        assert!(item.has_version);
        assert_eq!(export.blob(item).unwrap(), b"hi");
        let english = Export::read(dir.path(), "en").unwrap();
        let item = english.sorted()[0];
        assert_eq!(english.value(item, "Body"), Some("English"));
        let german = Export::read(dir.path(), "de").unwrap();
        assert!(!german.sorted()[0].has_version);
    }

    #[test]
    fn ids_and_lists_are_read_in_every_form() {
        let id = uuid!("110d559f-dea5-42ea-9c1c-8a5df7e70ef9");
        for text in [
            "{110D559F-DEA5-42EA-9C1C-8A5DF7E70EF9}",
            "110D559FDEA542EA9C1C8A5DF7E70EF9",
            " 110d559f-dea5-42ea-9c1c-8a5df7e70ef9 ",
        ] {
            assert_eq!(parse_id(text), Some(id), "{text}");
        }
        let two = "{110D559F-DEA5-42EA-9C1C-8A5DF7E70EF9}|{0DE95AE4-41AB-4D01-9EB0-67441B7C2450}";
        assert_eq!(parse_ids(two), parse_ids(&two.replace('|', "\r\n")));
        assert_eq!(parse_ids(two).len(), 2);
    }
}
