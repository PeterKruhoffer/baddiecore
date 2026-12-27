//! `GET /api/headless/query` and `GET /api/headless/items`: published pages and
//! shared items filtered by their fields, sorted, paged, and returned with the
//! fields a listing asks for and the items those reach.
mod narrow;

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, HashMap},
};

use axum::extract::{RawQuery, State};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize};

use crate::{
    ApiError, AppState, Audience, Field, FieldValue, Fields, ItemTypeId, Json, PageId, PageLink,
    Result, SitePath, TemplateId,
    audience::{self, Asked, Reader},
    db::{db_error, in_snapshot, json, live_version, parse},
    definitions::visit_values,
    headless::{ItemView, PublishedPage},
    items::{self, PublishedItem, View},
    media::{Media, in_value},
    pages::{follow_links, linked_in, published_links, stored_audience},
    protected, uses,
};
use narrow::Narrowed;

const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;

/// What filtering and sorting need of a published page. Reading only that takes a fraction of
/// the time that reading every page's summary does.
struct Candidate {
    audience: Audience,
    id: String,
    slug: SitePath,
    /// Empty unless the query sorts by title.
    title: String,
    /// Empty unless the query filters by template.
    template_id: String,
    /// The fields that the query names, and no others.
    fields: Fields,
}

/// The summary of a published page that a listing returns.
#[derive(Deserialize)]
struct Snapshot {
    page: PublishedPage,
    template: SnapshotTemplate,
    #[serde(default)]
    media: Vec<Media>,
}

