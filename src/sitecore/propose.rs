//! Proposes a mapping file from what an export holds, so that a developer edits a list of
//! real templates, renderings and fields instead of writing one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use uuid::Uuid;

use super::{
    data_source, data_source_by_name,
    export::{Export, Item, TEMPLATE, parse_id, parse_ids},
    is_within, layout,
    mapping::Kind,
};
use crate::{ids, serialization::Error};

/// How one rendering is used on the pages.
#[derive(Default)]
struct Use<'a> {
    count: usize,
    /// Data sources, with the pages that show them.
    sources: BTreeMap<Uuid, (&'a Item, BTreeSet<Uuid>)>,
    parameters: BTreeMap<String, Vec<String>>,
}

struct Proposal<'a> {
    export: &'a Export,
    by_template: HashMap<Uuid, Vec<&'a Item>>,
    pages: HashSet<Uuid>,
    /// Templates that fields and data sources point to, in the order they were met.
    items: Vec<Uuid>,
    page_templates: Vec<Uuid>,
}

pub(super) fn propose(
    export: &Export,
    language: &str,
    root: Option<&str>,
) -> Result<String, Error> {
    let content: Vec<&Item> = export
        .sorted()
        .into_iter()
        .filter(|item| is_within(&item.path, "/sitecore/content") && item.has_version)
        .collect();
    let mut layouts = Vec::new();
    for item in &content {
        // The report of a conversion names the pages whose layout cannot be read.
        let layout = layout::of_item(export, item).unwrap_or_default();
        if !layout.renderings.is_empty() {
            layouts.push((*item, layout.renderings));
        }
    }
    let depth = |path: &str| path.matches('/').count();
    let mut others = String::new();
    let root = match root {
        Some(root) => root.trim_end_matches('/').to_owned(),
        None => {
            let paths = || layouts.iter().map(|(item, _)| item.path.as_str());
            let top = paths().map(depth).min().ok_or_else(|| {
                Error(format!(
                    "found no page with components and a version in {language}; name the start page with --root, check --language, and export the templates too, since their standard values hold most layouts"
                ))
            })?;
            let mut starts: Vec<&str> = paths().filter(|path| depth(path) == top).collect();
            starts.sort_by_cached_key(|start| {
                std::cmp::Reverse(paths().filter(|path| is_within(path, start)).count())
            });
            for other in &starts[1..] {
                others.push_str(&format!("# Or, with --root: {}\n", quote(other)));
            }
            starts[0].to_owned()
        }
    };
    if export.at_path(&root).is_none() {
        return Err(Error(format!("the export does not hold {root}")));
    }
    layouts.retain(|(item, _)| is_within(&item.path, &root));
    let mut by_template: HashMap<Uuid, Vec<&Item>> = HashMap::new();
    for item in &content {
        by_template.entry(item.template).or_default().push(item);
    }
    let mut proposal = Proposal {
        export,
        by_template,
        pages: layouts.iter().map(|(item, _)| item.id).collect(),
        items: Vec::new(),
        page_templates: Vec::new(),
    };
    let mut uses: BTreeMap<Uuid, Use<'_>> = BTreeMap::new();
    for (page, renderings) in &layouts {
        if !proposal.page_templates.contains(&page.template) {
            proposal.page_templates.push(page.template);
        }
        for rendering in renderings {
            let Some(id) = rendering.id else { continue };
            let entry = uses.entry(id).or_default();
            entry.count += 1;
            if let Some(source) = data_source(export, page, &rendering.source) {
                let (_, pages) = entry
                    .sources
                    .entry(source.id)
                    .or_insert_with(|| (source, BTreeSet::new()));
                pages.insert(page.id);
            }
            for (name, value) in url::form_urlencoded::parse(rendering.parameters.as_bytes()) {
                if !value.trim().is_empty() {
                    let values = entry.parameters.entry(name.into_owned()).or_default();
                    values.push(value.into_owned());
                }
            }
        }
    }
    let templates = proposal.pages_text();
    let renderings = proposal.renderings_text(&uses);
    let items = proposal.items_text();
    let zone = if proposal.has_local_midnights() {
        "Europe/Copenhagen"
    } else {
        "UTC"
    };
    Ok(format!(
        "# Which Sitecore templates and renderings become what in Baddiecore. Proposed by\n\
         # `baddiecore sitecore map`; edit it, then run `baddiecore sitecore convert`.\n\
         # Write `{{skip: true}}` for a field, template or rendering to leave out.\n\
         language: {}\n\
         # The item that becomes /.\n\
         root: {}\n{others}\
         # Host names of the old site, so that links to them follow the pages.\n\
         hosts: []\n\
         # Dates are stored in UTC. UTC or Europe/Copenhagen, which fits all of central Europe.\n\
         time_zone: {zone}\n\n\
         templates:\n{templates}{items}\n\
         renderings:\n{renderings}",
        quote(language),
        quote(&root)
    ))
}

