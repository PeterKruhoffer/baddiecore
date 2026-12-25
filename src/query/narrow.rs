//! Which pages for everyone a listing has to read, as `live_fields` tells. What stays out
//! cannot be on the requested page of the listing; `Query::matches` and `Query::order` still
//! decide about what is read, so a listing answers the same without this.
use std::collections::BTreeSet;

use mysql::prelude::Queryable;

use super::{Query, SortBy, only_text};
use crate::{Result, SitePath, db::db_error, live_fields};

/// With at most this many matching pages, reading them all costs less than finding the first ones.
const READ_ALL: usize = 1000;

/// SQL with the values of its marks.
#[derive(Default)]
pub(super) struct Sql {
    pub(super) text: String,
    pub(super) params: Vec<String>,
}

impl Sql {
    fn add(&mut self, text: &str, params: impl IntoIterator<Item = impl ToString>) {
        self.text.push_str(text);
        self.params
            .extend(params.into_iter().map(|param| param.to_string()));
    }
}

pub(super) struct Narrowed {
    /// Conditions on `snapshots`, each starting with AND.
    pub(super) within: Sql,
    /// The number of matching pages for everyone, when `within` keeps only the first of them.
    pub(super) total: Option<usize>,
}

/// A filter on the rows of one name, such as `value>=?`.
struct Test<'a> {
    name: &'a str,
    sql: String,
    values: Vec<String>,
}

impl<'a> Test<'a> {
    fn any(name: &'a str, values: Vec<String>) -> Self {
        let marks = vec!["?"; values.len()].join(",");
        Self {
            name,
            sql: format!("value IN ({marks})"),
            values,
        }
    }
}

/// Adds a condition for each test on the page of `row`.
fn require<'a>(sql: &mut Sql, row: &str, tests: impl IntoIterator<Item = &'a Test<'a>>) {
    for test in tests {
        let condition = format!(
            " AND EXISTS(SELECT 1 FROM live_fields f WHERE f.page_id={row}.page_id AND f.name=? AND f.{})",
            test.sql
        );
        sql.add(&condition, [test.name]);
        sql.add("", &test.values);
    }
}

fn keep(within: &mut Sql, test: &Test<'_>) {
    let condition = format!(
        " AND page_id IN (SELECT page_id FROM live_fields WHERE name=? AND {})",
        test.sql
    );
    within.add(&condition, [test.name]);
    within.add("", &test.values);
}

impl Query {
    /// `None` when the table cannot help, or misses pages.
    pub(super) fn narrowed(&self, db: &mut impl Queryable) -> Result<Option<Narrowed>> {
        if !self.ids.is_empty() {
            return Ok(None);
        }
        // Whether the table can tell everything that `matches` and `order` decide.
        let mut exact = true;
        // The fields that it must hold completely for that.
        let mut complete = BTreeSet::new();
        let mut equal = Vec::new();
        for (name, wanted) in &self.equals {
            let held = |value: &String| only_text(value) && live_fields::holds_value(value);
            if live_fields::holds_name(name) && wanted.iter().all(held) {
                equal.push(Test::any(name, wanted.clone()));
            } else {
                exact = false;
            }
        }
        if !self.templates.is_empty() {
            let ids = self.templates.iter().map(ToString::to_string).collect();
            equal.push(Test::any(live_fields::TEMPLATE, ids));
        }
        let mut ranges = Vec::new();
        for (name, op, bound) in &self.ranges {
            // A number is compared with numbers too, which the table does not hold.
            if live_fields::holds_name(name) && bound.parse::<f64>().is_err() {
                complete.insert(name);
                ranges.push(Test {
                    name,
                    sql: format!("value{}?", op.sql()),
                    values: vec![bound.clone()],
                });
            } else {
                exact = false;
            }
        }
        match self.sort.first() {
            Some((SortBy::Field(name), _)) => {
                exact &= live_fields::holds_name(name);
                complete.insert(name);
            }
            Some((SortBy::Title, _)) => exact = false,
            Some((SortBy::Slug, _)) | None => {}
        }
        if equal.is_empty() && !exact {
            return Ok(None);
        }

        let mut path = Sql::default();
        path.add("s.slug<>?", [SitePath::NOT_FOUND]);
        for parent in self.under.iter().chain(&self.parent) {
            let (from, to) = parent.below();
            path.add(" AND s.slug>? AND s.slug<?", [from, to]);
        }
        if let Some(parent) = &self.parent {
            let start = parent.below().0.len() + 1;
            path.add(&format!(" AND LOCATE('/',s.slug,{start})=0"), [""; 0]);
        }

        let mut facts = Sql::default();
        facts.add(
            "SELECT EXISTS(SELECT 1 FROM snapshots WHERE indexed=FALSE)",
            [""; 0],
        );
        if complete.is_empty() {
            facts.add(",FALSE", [""; 0]);
        } else {
            let marks = vec!["?"; complete.len()].join(",");
            facts.add(
                &format!(",EXISTS(SELECT 1 FROM live_fields WHERE name IN ({marks}) AND value='')"),
                complete,
            );
        }
        // `hide_from_comparison` may change a path, also one after a space, when there
        // are pages to hide, and it changes rich text.
        let compared = self.compared();
        if compared.is_empty() {
            facts.add(",FALSE", [""; 0]);
        } else {
            let marks = vec!["?"; compared.len()].join(",");
            let condition = format!(
                ",EXISTS(SELECT 1 FROM live_fields WHERE name IN ({marks}) AND (value>='/' AND value<'0' OR value>'' AND value<'!')) AND EXISTS(SELECT 1 FROM member_snapshots) \
                 OR EXISTS(SELECT 1 FROM live_fields WHERE name IN ({marks}) AND value>='{{' AND value<'|')"
            );
            facts.add(&condition, compared.iter().chain(&compared));
        }
        if exact {
            self.count(&mut facts, &path, &equal, &ranges);
        } else {
            facts.add(",0", [""; 0]);
        }
        let (missing_pages, incomplete, hides, total): (bool, bool, bool, usize) = db
            .exec_first(facts.text, facts.params)
            .map_err(db_error)?
            .expect("one row");
        if missing_pages {
            return Ok(None);
        }
        let incomplete = incomplete || hides;

        let mut within = Sql::default();
        for test in &equal {
            keep(&mut within, test);
        }
        let last = self.offset.saturating_add(self.limit);
        if exact
            && !incomplete
            && total > READ_ALL
            && last < total
            && let Some(cut) = self.cut(db, &path, &equal, &ranges, last)?
        {
            within.add(&cut.text, cut.params);
            return Ok(Some(Narrowed {
                within,
                total: Some(total),
            }));
        }
        for test in ranges.iter().filter(|_| !incomplete) {
            keep(&mut within, test);
        }
        Ok(Some(Narrowed {
            within,
            total: None,
        }))
    }