#[derive(Deserialize)]
struct SnapshotTemplate {
    #[serde(default)]
    fields: Vec<Field>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Listing {
    pages: Vec<PublishedPage>,
    /// Matching pages before paging.
    total: usize,
    offset: usize,
    limit: usize,
    /// Metadata of the media the returned fields reference, sorted by ID.
    media: Vec<Media>,
    /// Published pages the returned page fields and `items` reference, sorted by ID.
    links: Vec<PageLink>,
    /// Live items the returned page fields reach, sorted by ID.
    items: Vec<PublishedItem>,
}

#[derive(Serialize)]
pub(crate) struct ItemListing {
    items: Vec<PublishedItem>,
    /// Matching items before paging.
    total: usize,
    offset: usize,
    limit: usize,
    #[serde(flatten)]
    reached: Reached,
}

/// What the fields of returned items lead to.
#[derive(Serialize)]
pub(crate) struct Reached {
    /// Every item they reach, sorted by ID, even one that was itself returned.
    related: Vec<PublishedItem>,
    /// Published pages that the returned and related items reference, sorted by ID.
    links: Vec<PageLink>,
}

impl Reached {
    /// Also returns whether that took any query. Links in the rich text of `returned` then lead
    /// to where their pages are live, and those that the reader may not read are gone if `view`
    /// hides them.
    pub(crate) fn from(
        db: &mut impl Queryable,
        view: &ItemView,
        returned: &mut [PublishedItem],
    ) -> Result<(Self, bool)> {
        let mut ids = BTreeSet::new();
        for item in &*returned {
            uses::collect(&item.definitions, &item.fields, &mut ids);
        }
        let mut pages = items::linked_pages(returned);
        let mut queried = !ids.is_empty() || !pages.is_empty();
        let mut related = items::resolve(db, &view.items, ids)?;
        pages.extend(items::linked_pages(&related));
        let links = published_links(db, &view.reader, &pages)?;
        for item in returned.iter_mut().chain(&mut related) {
            follow_links(&item.definitions, &mut item.fields, &links, &view.items);
        }
        if view.hides_links {
            let mut values: Vec<_> = returned
                .iter_mut()
                .chain(&mut related)
                .map(|item| &mut item.fields)
                .collect();
            queried |= audience::hide_links(db, &view.reader, &mut values)?;
        }
        let items = returned.iter_mut().chain(&mut related);
        queried |= protected::refresh(db, items.flat_map(|item| &mut item.media))?;
        Ok((Self { related, links }, queried))
    }
}

pub(crate) async fn query(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Listing>> {
    let query = Query::parse(Subject::Pages, raw.as_deref().unwrap_or(""))?;
    state
        .db
        .read(move |db| {
            let version = live_version(db)?;
            let listing = query.list(db)?;
            if live_version(db)? == version {
                return Ok(Json(listing));
            }
            in_snapshot(db, |db| Ok(Json(query.list(db)?)))
        })
        .await
}

pub(crate) async fn items(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<ItemListing>> {
    let query = Query::parse(Subject::Items, raw.as_deref().unwrap_or(""))?;
    let view = state
        .headless
        .item_view(query.token.as_deref(), &query.asked)?;
    state
        .db
        .read(move |db| {
            // `live_version` does not follow drafts.
            if view.items == View::Live {
                let version = live_version(db)?;
                let listing = query.list_items(db, &view)?;
                if live_version(db)? == version {
                    return Ok(Json(listing));
                }
            }
            in_snapshot(db, |db| Ok(Json(query.list_items(db, &view)?)))
        })
        .await
}

/// What a query lists, which decides the parameters it takes.
#[derive(Clone, Copy, PartialEq)]
enum Subject {
    Pages,
    Items,
}

/// What sorting compares of a page or item.
struct Row<'a> {
    /// A page's title or an item's name.
    title: &'a str,
    /// A page's slug or an item's ID; breaks ties.
    key: &'a str,
    fields: &'a Fields,
}

impl<'a> From<&'a Candidate> for Row<'a> {
    fn from(page: &'a Candidate) -> Self {
        Self {
            title: &page.title,
            key: page.slug.as_str(),
            fields: &page.fields,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Gt,
    Gte,
    Lt,
    Lte,
}

impl Op {
    fn sql(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
        }
    }

    fn accepts(self, ordering: Ordering) -> bool {
        match self {
            Self::Gt => ordering.is_gt(),
            Self::Gte => ordering.is_ge(),
            Self::Lt => ordering.is_lt(),
            Self::Lte => ordering.is_le(),
        }
    }
}

#[derive(Debug, PartialEq)]
enum SortBy {
    /// A page's `title` or an item's `name`.
    Title,
    Slug,
    Field(String),
}

#[derive(Debug, Default, PartialEq)]
struct Query {
    /// Any of these pages, listed in this order unless `sort` is given; empty means every page.
    ids: Vec<PageId>,
    parent: Option<SitePath>,
    under: Option<SitePath>,
    /// Any of these templates; empty means every template.
    templates: Vec<TemplateId>,
    /// Any of these item types; empty means every type.
    types: Vec<ItemTypeId>,
    /// The visitor that the request names.
    asked: Asked,
    /// Whom a list of pages is for. Pages they may not read are left out. Items have an
    /// `ItemView`, because a preview token can name the visitor.
    reader: Reader,
    /// An editing-preview token, which lists item drafts.
    token: Option<String>,
    /// Field name to accepted values: a page or item matches any value of each field.
    equals: BTreeMap<String, Vec<String>>,
    ranges: Vec<(String, Op, String)>,
    /// Keys with `true` for descending; the slug or item ID breaks ties.
    sort: Vec<(SortBy, bool)>,
    /// The fields to return; `None` returns them all.
    fields: Option<Vec<String>>,
    limit: usize,
    offset: usize,
}

impl Query {
    fn parse(subject: Subject, raw: &str) -> Result<Self> {
        let of_pages = subject == Subject::Pages;
        let mut query = Self {
            limit: DEFAULT_LIMIT,
            ..Self::default()
        };
        let mut seen = BTreeSet::new();
        for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            let bad = |what: &str| ApiError::bad(format!("{key} must be {what}"));
            let single = matches!(
                key.as_ref(),
                "parent"
                    | "under"
                    | "audience"
                    | "groups"
                    | "token"
                    | "sort"
                    | "fields"
                    | "limit"
                    | "offset"
            );
            if single && !seen.insert(key.to_string()) {
                return Err(ApiError::bad(format!("{key} can appear only once")));
            }
            match key.as_ref() {
                "parent" if of_pages => {
                    query.parent = Some(SitePath::parse(&value).ok_or_else(|| bad("a page path"))?)
                }
                "under" if of_pages => {
                    query.under = Some(SitePath::parse(&value).ok_or_else(|| bad("a page path"))?)
                }
                "id" if of_pages => {
                    let id = value.parse().map_err(|_invalid| bad("a page ID"))?;
                    if !query.ids.contains(&id) {
                        query.ids.push(id);
                    }
                }
                "template" if of_pages => query
                    .templates
                    .push(value.parse().map_err(|_invalid| bad("a template ID"))?),
                "type" if !of_pages => query
                    .types
                    .push(value.parse().map_err(|_invalid| bad("an item type ID"))?),
                "token" if !of_pages => query.token = Some(value.into()),
                "audience" => query.asked.audience = Some(value.into()),
                "groups" => query.asked.groups = Some(value.into()),
                "limit" => {
                    query.limit = value
                        .parse()
                        .ok()
                        .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                        .ok_or_else(|| bad("a number from 1 to 100"))?
                }
                "offset" => {
                    query.offset = value.parse().map_err(|_invalid| bad("a whole number"))?
                }
                "fields" => {
                    query.fields = Some(
                        value
                            .split(',')
                            .filter(|name| !name.is_empty())
                            .map(String::from)
                            .collect(),
                    )
                }
                "sort" => {
                    for key in value.split(',') {
                        let (name, descending) = match key.strip_prefix('-') {
                            Some(name) => (name, true),
                            None => (key, false),
                        };
                        let by = match name {
                            "title" if of_pages => SortBy::Title,
                            "slug" if of_pages => SortBy::Slug,
                            "name" if !of_pages => SortBy::Title,
                            _ => SortBy::Field(
                                name.strip_prefix("field.")
                                    .filter(|name| !name.is_empty())
                                    .ok_or_else(|| {
                                        bad(if of_pages {
                                            "title, slug or field.<name>, each optionally prefixed with -"
                                        } else {
                                            "name or field.<name>, each optionally prefixed with -"
                                        })
                                    })?
                                    .into(),
                            ),
                        };
                        query.sort.push((by, descending));
                    }
                }
                _ => {
                    let Some(filter) = key.strip_prefix("field.") else {
                        return Err(ApiError::bad(format!("unknown query parameter: {key}")));
                    };
                    let (name, op) = match filter.rsplit_once('.') {
                        None => (filter, None),
                        Some((name, op)) => {
                            let op = match op {
                                "gt" => Op::Gt,
                                "gte" => Op::Gte,
                                "lt" => Op::Lt,
                                "lte" => Op::Lte,
                                _ => {
                                    return Err(ApiError::bad(format!(
                                        "unknown filter operator in {key}; use gt, gte, lt or lte"
                                    )));
                                }
                            };
                            (name, Some(op))
                        }
                    };
                    if name.is_empty() {
                        return Err(ApiError::bad(format!("{key} needs a field name")));
                    }
                    match op {
                        None => query
                            .equals
                            .entry(name.into())
                            .or_default()
                            .push(value.into()),
                        Some(op) => query.ranges.push((name.into(), op, value.into())),
                    }
                }
            }
        }
        if of_pages {
            query.reader = query.asked.reader()?;
        }
        if query.ids.len() > MAX_LIMIT {
            return Err(ApiError::bad("id can appear at most 100 times"));
        }
        // Whoever names the pages wants all of them, not the first 20.
        if !seen.contains("limit") {
            query.limit = query.limit.max(query.ids.len());
        }
        Ok(query)
    }

    fn matches(&self, page: &Candidate) -> bool {
        let in_parent = |parent: &SitePath| {
            page.slug.is_descendant_of(parent)
                && !page.slug.as_str()[parent.as_str().len()..]
                    .trim_start_matches('/')
                    .contains('/')
        };
        self.parent.as_ref().is_none_or(in_parent)
            && self
                .under
                .as_ref()
                .is_none_or(|path| page.slug.is_descendant_of(path))
            && (self.templates.is_empty()
                || self
                    .templates
                    .iter()
                    .any(|id| *id == page.template_id.as_str()))
            && self.matches_fields(&page.fields)
    }

    fn matches_fields(&self, fields: &Fields) -> bool {
        self.equals
            .iter()
            .all(|(name, wanted)| wanted.iter().any(|wanted| equals(fields.get(name), wanted)))
            && self.ranges.iter().all(|(name, op, bound)| {
                compare(fields.get(name), bound).is_some_and(|o| op.accepts(o))
            })
    }

    /// The fields that filters and sort keys name.
    fn compared(&self) -> BTreeSet<&String> {
        let filtered = self.equals.keys().chain(self.ranges.iter().map(|r| &r.0));
        let sorted = self.sort.iter().filter_map(|(by, _)| match by {
            SortBy::Field(name) => Some(name),
            SortBy::Title | SortBy::Slug => None,
        });
        filtered.chain(sorted).collect()
    }

    fn keep_requested(&self, fields: &mut Fields) {
        if let Some(names) = &self.fields {
            fields.retain(|name, _| names.contains(name));
        }
    }

    fn order(&self, a: &Row<'_>, b: &Row<'_>) -> Ordering {
        self.sort
            .iter()
            .map(|(by, descending)| {
                let ordering = match by {
                    SortBy::Title => a.title.cmp(b.title),
                    SortBy::Slug => a.key.cmp(b.key),
                    // Unset values go last in either direction.
                    SortBy::Field(name) => {
                        match (sort_key(a.fields.get(name)), sort_key(b.fields.get(name))) {
                            (None, None) => Ordering::Equal,
                            (None, Some(_)) => return Ordering::Greater,
                            (Some(_), None) => return Ordering::Less,
                            (Some(a), Some(b)) => a.cmp(&b),
                        }
                    }
                };
                if *descending {
                    ordering.reverse()
                } else {
                    ordering
                }
            })
            .find(|ordering| ordering.is_ne())
            .unwrap_or_else(|| a.key.cmp(b.key))
    }

    /// The published pages in the live table `table` as filtering and sorting see them.
    fn candidates(
        &self,
        db: &mut impl Queryable,
        table: &str,
        narrowed: Option<&Narrowed>,
    ) -> Result<Vec<Candidate>> {
        let sorted_by = |by: &SortBy| self.sort.iter().any(|(key, _)| key == by);
        let title = if sorted_by(&SortBy::Title) {
            "JSON_UNQUOTE(JSON_EXTRACT(summary, '$.page.title'))"
        } else {
            "''"
        };
        let template_id = if self.templates.is_empty() {
            "''"
        } else {
            "JSON_UNQUOTE(JSON_EXTRACT(summary, '$.page.template_id'))"
        };
        let names = self.compared();
        let pairs = vec!["?,JSON_EXTRACT(summary, ?)"; names.len()].join(",");
        let mut params: Vec<String> = Vec::new();
        for name in names {
            // A quoted JSON string is a valid key in a JSON path, whatever it holds.
            params.push(name.clone());
            params.push(format!("$.page.fields.{}", json(name)?));
        }
        let mut within = String::new();
        if !self.ids.is_empty() {
            let marks = vec!["?"; self.ids.len()].join(",");
            within.push_str(&format!(" AND page_id IN ({marks})"));
            params.extend(self.ids.iter().map(ToString::to_string));
        }
        // Drops most rows that cannot match early; `matches` decides. A range on `slug` instead of
        // LEFT makes MySQL use the index, which is slower when most pages are in one section,
        // unless other conditions leave few of them.
        // Nobody links to the 404 page from a menu or list.
        within.push_str(" AND slug<>?");
        params.push(SitePath::NOT_FOUND.into());
        for path in self.parent.iter().chain(&self.under) {
            let (from, to) = path.below();
            if narrowed.is_some_and(|narrowed| !narrowed.within.text.is_empty()) {
                within.push_str(" AND slug>? AND slug<?");
                params.extend([from, to]);
            } else {
                within.push_str(&format!(" AND LEFT(slug, {})=?", from.len()));
                params.push(from);
            }
        }
        if let Some(narrowed) = narrowed {
            within.push_str(&narrowed.within.text);
            params.extend(narrowed.within.params.iter().cloned());
        }
        for (name, wanted) in self.equals.iter().filter(|_| narrowed.is_none()) {
            if wanted.iter().all(|wanted| only_text(wanted)) {
                let any = vec!["JSON_CONTAINS(summary, ?, ?)"; wanted.len()].join(" OR ");
                within.push_str(&format!(" AND ({any})"));
                for wanted in wanted {
                    params.push(json(wanted)?);
                    params.push(format!("$.page.fields.{}", json(name)?));
                }
            }
        }
        // Everything in `snapshots` is public, so only the other table is asked.
        let audience = if table == "snapshots" {
            "NULL"
        } else {
            "JSON_EXTRACT(summary,'$.page.audience')"
        };
        db.exec_map(
            format!(
                "SELECT page_id,slug,{title},{template_id},JSON_OBJECT({pairs}),{audience} FROM {table} WHERE TRUE{within}"
            ),
            params,
            |(id, slug, title, template_id, fields, audience): (
                String,
                String,
                String,
                String,
                String,
                Option<String>,
            )| {
                let fields: BTreeMap<String, Option<FieldValue>> = parse(&fields)?;
                Ok(Candidate {
                    audience: stored_audience(audience)?,
                    id,
                    slug: slug.parse().map_err(ApiError::bad)?,
                    title,
                    template_id,
                    // JSON_OBJECT holds null for a field that the page does not set.
                    fields: fields
                        .into_iter()
                        .filter_map(|(name, value)| Some((name, value?)))
                        .collect(),
                })
            },
        )
        .map_err(db_error)?
        .into_iter()
        .filter(|page: &Result<Candidate>| {
            page.as_ref()
                .map_or(true, |page| self.reader.may_read(&page.audience))
        })
        .collect()
    }

    /// The summaries of `chosen` in that order.
    fn summaries(&self, db: &mut impl Queryable, chosen: &[Candidate]) -> Result<Vec<Snapshot>> {
        if chosen.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; chosen.len()].join(",");
        let mut found: HashMap<String, String> = HashMap::new();
        for table in self.reader.live_tables() {
            let rows: Vec<(String, String)> = db
                .exec(
                    format!("SELECT page_id,summary FROM {table} WHERE page_id IN ({marks})"),
                    chosen.iter().map(|page| &page.id).collect::<Vec<_>>(),
                )
                .map_err(db_error)?;
            found.extend(rows);
        }
        chosen
            .iter()
            .filter_map(|page| found.remove(&page.id))
            .map(|raw| parse(&raw))
            .collect()
    }