impl<'a> Proposal<'a> {
    fn name(&self, id: Uuid) -> (String, String) {
        let Some(item) = self.export.get(id) else {
            return (id.to_string(), id.to_string());
        };
        // A name that several share cannot be a key. The ID always can.
        let is_template = item.template == TEMPLATE;
        let is_unique = self
            .export
            .sorted()
            .iter()
            .filter(|other| {
                other.name().eq_ignore_ascii_case(item.name())
                    && if is_template {
                        other.template == TEMPLATE
                    } else {
                        is_within(&other.path, "/sitecore/layout")
                    }
            })
            .count()
            == 1;
        let key = if is_unique {
            item.name().to_owned()
        } else {
            id.to_string()
        };
        (key, item.name().to_owned())
    }

    fn pages_text(&mut self) -> String {
        let mut text = String::new();
        // The starter content of a new CMS has these IDs.
        let mut taken = HashSet::from(["homepage".to_owned()]);
        for template in self.page_templates.clone() {
            let items = self.by_template[&template].clone();
            let (key, name) = self.name(template);
            let count = items.iter().filter(|i| self.pages.contains(&i.id)).count();
            text.push_str(&format!("  # {count} pages\n  {}:\n", quote(&key)));
            let id = unique(&readable(&name, '-'), &mut taken, '-');
            text.push_str(&format!("    page: {}\n", quote(&id)));
            if key != name {
                text.push_str(&format!("    name: {}\n", quote(&name)));
            }
            let mut fields = self.collect_fields(&[template], &items);
            let mut take = |names: &[&str], kinds: &[Kind]| {
                let at = names.iter().find_map(|name| {
                    fields.iter().position(|(field, _, kind, _)| {
                        kinds.contains(kind)
                            && field
                                .replace([' ', '_', '-'], "")
                                .eq_ignore_ascii_case(name)
                    })
                })?;
                Some(fields.remove(at).0)
            };
            let words = [Kind::Text, Kind::Textarea];
            let title = [
                "title",
                "headline",
                "heading",
                "pagetitle",
                "titel",
                "overskrift",
            ];
            if let Some(title) = take(&title, &words) {
                text.push_str(&format!("    title: {}\n", quote(&title)));
            }
            let seo = [
                (
                    "title",
                    take(
                        &["metatitle", "seotitle", "browsertitle", "opengraphtitle"],
                        &words,
                    ),
                ),
                (
                    "description",
                    take(
                        &["metadescription", "seodescription", "opengraphdescription"],
                        &words,
                    ),
                ),
                (
                    "image",
                    take(
                        &[
                            "metaimage",
                            "seoimage",
                            "opengraphimage",
                            "opengraphimageurl",
                        ],
                        &[Kind::Media],
                    ),
                ),
            ];
            let found: Vec<String> = seo
                .into_iter()
                .filter_map(|(key, field)| Some(format!("{key}: {}", quote(&field?))))
                .collect();
            if !found.is_empty() {
                text.push_str(&format!("    seo: {{{}}}\n", found.join(", ")));
            }
            self.write_fields(&mut text, "    ", "fields", &fields, &mut HashSet::new());
        }
        text
    }

