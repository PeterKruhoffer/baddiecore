//! Who a page is for. The built-in site never serves a page for members, and a headless
//! response leaves it out unless the request says `audience=members`. The CMS has no member
//! accounts: the app that shows such a page checks the visitor's sign-in itself.
use std::collections::{BTreeSet, HashSet};

use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, Component, Content, FieldValue, Fields, Page, Result, SitePath, cache,
    db::{Locked, db_error, parse, require_page},
    richtext,
};

/// Whom a page is for. Its groups are part of it, so that nothing can copy the one and lose
/// the other, which would open the page to every member.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    #[default]
    Public,
    Members,
    /// Members of at least one of these groups. An empty list closes the page to everyone.
    Groups(Vec<GroupId>),
}

/// A group of members, such as students. Administrators name them; only the app that signs
/// members in knows who is in one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct GroupId(String);

impl TryFrom<String> for GroupId {
    type Error = &'static str;

    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        let valid = (1..=64).contains(&value.len())
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if valid {
            Ok(Self(value))
        } else {
            Err("a member group ID has 1 to 64 lowercase letters, numbers or hyphens")
        }
    }
}

impl From<GroupId> for String {
    fn from(id: GroupId) -> Self {
        id.0
    }
}

/// Who sees a component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShownTo {
    /// Visitors who are not signed in.
    Guests,
    Members,
    /// Members of at least one of these groups. An empty list shows it to nobody.
    Groups(Vec<GroupId>),
}

/// The visitor a response is for, as the app that signed them in describes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reader {
    pub(crate) is_member: bool,
    groups: BTreeSet<GroupId>,
    sees_all: bool,
}

/// How a request names its visitor: `audience=members`, and `groups=students,retired` for the
/// groups they are in. Naming no groups shows only what is for all members.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Asked {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) audience: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) groups: Option<String>,
}

impl Asked {
    pub(crate) fn reader(&self) -> Result<Reader> {
        Reader::parse(self.audience.as_deref(), self.groups.as_deref())
    }
}

impl Reader {
    /// Someone who works in the admin, where every page can be named. No request to the content
    /// API can ask for this.
    pub(crate) fn editor() -> Self {
        Self {
            is_member: true,
            groups: BTreeSet::new(),
            sees_all: true,
        }
    }

    pub(crate) fn parse(audience: Option<&str>, groups: Option<&str>) -> Result<Self> {
        let is_member = match audience {
            None | Some("public") => false,
            Some("members") => true,
            Some(_) => return Err(ApiError::bad("audience must be public or members")),
        };
        let groups: BTreeSet<GroupId> = groups
            .unwrap_or_default()
            .split(',')
            .filter(|id| !id.is_empty())
            .map(|id| GroupId::try_from(id.to_owned()).map_err(ApiError::bad))
            .collect::<Result<_>>()?;
        if !is_member && !groups.is_empty() {
            return Err(ApiError::bad("groups needs audience=members"));
        }
        Ok(Self {
            is_member,
            groups,
            sees_all: false,
        })
    }

    fn is_in(&self, groups: &[GroupId]) -> bool {
        self.is_member && groups.iter().any(|group| self.groups.contains(group))
    }

    pub(crate) fn may_read(&self, audience: &Audience) -> bool {
        if self.sees_all {
            return true;
        }
        match audience {
            Audience::Public => true,
            Audience::Members => self.is_member,
            Audience::Groups(groups) => self.is_in(groups),
        }
    }

    /// The tables with the pages this visitor may read. `member_snapshots` also holds pages for
    /// groups, so whoever reads from it asks `may_read` about each page.
    pub(crate) fn live_tables(&self) -> &'static [&'static str] {
        if self.is_member {
            &LIVE_TABLES
        } else {
            &LIVE_TABLES[..1]
        }
    }

    fn sees_component(&self, component: &Component) -> bool {
        match &component.shown_to {
            None => true,
            Some(ShownTo::Guests) => !self.is_member,
            Some(ShownTo::Members) => self.is_member,
            Some(ShownTo::Groups(groups)) => self.is_in(groups),
        }
    }
}

impl Component {
    /// The same for all versions of one component. The component that it names may be gone.
    pub(crate) fn versions(&self) -> &str {
        self.version_of.as_deref().unwrap_or(&self.id)
    }
}

impl Page {
    /// Every group that the page or one of its components is for.
    pub(crate) fn member_groups(&self) -> impl Iterator<Item = &GroupId> {
        let of_components = self.components.iter().flat_map(|c| match &c.shown_to {
            Some(ShownTo::Groups(groups)) => groups.as_slice(),
            Some(ShownTo::Guests | ShownTo::Members) | None => &[],
        });
        self.audience.groups().iter().chain(of_components)
    }

