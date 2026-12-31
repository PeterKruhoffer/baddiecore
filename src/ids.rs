//! Identifiers and site paths. Each becomes its type only through `parse`, which
//! deserialization uses too, so a value from a request, a file or the database is
//! checked once at that boundary. Distinct ID types keep a component type ID from being
//! used where a page ID belongs.
use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! item_id {
    ($name:ident, $error:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub(crate) fn new() -> Self {
                Self(Uuid::new_v4().to_string())
            }

            /// Accepts 1 to 255 characters, not all whitespace, to fit the `VARCHAR(255)` key.
            pub fn parse(value: &str) -> Option<Self> {
                (!value.trim().is_empty() && value.chars().count() <= 255)
                    .then(|| Self(value.to_owned()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(&value).ok_or($error)
            }
        }

        impl FromStr for $name {
            type Err = &'static str;
            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::parse(value).ok_or($error)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl From<$name> for mysql::Value {
            fn from(id: $name) -> Self {
                id.0.into()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }
    };
}

item_id!(PageId, "page ids must contain 1 to 255 characters");
item_id!(TemplateId, "template ids must contain 1 to 255 characters");
item_id!(
    ComponentTypeId,
    "component type ids must contain 1 to 255 characters"
);
item_id!(ItemTypeId, "item type ids must contain 1 to 255 characters");
item_id!(ItemId, "item ids must contain 1 to 255 characters");

/// 1 or more ASCII letters, digits, `-` and `_`, which addresses and file names hold unescaped.
fn is_plain(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// A plain text of at most 200 bytes, which leaves room for an extension in a file name.
pub(crate) fn is_safe_id(id: &str) -> bool {
    is_plain(id) && id.len() <= 200
}

/// `name` in lowercase ASCII letters, digits and single hyphens, about 60 bytes at most.
pub(crate) fn readable(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars() {
        if id.len() >= 60 {
            break;
        }
        push_ascii(&mut id, c, "");
    }
    id.trim_end_matches('-').into()
}

/// `name` as one segment of a `SitePath`, or empty when nothing of it fits.
pub(crate) fn path_segment(name: &str) -> String {
    let mut segment = String::new();
    for c in name.chars() {
        push_ascii(&mut segment, c, "_");
    }
    segment.trim_end_matches('-').into()
}

/// Appends `c` in lowercase ASCII, or a hyphen when it has no such form and is not in `kept`.
fn push_ascii(text: &mut String, c: char, kept: &str) {
    for c in c.to_lowercase() {
        match c {
            'a'..='z' | '0'..='9' => text.push(c),
            _ if kept.contains(c) => text.push(c),
            'æ' | 'ä' => text.push_str("ae"),
            'ø' | 'ö' => text.push_str("oe"),
            'å' => text.push_str("aa"),
            'ü' => text.push('u'),
            'é' | 'è' | 'ê' | 'ë' => text.push('e'),
            'á' | 'à' | 'â' => text.push('a'),
            'ß' => text.push_str("ss"),
            _ if text.is_empty() || text.ends_with('-') => {}
            _ => text.push('-'),
        }
    }
}

impl ItemTypeId {
    /// A readable ID such as `teacher`, which apps use in queries.
    pub(crate) fn from_name(name: &str) -> Self {
        Self::parse(&readable(name)).unwrap_or_else(Self::new)
    }
}

impl ItemId {
    /// A readable ID such as `mette-holm-7f3a2c91`. The random ending keeps items
    /// created on different installations apart when a package merges them by ID.
    pub(crate) fn from_name(name: &str) -> Self {
        let id = Self::new().0;
        let ending = &id[..8];
        match readable(name) {
            name if name.is_empty() => Self(ending.into()),
            name => Self(format!("{name}-{ending}")),
        }
    }
}

/// A canonical, case-sensitive absolute site path such as `/` or `/news/today`:
/// at most 2048 bytes, segments of ASCII letters, digits, `-` and `_`, and never
/// under a path the server reserves.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SitePath(String);

impl SitePath {
    pub fn root() -> Self {
        Self("/".into())
    }

    /// The path of the page that visitors see at an address without one. It is a page like
    /// any other, except that listings and the sitemap leave it out.
    pub const NOT_FOUND: &str = "/404";

    pub fn parse(value: &str) -> Option<Self> {
        if value.len() > 2048 {
            return None;
        }
        if value == "/" {
            return Some(Self::root());
        }
        let segments: Vec<_> = value.strip_prefix('/')?.split('/').collect();
        let valid = segments.iter().all(|segment| is_plain(segment))
            && !matches!(
                segments[0].to_ascii_lowercase().as_str(),
                "admin" | "api" | "health" | "assets" | "media"
            );
        valid.then(|| Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// True for paths strictly below `parent` by whole segments: `/news/a` is below
    /// `/news`, but `/newspaper` is not.
    pub fn is_descendant_of(&self, parent: &SitePath) -> bool {
        self != parent
            && (parent.0 == "/"
                || self
                    .0
                    .strip_prefix(&parent.0)
                    .is_some_and(|rest| rest.starts_with('/')))
    }

    /// In byte order, exactly the paths below this one sort between these two.
    pub(crate) fn below(&self) -> (String, String) {
        let parent = self.0.trim_end_matches('/');
        // `0` is the byte after `/`.
        (format!("{parent}/"), format!("{parent}0"))
    }

    /// Moves this path from below `from` to the same place below `to`.
    /// Returns `None` when it is not below `from` or the result is not a valid path.
    pub fn rebase(&self, from: &SitePath, to: &SitePath) -> Option<Self> {
        self.is_descendant_of(from)
            .then(|| {
                let rest = &self.0[from.0.len()..];
                format!("{}{rest}", to.0.trim_end_matches('/'))
            })
            .and_then(|path| Self::parse(&path))
    }

    /// This path's last segment, directly below `parent`. `None` for `/`, and when the
    /// result is not a valid path.
    pub(crate) fn directly_below(&self, parent: &SitePath) -> Option<Self> {
        let segment = self.0.rsplit('/').next()?;
        Self::parse(&format!("{}/{segment}", parent.0.trim_end_matches('/')))
            .filter(|_| *self != Self::root())
    }
}

const PATH_ERROR: &str = "slug must be a safe canonical path of at most 2048 bytes";

impl TryFrom<String> for SitePath {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value).ok_or(PATH_ERROR)
    }
}

impl FromStr for SitePath {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or(PATH_ERROR)
    }
}

impl From<SitePath> for String {
    fn from(path: SitePath) -> Self {
        path.0
    }
}

impl From<SitePath> for mysql::Value {
    fn from(path: SitePath) -> Self {
        path.0.into()
    }
}

impl fmt::Display for SitePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for SitePath {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for SitePath {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_canonical_and_avoid_reserved_prefixes() {
        for good in ["/", "/a", "/news/2026_q1", "/Admin-x", "/adminx"] {
            assert!(SitePath::parse(good).is_some(), "{good}");
        }
        let long = format!("/{}", "a".repeat(2048));
        for bad in [
            "", "a", "//a", "/a/", "/a//b", "/a/../b", "/x?q", "/ab c", "/é", "/admin", "/API/x",
            "/media", &long,
        ] {
            assert!(SitePath::parse(bad).is_none(), "{bad}");
        }
        assert!(serde_json::from_str::<SitePath>(r#""/admin""#).is_err());
    }

    #[test]
    fn descendants_match_whole_segments_and_rebase() {
        let p = |s| SitePath::parse(s).unwrap();
        assert!(p("/news/a").is_descendant_of(&p("/news")));
        assert!(!p("/newspaper").is_descendant_of(&p("/news")));
        assert!(!p("/news").is_descendant_of(&p("/news")));
        assert!(p("/news").is_descendant_of(&SitePath::root()));
        for parent in ["/", "/news", "/news-2"] {
            let (from, to) = p(parent).below();
            for path in [
                "/",
                "/news",
                "/news/a",
                "/news/a/b",
                "/news-2",
                "/news-2/a",
                "/news0",
                "/news_",
            ] {
                assert_eq!(
                    from.as_str() < path && path < to.as_str(),
                    p(path).is_descendant_of(&p(parent)),
                    "{path} below {parent}"
                );
            }
        }
        assert_eq!(
            p("/news/a/b").rebase(&p("/news"), &p("/blog")),
            Some(p("/blog/a/b"))
        );
        assert_eq!(
            p("/news/a").rebase(&p("/news"), &SitePath::root()),
            Some(p("/a"))
        );
        for elsewhere in ["/newspaper", "/tea", "/"] {
            assert_eq!(p(elsewhere).rebase(&p("/news"), &p("/blog")), None);
        }
    }

    #[test]
    fn item_ids_are_readable_and_unique() {
        let id = ItemId::from_name("  Søren Ågård & co. ");
        let ending = id.as_str().strip_prefix("soeren-aagaard-co-").unwrap();
        assert_eq!(ending.len(), 8);
        assert_ne!(id, ItemId::from_name("  Søren Ågård & co. "));
        assert_eq!(ItemId::from_name("東京").as_str().len(), 8);
        assert_eq!(ItemTypeId::from_name("Site footer").as_str(), "site-footer");
    }

    #[test]
    fn safe_ids_are_1_to_200_plain_characters() {
        for good in ["a", "Hero_2-x", &"a".repeat(200)] {
            assert!(is_safe_id(good), "{good}");
        }
        for bad in ["", "a b", "a.b", "a/b", "é", &"a".repeat(201)] {
            assert!(!is_safe_id(bad), "{bad}");
        }
    }

    #[test]
    fn ids_reject_blank_and_oversized_values() {
        assert!(PageId::parse("home").is_some());
        assert!(PageId::parse(&"é".repeat(255)).is_some());
        for bad in ["", "  ", &"a".repeat(256)] {
            assert!(PageId::parse(bad).is_none());
        }
        assert!(serde_json::from_str::<ComponentTypeId>(r#""""#).is_err());
    }
}