    fn renderings_text(&mut self, uses: &BTreeMap<Uuid, Use<'a>>) -> String {
        let mut text = String::new();
        let mut taken: HashSet<String> = ["hero", "text", "callout", "cards"]
            .map(str::to_owned)
            .into();
        let mut named: Vec<_> = uses
            .iter()
            .map(|(id, entry)| (self.name(*id), entry))
            .collect();
        named.sort_by(|a, b| a.0.1.cmp(&b.0.1));
        for ((key, name), entry) in named {
            text.push_str(&format!(
                "  # used {} times\n  {}:\n",
                entry.count,
                quote(&key)
            ));
            let id = unique(&readable(&name, '-'), &mut taken, '-');
            text.push_str(&format!("    component: {}\n", quote(&id)));
            if key != name {
                text.push_str(&format!("    name: {}\n", quote(&name)));
            }
            let mut names = HashSet::new();
            let sources: Vec<&Item> = entry.sources.values().map(|(item, _)| *item).collect();
            let templates: BTreeSet<Uuid> = sources.iter().map(|item| item.template).collect();
            let templates: Vec<Uuid> = templates.into_iter().collect();
            let are_pages = sources.iter().any(|item| self.pages.contains(&item.id));
            let is_shared = entry.sources.values().any(|(_, pages)| pages.len() > 1);
            if are_pages {
                text.push_str("    source: {name: content, kind: page}\n");
            } else if is_shared {
                text.push_str(
                    "    # Several pages show the same content, so it becomes shared items.\n",
                );
                text.push_str("    source: {name: content, kind: item}\n");
                for template in templates {
                    self.want_item(template);
                }
            } else {
                let fields = self.collect_fields(&templates, &sources);
                self.write_fields(&mut text, "    ", "fields", &fields, &mut names);
                let children: Vec<&Item> = sources
                    .iter()
                    .flat_map(|item| self.export.children(item.id))
                    .filter(|item| {
                        !self.pages.contains(&item.id) && self.export.filled(item).next().is_some()
                    })
                    .collect();
                if !children.is_empty() {
                    let of: BTreeSet<Uuid> = children.iter().map(|item| item.template).collect();
                    let of: Vec<Uuid> = of.into_iter().collect();
                    let mut fields = self.collect_fields(&of, &children);
                    fields.retain(|(_, _, kind, _)| *kind != Kind::Pages);
                    let group = unique("entries", &mut names, '_');
                    text.push_str("    # An entry for each item below the data source.\n");
                    text.push_str(&format!("    entries:\n      name: {group}\n"));
                    self.write_fields(&mut text, "      ", "fields", &fields, &mut HashSet::new());
                }
            }
            // Parameters that name items choose a style or a grid, not content. The placeholder
            // number has done its work once the components are nested.
            let (styles, parameters): (Vec<_>, Vec<_>) = entry
                .parameters
                .iter()
                .map(|(name, values)| {
                    let values: Vec<&str> = values.iter().map(String::as_str).collect();
                    (name.clone(), None, self.kind("", &values), true)
                })
                .partition(|(name, _, kind, _)| {
                    matches!(kind, Kind::Item | Kind::Items) || name == "DynamicPlaceholderId"
                });
            if !parameters.is_empty() {
                self.write_fields(&mut text, "    ", "parameters", &parameters, &mut names);
            } else if !styles.is_empty() {
                text.push_str("    parameters:\n");
            }
            for (name, ..) in styles {
                text.push_str(&format!(
                    "      {}: {{skip: true}} # layout\n",
                    quote(&name)
                ));
            }
        }
        if text.is_empty() {
            text.push_str("  {}\n");
        }
        text
    }