    fn list(&self, db: &mut impl Queryable) -> Result<Listing> {
        let narrowed = self.narrowed(db)?;
        let mut matching = Vec::new();
        // Matching pages that `narrowed` keeps from being read.
        let mut unread = 0;
        for table in self.reader.live_tables() {
            let narrowed = narrowed.as_ref().filter(|_| *table == "snapshots");
            let mut found = self.candidates(db, table, narrowed)?;
            let mut values: Vec<_> = found.iter_mut().map(|page| &mut page.fields).collect();
            audience::hide_from_comparison(db, &self.reader, &mut values)?;
            found.retain(|page| self.matches(page));
            if let Some(total) = narrowed.and_then(|narrowed| narrowed.total) {
                // Content that changed in between makes the caller list again.
                unread = total.saturating_sub(found.len());
            }
            matching.append(&mut found);
        }
        if self.sort.is_empty() && !self.ids.is_empty() {
            matching.sort_by_key(|page| self.ids.iter().position(|id| *id == page.id.as_str()));
        } else {
            matching.sort_by(|a, b| self.order(&Row::from(a), &Row::from(b)));
        }
        let total = matching.len() + unread;
        let chosen: Vec<_> = matching
            .into_iter()
            .skip(self.offset)
            .take(self.limit)
            .collect();
        let mut media = BTreeMap::new();
        let mut used = BTreeSet::new();
        let mut linked = BTreeSet::new();
        let mut pages: Vec<_> = self
            .summaries(db, &chosen)?
            .into_iter()
            .map(|snapshot| {
                let mut page = snapshot.page;
                self.keep_requested(&mut page.fields);
                uses::collect(&snapshot.template.fields, &page.fields, &mut used);
                visit_values(
                    &snapshot.template.fields,
                    &page.fields,
                    &mut |field, value| {
                        linked.extend(linked_in(field, value));
                        let Some(value) = value.as_str() else { return };
                        for id in in_value(field, value) {
                            if let Some(item) = snapshot.media.iter().find(|m| m.id == id) {
                                media.insert(id, item.clone());
                            }
                        }
                    },
                );
                (page, snapshot.template.fields)
            })
            .collect();
        let mut items = items::resolve(db, &View::Live, used)?;
        linked.extend(items::linked_pages(&items));
        let links = published_links(db, &self.reader, &linked)?;
        for (page, fields) in &mut pages {
            follow_links(fields, &mut page.fields, &links, &View::Live);
        }
        for item in &mut items {
            follow_links(&item.definitions, &mut item.fields, &links, &View::Live);
        }
        let mut values: Vec<_> = pages
            .iter_mut()
            .map(|(page, _)| &mut page.fields)
            .chain(items.iter_mut().map(|item| &mut item.fields))
            .collect();
        audience::hide_links(db, &self.reader, &mut values)?;
        let of_items = items.iter_mut().flat_map(|item| &mut item.media);
        protected::refresh(db, media.values_mut().chain(of_items))?;
        Ok(Listing {
            pages: pages.into_iter().map(|(page, _)| page).collect(),
            total,
            offset: self.offset,
            limit: self.limit,
            media: media.into_values().collect(),
            links,
            items,
        })
    }

