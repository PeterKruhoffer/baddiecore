//! The report of a conversion: what is missing, what changed, and what was not for everyone.

use std::{
    collections::BTreeMap,
    io::{Seek, Write},
};

use super::{
    Converter,
    access::{self, Readers},
    export::{self, Item},
    mapping::TemplateRule,
    paths::is_within,
};

/// What a conversion produced and what it could not carry over.
#[derive(Default)]
pub struct Report {
    pub pages: usize,
    pub items: usize,
    pub media: usize,
    /// Old address and new path of pages whose address changes.
    pub(super) moved: Vec<(String, String)>,
    losses: BTreeMap<(Severity, String), Vec<String>>,
    /// What not every visitor could read in Sitecore, by kind.
    restricted: BTreeMap<String, Vec<String>>,
    /// Whether the export says who may read anything at all.
    has_access_rules: bool,
    /// Items outside the site that nothing on it uses, counted by the branch they are in.
    pub outside: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Severity {
    Content,
    Styling,
}

impl Report {
    pub(super) fn lose(&mut self, severity: Severity, what: impl Into<String>, line: String) {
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

impl<'a, W: Write + Seek> Converter<'a, W> {
    pub(super) fn lose(&mut self, what: impl Into<String>, line: impl Into<String>) {
        self.report.lose(Severity::Content, what, line.into());
    }

    pub(super) fn change(&mut self, what: impl Into<String>, line: impl Into<String>) {
        self.report.lose(Severity::Styling, what, line.into());
    }

    /// Names what the package makes readable for more people than Sitecore did.
    pub(super) fn report_access(&mut self, items: &[&'a Item]) {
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
    pub(super) fn report_unused(&mut self, items: &[&'a Item]) {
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

pub(super) fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(100) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}