    /// Whether everyone who may read the page sees all of it.
    pub(crate) fn is_same_for_all(&self) -> bool {
        self.components
            .iter()
            .all(|c| c.shown_to.is_none() && c.version_of.is_none())
    }

    /// What the `audience` column of `pages` holds. Servers from before audiences can publish
    /// and delete only pages that say `public`. The page's JSON has the details.
    pub(crate) fn stored_audience(&self) -> &'static str {
        match self.audience {
            Audience::Public if self.is_same_for_all() => "public",
            Audience::Public => "parts",
            Audience::Members | Audience::Groups(_) => "members",
        }
    }

    /// Keeps what `reader` sees: of the versions of a component only the first one shown to
    /// them, and nothing inside a component that is left out. What stays does not say that
    /// there was more.
    pub(crate) fn keep_for(&mut self, reader: &Reader) {
        let mut chosen: HashSet<&str> = HashSet::new();
        let mut kept: HashSet<String> = HashSet::new();
        for component in &self.components {
            if reader.sees_component(component) && chosen.insert(component.versions()) {
                kept.insert(component.id.clone());
            }
        }
        self.remove_components(|component| !kept.contains(&component.id));
        for component in &mut self.components {
            component.shown_to = None;
            component.version_of = None;
        }
    }
}

/// The tables that hold live versions. A page is in at most one: `member_snapshots` when it is
/// for members. Servers from before audiences know only `snapshots`, so they cannot show it.
pub(crate) const LIVE_TABLES: [&str; 2] = ["snapshots", "member_snapshots"];

impl Audience {
    pub fn is_public(&self) -> bool {
        *self == Self::Public
    }

    pub(crate) fn groups(&self) -> &[GroupId] {
        match self {
            Self::Groups(groups) => groups,
            Self::Public | Self::Members => &[],
        }
    }

    /// Whether nobody is in this audience who is not in `other`.
    pub(crate) fn is_within(&self, other: &Self) -> bool {
        match (self, other) {
            (_, Self::Public) | (Self::Members | Self::Groups(_), Self::Members) => true,
            (Self::Groups(groups), Self::Groups(of)) => groups.iter().all(|g| of.contains(g)),
            (Self::Public, _) | (Self::Members, Self::Groups(_)) => false,
        }
    }