    fn list_items(&self, db: &mut impl Queryable, view: &ItemView) -> Result<ItemListing> {
        let names = self.compared();
        let mut found: Vec<(Fields, PublishedItem)> =
            items::of_types(db, &view.items, &self.types)?
                .into_iter()
                .map(|item| {
                    let compared = names.iter().filter_map(|name| {
                        let value = item.fields.get(*name)?;
                        Some(((*name).clone(), value.clone()))
                    });
                    (compared.collect(), item)
                })
                .collect();
        if view.hides_links {
            let mut values: Vec<_> = found.iter_mut().map(|(fields, _)| fields).collect();
            audience::hide_from_comparison(db, &view.reader, &mut values)?;
        }
        found.retain(|(fields, _)| self.matches_fields(fields));
        fn row((fields, item): &(Fields, PublishedItem)) -> Row<'_> {
            Row {
                title: &item.name,
                key: item.id.as_str(),
                fields,
            }
        }
        found.sort_by(|a, b| self.order(&row(a), &row(b)));
        let total = found.len();
        let mut items: Vec<_> = found
            .into_iter()
            .map(|(_, item)| item)
            .skip(self.offset)
            .take(self.limit)
            .collect();
        for item in &mut items {
            self.keep_requested(&mut item.fields);
        }
        Ok(ItemListing {
            reached: Reached::from(db, view, &mut items)?.0,
            items,
            total,
            offset: self.offset,
            limit: self.limit,
        })
    }
}

