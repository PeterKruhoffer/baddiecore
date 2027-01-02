//! Where the links in fields and rich text lead once the content is in the package.

use std::io::{Seek, Write};

use url::Url;
use uuid::Uuid;

use crate::{html::Target, validation::validate_url};

use super::{
    Converter,
    export::{Item, parse_id},
    layout,
    mapping::Kind,
    paths::{data_source_by_name, encode, fold, page_id},
};

impl<W: Write + Seek> Converter<'_, W> {
    /// Where a link in rich text leads, and the address when nothing answers there.
    pub(super) fn address(&mut self, href: &str) -> (Target, Option<String>) {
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
    pub(super) fn link(
        &mut self,
        raw: &str,
        kind: Kind,
        at: &str,
    ) -> (Option<String>, Option<String>) {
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
}