    /// Writes the shared items last, since pages and renderings decide which there are.
    fn items_text(&mut self) -> String {
        let mut text = String::new();
        let mut taken = HashSet::new();
        let mut done = 0;
        while let Some(template) = self.items.get(done).copied() {
            done += 1;
            let items = self.by_template.get(&template).cloned().unwrap_or_default();
            let (key, name) = self.name(template);
            text.push_str(&format!(
                "  # {} shared items\n  {}:\n",
                items.len(),
                quote(&key)
            ));
            let id = unique(&readable(&name, '-'), &mut taken, '-');
            text.push_str(&format!("    item: {}\n", quote(&id)));
            if key != name {
                text.push_str(&format!("    name: {}\n", quote(&name)));
            }
            // Fields may point to more templates, which then join the list.
            let fields = self.collect_fields(&[template], &items);
            self.write_fields(&mut text, "    ", "fields", &fields, &mut HashSet::new());
        }
        text
    }

    fn want_item(&mut self, template: Uuid) {
        if !self.items.contains(&template) && !self.page_templates.contains(&template) {
            self.items.push(template);
        }
    }

    /// The fields of `templates` with what they should become, and whether any of `items`
    /// has a value. Names come from the templates, and from the items when those are missing.
    fn collect_fields(
        &mut self,
        templates: &[Uuid],
        items: &[&'a Item],
    ) -> Vec<(String, Option<String>, Kind, bool)> {
        let mut known: Vec<(String, Option<String>, String)> = Vec::new();
        for template in templates {
            for field in self.export.definitions(*template) {
                if !known
                    .iter()
                    .any(|(name, ..)| name.eq_ignore_ascii_case(&field.name))
                {
                    known.push((field.name, field.title, field.kind));
                }
            }
        }
        for item in items {
            for name in self.export.filled(item) {
                if !known
                    .iter()
                    .any(|(other, ..)| other.eq_ignore_ascii_case(name))
                {
                    known.push((name.to_owned(), None, String::new()));
                }
            }
        }
        let mut fields = Vec::new();
        for (name, title, kind) in known {
            let values: Vec<&'a str> = items
                .iter()
                .filter_map(|item| self.export.value(item, &name))
                .filter(|value| !value.trim().is_empty())
                .collect();
            let kind = self.kind(&kind, &values);
            if matches!(kind, Kind::Item | Kind::Items) {
                for id in values.iter().flat_map(|value| parse_ids(value)) {
                    if let Some(target) = self.export.get(id)
                        && target.has_version
                        && is_within(&target.path, "/sitecore/content")
                    {
                        self.want_item(target.template);
                    }
                }
            }
            fields.push((name, title, kind, !values.is_empty()));
        }
        fields
    }

    /// The kind for a Sitecore field type, or for the values when the type is unknown.
    fn kind(&self, sitecore: &str, values: &[&str]) -> Kind {
        let leads_to_pages = || {
            let ids = values.iter().flat_map(|value| {
                let linked = layout::first_element(value).and_then(|link| parse_id(&link("id")?));
                let named = data_source_by_name(self.export, value).map(|item| item.id);
                parse_ids(value).into_iter().chain(linked).chain(named)
            });
            let (pages, others): (Vec<Uuid>, Vec<Uuid>) =
                ids.partition(|id| self.pages.contains(id));
            pages.len() > others.len()
        };
        let one = || {
            if leads_to_pages() {
                Kind::Page
            } else {
                Kind::Item
            }
        };
        let many = || {
            if leads_to_pages() {
                Kind::Pages
            } else {
                Kind::Items
            }
        };
        match sitecore.to_ascii_lowercase().as_str() {
            "single-line text" | "text" | "password" | "icon" => Kind::Text,
            "multi-line text" | "memo" | "name value list" | "name lookup value list" => {
                Kind::Textarea
            }
            "rich text" | "html" => Kind::Richtext,
            "checkbox" | "tristate" => Kind::Boolean,
            "integer" | "number" => Kind::Number,
            "date" | "datetime" => Kind::Date,
            "image" => Kind::Media,
            "file" => Kind::File,
            "general link" | "general link with search" | "link" | "internal link" => Kind::Url,
            "droplink" | "droptree" | "grouped droplink" | "lookup" | "reference" | "tree" => one(),
            "checklist"
            | "multilist"
            | "multilist with search"
            | "treelist"
            | "treelistex"
            | "treelist with search"
            | "multiroot treelist"
            | "taglist"
            | "tree list" => many(),
            "droplist" | "grouped droplist" | "valuelookup" => Kind::Select,
            _ => {
                let all = |test: &dyn Fn(&str) -> bool| {
                    !values.is_empty() && values.iter().all(|value| test(value.trim()))
                };
                let starts = |value: &str, tag: &str| {
                    value
                        .get(..tag.len())
                        .is_some_and(|v| v.eq_ignore_ascii_case(tag))
                };
                if all(&|v| starts(v, "<image")) {
                    Kind::Media
                } else if all(&|v| starts(v, "<file")) {
                    Kind::File
                } else if all(&|v| starts(v, "<link")) {
                    Kind::Url
                } else if all(&|v| parse_id(v).is_some()) {
                    one()
                } else if all(&|v| parse_ids(v).len() == v.split(['|', '\n']).count()) {
                    many()
                } else if all(&|v| {
                    v.len() >= 15 && super::local_date(v, Default::default()).is_some()
                }) {
                    Kind::Date
                } else if values.iter().any(|v| v.contains("</") || v.contains("/>")) {
                    Kind::Richtext
                } else if values.iter().any(|v| v.contains('\n') || v.len() > 200) {
                    Kind::Textarea
                } else {
                    Kind::Text
                }
            }
        }
    }

    fn write_fields(
        &self,
        text: &mut String,
        indent: &str,
        heading: &str,
        fields: &[(String, Option<String>, Kind, bool)],
        names: &mut HashSet<String>,
    ) {
        if fields.is_empty() {
            return;
        }
        text.push_str(&format!("{indent}{heading}:\n"));
        for (source, title, kind, has_values) in fields {
            let mut name = readable(source, '_');
            if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
                name = format!("field_{name}");
            }
            let name = unique(name.trim_end_matches('_'), names, '_');
            text.push_str(&format!(
                "{indent}  {}: {{name: {name}, kind: {}",
                quote(source),
                kind.as_str()
            ));
            if let Some(title) = title {
                text.push_str(&format!(", label: {}", quote(title)));
            }
            if *kind == Kind::Url && *has_values {
                let name = unique(&format!("{name}_text"), names, '_');
                text.push_str(&format!(", text: {name}"));
            }
            text.push('}');
            if !has_values {
                text.push_str(" # empty in this export");
            }
            text.push('\n');
        }
    }