/// Whether only text and IDs can equal `wanted`, so that MySQL can compare them as `equals` does.
fn only_text(wanted: &str) -> bool {
    !matches!(wanted, "" | "true" | "false") && wanted.parse::<f64>().is_err()
}

/// An unset value, or a field the page's template lacks, equals only `""` or `false`.
fn equals(value: Option<&FieldValue>, wanted: &str) -> bool {
    match value {
        None => wanted.is_empty() || wanted == "false",
        Some(FieldValue::Text(text)) => text == wanted,
        Some(FieldValue::Boolean(value)) => wanted == if *value { "true" } else { "false" },
        Some(FieldValue::Number(number)) => number
            .as_f64()
            .zip(wanted.parse::<f64>().ok())
            .is_some_and(|(number, wanted)| number == wanted),
        Some(FieldValue::Ids(ids)) => ids.iter().any(|id| id == wanted),
        Some(FieldValue::Entries(entries)) => entries.is_empty() && wanted.is_empty(),
    }
}

/// Orders a set number or nonempty string against `bound`; unset values never match a range.
fn compare(value: Option<&FieldValue>, bound: &str) -> Option<Ordering> {
    match value? {
        FieldValue::Text(text) if !text.is_empty() => Some(text.as_str().cmp(bound)),
        FieldValue::Number(number) => number.as_f64()?.partial_cmp(&bound.parse::<f64>().ok()?),
        _ => None,
    }
}

