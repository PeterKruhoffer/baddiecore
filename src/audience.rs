//! Who a page is for. The built-in site never serves a page for members, and a headless
//! response leaves it out unless the request says `audience=members`. The CMS has no member
//! accounts: the app that shows such a page checks the visitor's sign-in itself.
use std::collections::BTreeSet;

use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    Content, FieldValue, Fields, Result, SitePath, cache,
    db::{Locked, db_error, parse, require_page},
    richtext,
};

/// Whom a page is for, and also whom a response is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    Public,
    Members,
}

/// The tables that hold live versions. A page is in at most one: `member_snapshots` when it is
/// for members. Servers from before audiences know only `snapshots`, so they cannot show it.
pub(crate) const LIVE_TABLES: [&str; 2] = ["snapshots", "member_snapshots"];

impl Audience {
    pub(crate) fn is_public(&self) -> bool {
        *self == Self::Public
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Members => "members",
        }
    }

    /// The table that holds the live version of a page for this audience.
    pub(crate) fn live_table(self) -> &'static str {
        match self {
            Self::Public => "snapshots",
            Self::Members => "member_snapshots",
        }
    }

    /// The audiences whose pages a response for this audience may show or name.
    pub(crate) fn sees(self) -> &'static [Self] {
        match self {
            Self::Public => &[Self::Public],
            Self::Members => &[Self::Public, Self::Members],
        }
    }

    /// Reads the `audience` column of `pages`. Anything unknown is not public.
    pub(crate) fn from_stored(value: &str) -> Self {
        match value {
            "public" => Self::Public,
            _ => Self::Members,
        }
    }
}

/// A scheduled version. One that a server from before audiences wrote does not say whom it is
/// for, so it gets the audience that its page has now.
pub(crate) fn of_stored(db: &mut impl Queryable, raw: &str) -> Result<Content> {
    #[derive(Deserialize)]
    struct Stored {
        page: StoredPage,
    }
    #[derive(Deserialize)]
    struct StoredPage {
        audience: Option<Audience>,
    }
    let mut content: Content = parse(raw)?;
    if parse::<Stored>(raw)?.page.audience.is_none() {
        content.page.audience = require_page(db, &content.page.id)?.audience;
    }
    Ok(content)
}

/// Removes the versions for members of pages that a server from before audiences has since
/// published for everyone, which it does only when the draft is for everyone.
pub(crate) fn drop_replaced(db: &mut Locked<'_>) -> Result<()> {
    db.query_drop("DELETE FROM member_snapshots WHERE page_id IN (SELECT page_id FROM snapshots)")
        .map_err(db_error)?;
    if db.affected_rows() > 0 {
        cache::clear(db)?;
    }
    Ok(())
}

/// Removes the links to member-only pages that editors typed as a path, in URL fields and
/// rich text, from `values` in a response for `audience`. The words of a link stay. Page
/// fields and links that name a page need nothing: `published_links` leaves their targets
/// out. Returns whether that took any query.
pub(crate) fn hide_links(
    db: &mut impl Queryable,
    audience: Audience,
    values: &mut [&mut Fields],
) -> Result<bool> {
    if !audience.is_public() {
        return Ok(false);
    }
    let mut paths = BTreeSet::new();
    for fields in &mut *values {
        each_text(fields, &mut |text| {
            if text.starts_with('/') {
                paths.extend(page_path(text));
            } else if has_link(text) {
                paths.extend(richtext::links(text).iter().filter_map(|l| page_path(l)));
            }
        });
    }
    let paths: Vec<String> = paths.into_iter().collect();
    let mut hidden = BTreeSet::new();
    // MySQL takes at most 65,535 values in one statement.
    for paths in paths.chunks(10_000) {
        let marks = vec!["?"; paths.len()].join(",");
        let found: Vec<String> = db
            .exec(
                format!(
                    "SELECT slug FROM member_snapshots WHERE slug IN ({marks}) \
                     UNION ALL SELECT a.slug FROM route_aliases a JOIN member_snapshots s ON s.page_id=a.page_id WHERE a.slug IN ({marks})"
                ),
                paths.iter().chain(paths).collect::<Vec<_>>(),
            )
            .map_err(db_error)?;
        hidden.extend(found);
    }
    if !hidden.is_empty() {
        let is_hidden = |href: &str| page_path(href).is_some_and(|path| hidden.contains(&path));
        for fields in &mut *values {
            each_text(fields, &mut |text| {
                if is_hidden(text) {
                    text.clear();
                } else if has_link(text)
                    && let Some(without) = richtext::without_links(text, &is_hidden)
                {
                    *text = without;
                }
            });
        }
    }
    Ok(!paths.is_empty())
}

/// Whether `text` can be a rich-text document with a link. Most values are not, and parsing costs more.
fn has_link(text: &str) -> bool {
    text.trim_start().starts_with('{') && text.contains("href")
}

pub(crate) fn each_text(fields: &mut Fields, visit: &mut impl FnMut(&mut String)) {
    for value in fields.values_mut() {
        match value {
            FieldValue::Text(text) => visit(text),
            FieldValue::Items(entries) => {
                for entry in entries {
                    each_text(entry, visit);
                }
            }
            FieldValue::Boolean(_) | FieldValue::Number(_) | FieldValue::Ids(_) => {}
        }
    }
}

/// The path of the page that `href` opens on this site, as a browser reads it.
fn page_path(href: &str) -> Option<String> {
    if !href.trim_start().starts_with('/') {
        return None;
    }
    let base = url::Url::parse("http://site.invalid").expect("a valid address");
    let url = base
        .join(href)
        .ok()
        .filter(|url| url.origin() == base.origin())?;
    let path = match url.path().trim_end_matches('/') {
        "" => "/",
        path => path,
    };
    SitePath::parse(path).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_a_page_however_they_are_written() {
        for href in [
            "/a/b",
            "/a/b/",
            "/a/b?x=/c#d",
            "/a/b#top",
            "/a/c/../b",
            " /a/b ",
        ] {
            assert_eq!(page_path(href).as_deref(), Some("/a/b"), "{href}");
        }
        assert_eq!(page_path("/?q=1").as_deref(), Some("/"));
        for href in [
            "a/b",
            "https://other.example/a/b",
            "//other.example/a/b",
            "/media/x",
        ] {
            assert_eq!(page_path(href), None, "{href}");
        }
    }

    #[test]
    fn only_a_known_public_audience_is_public() {
        assert!(Audience::from_stored("public").is_public());
        for other in ["members", "null", "", "students"] {
            assert!(!Audience::from_stored(other).is_public(), "{other}");
        }
    }
}