    /// Whether dates in the export are midnight in central Europe, one or two hours before
    /// midnight in UTC.
    fn has_local_midnights(&self) -> bool {
        let mut local = 0;
        let mut utc = 0;
        for item in self.by_template.values().flatten() {
            for name in self.export.filled(item) {
                let value = self.export.value(item, name).unwrap_or_default().trim();
                if value.len() != 16 || super::local_date(value, Default::default()).is_none() {
                    continue;
                }
                local += usize::from(value.ends_with("T220000Z") || value.ends_with("T230000Z"));
                utc += usize::from(value.ends_with("T000000Z"));
            }
        }
        local > utc
    }
}

fn readable(name: &str, separator: char) -> String {
    let id = ids::readable(&split_words(name)).replace('-', &separator.to_string());
    if id.is_empty() { "unnamed".into() } else { id }
}

/// Puts a space where a word starts in `NavigationTitle` and `SEOTitle`.
fn split_words(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut result = String::new();
    for (at, letter) in letters.iter().enumerate() {
        let follows_word = at > 0 && !letters[at - 1].is_uppercase();
        let opens_word = letters.get(at + 1).is_some_and(|next| next.is_lowercase());
        if at > 0 && letter.is_uppercase() && (follows_word || opens_word) {
            result.push(' ');
        }
        result.push(*letter);
    }
    result
}

fn unique(name: &str, taken: &mut HashSet<String>, separator: char) -> String {
    let mut candidate = name.to_owned();
    let mut number = 2;
    while !taken.insert(candidate.clone()) {
        candidate = format!("{name}{separator}{number}");
        number += 1;
    }
    candidate
}

/// A YAML scalar. JSON strings are YAML too, and need no rules about what to quote.
fn quote(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}