#[derive(PartialEq, PartialOrd)]
enum SortKey<'a> {
    Number(f64),
    Text(&'a str),
    Boolean(bool),
}

impl Eq for SortKey<'_> {}

impl Ord for SortKey<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            _ => self.partial_cmp(other).unwrap_or(Ordering::Equal),
        }
    }
}

/// `None` for unset values, which sort last. Missing booleans are false.
fn sort_key(value: Option<&FieldValue>) -> Option<SortKey<'_>> {
    match value {
        None => None,
        Some(FieldValue::Text(text)) => (!text.is_empty()).then_some(SortKey::Text(text)),
        Some(FieldValue::Number(number)) => number.as_f64().map(SortKey::Number),
        Some(FieldValue::Boolean(value)) => Some(SortKey::Boolean(*value)),
        Some(FieldValue::Entries(_) | FieldValue::Ids(_)) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(slug: &str, template: &str, fields: serde_json::Value) -> Candidate {
        Candidate {
            audience: Audience::Public,
            id: slug.trim_matches('/').replace('/', "."),
            slug: slug.parse().unwrap(),
            title: slug.into(),
            template_id: template.into(),
            fields: serde_json::from_value(fields).unwrap(),
        }
    }

    fn slugs(query: &str, pages: &[Candidate]) -> Vec<String> {
        let query = Query::parse(Subject::Pages, query).unwrap();
        let mut found: Vec<&Candidate> = pages.iter().filter(|p| query.matches(p)).collect();
        found.sort_by(|a, b| query.order(&Row::from(*a), &Row::from(*b)));
        found.iter().map(|p| p.slug.to_string()).collect()
    }

    #[test]
    fn filters_by_path_template_and_field_values() {
        let pages = [
            page("/news", "section", serde_json::json!({})),
            page(
                "/news/a",
                "article",
                serde_json::json!({"category": "jobs", "date": "2026-03-01", "hide": true}),
            ),
            page(
                "/news/b",
                "article",
                serde_json::json!({"category": "law", "date": "2026-01-15"}),
            ),
            page(
                "/news/2025/c",
                "article",
                serde_json::json!({"category": "jobs", "date": "2025-12-31", "hide": false}),
            ),
            page(
                "/newspaper",
                "article",
                serde_json::json!({"category": "jobs"}),
            ),
        ];
        // Segment-aware: /newspaper is neither a child of nor under /news.
        assert_eq!(slugs("parent=/news", &pages), ["/news/a", "/news/b"]);
        assert_eq!(
            slugs("under=/news", &pages),
            ["/news/2025/c", "/news/a", "/news/b"]
        );
        assert_eq!(slugs("parent=/", &pages), ["/news", "/newspaper"]);
        assert_eq!(slugs("template=section", &pages), ["/news"]);
        // Repeating a field ORs its values; different fields AND.
        assert_eq!(
            slugs(
                "under=/news&field.category=jobs&field.category=law&field.date.gte=2026-01-01",
                &pages
            ),
            ["/news/a", "/news/b"]
        );
        // A missing boolean is false; ranges skip pages without the field.
        assert_eq!(
            slugs("under=/news&field.hide=false", &pages),
            ["/news/2025/c", "/news/b"]
        );
        assert_eq!(
            slugs("field.date.lt=2026-02-01", &pages),
            ["/news/2025/c", "/news/b"]
        );
    }

    #[test]
    fn sorts_numbers_numerically_with_unset_values_last() {
        let pages = [
            page("/a", "t", serde_json::json!({"order": 10})),
            page("/b", "t", serde_json::json!({"order": 9})),
            page("/c", "t", serde_json::json!({})),
            page("/d", "t", serde_json::json!({"order": 9})),
        ];
        assert_eq!(slugs("sort=field.order", &pages), ["/b", "/d", "/a", "/c"]);
        assert_eq!(
            slugs("sort=-field.order,-slug", &pages),
            ["/a", "/d", "/b", "/c"]
        );
        assert_eq!(slugs("field.order.gt=9.5", &pages), ["/a"]);
        assert_eq!(slugs("field.order=9", &pages), ["/b", "/d"]);
    }

    #[test]
    fn rejects_unknown_and_malformed_parameters() {
        for bad in [
            "tempalte=article",
            "limit=0",
            "limit=101",
            "offset=-1",
            "parent=news",
            "sort=date",
            "field.date.after=2026-01-01",
            "field.=x",
            "limit=5&limit=6",
            "type=teacher",
            "sort=name",
            "audience=everyone",
            "audience=public&audience=members",
        ] {
            assert!(Query::parse(Subject::Pages, bad).is_err(), "{bad}");
        }
        for bad in ["parent=/news", "template=article", "sort=title", "limit=0"] {
            assert!(Query::parse(Subject::Items, bad).is_err(), "{bad}");
        }
    }
}