    /// The table that holds the live version of a page for this audience.
    pub(crate) fn live_table(&self) -> &'static str {
        match self {
            Self::Public => "snapshots",
            Self::Members | Self::Groups(_) => "member_snapshots",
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

/// Removes the links to pages that `reader` may not read and that editors typed as a path, in URL fields and
/// rich text, from `values`. The words of a link stay. Page
/// fields and links that name a page need nothing: `published_links` leaves their targets
/// out. Returns whether that took any query.
pub(crate) fn hide_links(
    db: &mut impl Queryable,
    reader: &Reader,
    values: &mut [&mut Fields],
) -> Result<bool> {
    let mut paths = BTreeSet::new();
    for fields in &mut *values {
        each_text(fields, &mut |text| {
            if text.trim_start().starts_with('/') {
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
        let found: Vec<(String, String)> = db
            .exec(
                format!(
                    "SELECT slug,JSON_EXTRACT(summary,'$.page.audience') FROM member_snapshots WHERE slug IN ({marks}) \
                     UNION ALL SELECT a.slug,JSON_EXTRACT(s.summary,'$.page.audience') FROM route_aliases a JOIN member_snapshots s ON s.page_id=a.page_id WHERE a.slug IN ({marks})"
                ),
                paths.iter().chain(paths).collect::<Vec<_>>(),
            )
            .map_err(db_error)?;
        for (path, audience) in found {
            if !reader.may_read(&parse(&audience)?) {
                hidden.insert(path);
            }
        }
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

/// Makes `values` fit for filtering and sorting: whatever an answer hides from `reader` must not
/// decide which pages match or in what order. Rich text is compared without any of its links,
/// because an answer changes or hides some of them.
pub(crate) fn hide_from_comparison(
    db: &mut impl Queryable,
    reader: &Reader,
    values: &mut [&mut Fields],
) -> Result<()> {
    for fields in &mut *values {
        each_text(fields, &mut |text| {
            if has_link(text)
                && let Some(without) = richtext::without_links(text, &|_| true)
            {
                *text = without;
            }
        });
    }
    hide_links(db, reader, values).map(|_queried| ())
}

/// Whether `text` can be a rich-text document with a link. Most values are not, and parsing costs more.
fn has_link(text: &str) -> bool {
    text.trim_start().starts_with('{') && text.contains("href")
}

pub(crate) fn each_text(fields: &mut Fields, visit: &mut impl FnMut(&mut String)) {
    for value in fields.values_mut() {
        match value {
            FieldValue::Text(text) => visit(text),
            FieldValue::Entries(entries) => {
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

    fn group(id: &str) -> GroupId {
        GroupId::try_from(id.to_owned()).unwrap()
    }

    fn reader(is_member: bool, groups: &[&str]) -> Reader {
        let groups = groups.iter().map(|id| group(id)).collect();
        Reader {
            is_member,
            groups,
            sees_all: false,
        }
    }

    #[test]
    fn a_page_for_groups_is_closed_to_members_outside_them() {
        let some = Audience::Groups(vec![group("students"), group("public-employees")]);
        for (who, open, members, groups) in [
            (reader(false, &[]), true, false, false),
            // Groups count only for someone who is signed in.
            (reader(false, &["students"]), true, false, false),
            (reader(true, &[]), true, true, false),
            (reader(true, &["private-employees"]), true, true, false),
            (reader(true, &["public-employees"]), true, true, true),
        ] {
            assert_eq!(who.may_read(&Audience::Public), open, "{who:?}");
            assert_eq!(who.may_read(&Audience::Members), members, "{who:?}");
            assert_eq!(who.may_read(&some), groups, "{who:?}");
            assert!(!who.may_read(&Audience::Groups(vec![])), "{who:?}");
        }
    }

    #[test]
    fn an_audience_is_within_another_only_when_it_adds_nobody() {
        let groups = |ids: &[&str]| Audience::Groups(ids.iter().map(|id| group(id)).collect());
        let (public, members) = (Audience::Public, Audience::Members);
        let (one, other, both) = (groups(&["a"]), groups(&["b"]), groups(&["b", "a"]));
        for (new, old, within) in [
            (&members, &public, true),
            (&one, &public, true),
            (&public, &members, false),
            (&one, &members, true),
            (&members, &one, false),
            (&public, &one, false),
            (&one, &both, true),
            (&both, &one, false),
            (&other, &one, false),
            (&one, &one, true),
        ] {
            assert_eq!(new.is_within(old), within, "{new:?} in {old:?}");
        }
    }

    #[test]
    fn a_visitor_gets_the_first_version_shown_to_them() {
        let component = |id: &str, more: serde_json::Value| {
            let mut value =
                serde_json::json!({"id": id, "type_id": "text", "region": "main", "fields": {}});
            value
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            value
        };
        let page: Page = serde_json::from_value(serde_json::json!({
            "id": "p", "title": "Pay", "slug": "/pay", "template_id": "t", "revision": 1, "published_revision": null,
            "components": [
                component("intro", serde_json::json!({})),
                component("students", serde_json::json!({"shown_to": {"groups": ["students"]}, "version_of": "pay"})),
                component("members", serde_json::json!({"shown_to": "members", "version_of": "pay"})),
                component("pay", serde_json::json!({})),
                component("in-students", serde_json::json!({"parent": "students"})),
                component("join", serde_json::json!({"shown_to": "guests"})),
            ],
        })).unwrap();
        for (who, expected) in [
            (reader(false, &[]), vec!["intro", "pay", "join"]),
            (reader(false, &["students"]), vec!["intro", "pay", "join"]),
            (reader(true, &[]), vec!["intro", "members"]),
            (
                reader(true, &["private-employees"]),
                vec!["intro", "members"],
            ),
            (
                reader(true, &["students"]),
                vec!["intro", "students", "in-students"],
            ),
        ] {
            let mut page = page.clone();
            page.keep_for(&who);
            let ids: Vec<&str> = page.components.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids, expected, "{who:?}");
        }
    }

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
    fn a_request_opens_only_what_it_names() {
        let parse = |audience, groups| Reader::parse(audience, groups);
        assert_eq!(parse(None, None).unwrap(), Reader::default());
        assert_eq!(
            parse(Some("members"), Some("a,b")).unwrap(),
            reader(true, &["a", "b"])
        );
        assert_eq!(parse(Some("members"), Some("")).unwrap(), reader(true, &[]));
        for (audience, groups) in [
            (None, Some("students")),
            (Some("public"), Some("students")),
            (Some("students"), None),
            (Some("members"), Some("Students")),
        ] {
            assert!(parse(audience, groups).is_err(), "{audience:?} {groups:?}");
        }
    }
}