    /// Adds the number of matching pages to a list of selected values.
    fn count(&self, facts: &mut Sql, path: &Sql, equal: &[Test<'_>], ranges: &[Test<'_>]) {
        let everywhere = self.under.is_none() && self.parent.is_none();
        let tests = || equal.iter().chain(ranges);
        match tests().next() {
            // Its rows are pages. A list can hold two of several wanted values, and then not.
            Some(first)
                if everywhere
                    && (first.values.len() == 1 || first.name == live_fields::TEMPLATE) =>
            {
                let count = format!(
                    ",(SELECT COUNT(*) FROM live_fields p WHERE p.name=? AND p.{}",
                    first.sql
                );
                facts.add(&count, [first.name]);
                facts.add("", &first.values);
                require(facts, "p", tests().skip(1));
            }
            _ => {
                let count = format!(",(SELECT COUNT(*) FROM snapshots s WHERE {}", path.text);
                facts.add(&count, &path.params);
                require(facts, "s", tests());
            }
        }
        facts.add(")", [""; 0]);
    }

    /// A condition that keeps the first `last` matching pages, and those that sort level with
    /// the last of them, because the next sort key decides between these. `None` when fewer
    /// pages set the field that the listing is sorted by.
    fn cut(
        &self,
        db: &mut impl Queryable,
        path: &Sql,
        equal: &[Test<'_>],
        ranges: &[Test<'_>],
        last: usize,
    ) -> Result<Option<Sql>> {
        let first = self.sort.first();
        let (direction, before) = match first {
            Some((_, true)) => ("DESC", ">="),
            _ => ("ASC", "<="),
        };
        let field = match first {
            Some((SortBy::Field(name), _)) => Some(name.as_str()),
            _ => None,
        };
        // Ranges on that field go in the same condition, so MySQL starts reading there.
        let (own, other): (Vec<_>, Vec<_>) =
            ranges.iter().partition(|test| Some(test.name) == field);
        // STRAIGHT_JOIN keeps MySQL reading in this order, so it can stop at the last page.
        let mut sql = Sql::default();
        let sorted = if let Some(name) = field {
            sql.add(
                "SELECT STRAIGHT_JOIN p.value FROM live_fields p FORCE INDEX(PRIMARY) WHERE p.name=?",
                [name],
            );
            for test in &own {
                sql.add(&format!(" AND p.{}", test.sql), &test.values);
            }
            require(&mut sql, "p", equal.iter().chain(other));
            if self.under.is_some() || self.parent.is_some() {
                let condition = format!(
                    " AND EXISTS(SELECT 1 FROM snapshots s WHERE s.page_id=p.page_id AND {})",
                    path.text
                );
                sql.add(&condition, &path.params);
            }
            "p.value"
        } else {
            let from = "SELECT STRAIGHT_JOIN s.slug FROM snapshots s FORCE INDEX(slug) WHERE ";
            sql.add(&format!("{from}{}", path.text), &path.params);
            require(&mut sql, "s", equal.iter().chain(other));
            "s.slug"
        };
        let nth = last - 1;
        sql.add(
            &format!(" ORDER BY {sorted} {direction} LIMIT 1 OFFSET {nth}"),
            [""; 0],
        );
        let Some(value) = db
            .exec_first::<String, _, _>(sql.text, sql.params)
            .map_err(db_error)?
        else {
            return Ok(None);
        };
        let mut cut = Sql::default();
        if let Some(name) = field {
            let mut test = Test {
                name,
                sql: format!("value{before}?"),
                values: vec![value],
            };
            for range in own {
                test.sql.push_str(&format!(" AND {}", range.sql));
                test.values.extend(range.values.iter().cloned());
            }
            keep(&mut cut, &test);
        } else {
            cut.add(&format!(" AND slug{before}?"), [value]);
        }
        Ok(Some(cut))
    }
}
