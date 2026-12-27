//! The page fields of every live page for everyone, one row per value, so a listing finds its
//! pages without reading them all. `live_fields` holds, for each row of `snapshots`:
//! - the template, under the name `''`;
//! - each text value and each ID of a list, under the name of its field;
//! - the value `''` under a field that is set to something else, such as a number, a long
//!   text or a list, so a listing sorted by that field knows that the table cannot tell.
//!
//! Rows go when MySQL deletes the snapshot. `snapshots.indexed` is false for a page without
//! rows, which a server from before this table publishes, and then listings do not use it.
//! Pages for members are never here; see `query` for how a listing adds them.
use std::collections::BTreeSet;

use mysql::prelude::Queryable;

use crate::{
    FieldValue, Fields, PageId, Result, SitePath, TemplateId,
    db::{Locked, db_error, parse},
    headless::PublishedPage,
};

/// The name of the row that holds a page's template.
pub(crate) const TEMPLATE: &str = "";

/// Whether the table can hold this field name.
pub(crate) fn holds_name(name: &str) -> bool {
    name.chars().count() <= 64
}

/// Whether the table can hold this value. It fits in an index.
pub(crate) fn holds_value(value: &str) -> bool {
    value.chars().count() <= 255
}

/// Adds the rows of a page whose snapshot has none, and that the caller marks as indexed.
pub(crate) fn add(
    db: &mut Locked<'_>,
    id: &PageId,
    slug: &SitePath,
    template_id: &TemplateId,
    fields: &Fields,
) -> Result<()> {
    // Listings leave out the 404 page.
    if slug.as_str() == SitePath::NOT_FOUND {
        return Ok(());
    }
    let mut rows = BTreeSet::from([(TEMPLATE, template_id.as_str())]);
    for (name, value) in fields.iter().filter(|(name, _)| holds_name(name)) {
        match value {
            FieldValue::Text(text) if text.is_empty() => {}
            FieldValue::Entries(entries) if entries.is_empty() => {}
            FieldValue::Text(text) if holds_value(text) => {
                rows.insert((name, text));
            }
            FieldValue::Ids(ids) => {
                rows.insert((name, ""));
                let ids = ids.iter().filter(|id| holds_value(id));
                rows.extend(ids.map(|id| (name.as_str(), id.as_str())));
            }
            FieldValue::Text(_)
            | FieldValue::Boolean(_)
            | FieldValue::Number(_)
            | FieldValue::Entries(_) => {
                rows.insert((name, ""));
            }
        }
    }
    let rows: Vec<_> = rows.into_iter().collect();
    // MySQL takes at most 65,535 values in one statement.
    for rows in rows.chunks(10_000) {
        let marks = vec!["(?,?,?)"; rows.len()].join(",");
        let values: Vec<&str> = rows
            .iter()
            .flat_map(|(name, value)| [name, value, id.as_str()])
            .collect();
        db.exec_drop(
            format!("INSERT INTO live_fields(name,value,page_id) VALUES {marks}"),
            values,
        )
        .map_err(db_error)?;
    }
    Ok(())
}

/// Adds the rows of the pages that have none: all of them the first time, and later those
/// that a server from before this table published.
pub(crate) fn add_missing(db: &mut Locked<'_>) -> Result<()> {
    let ids: Vec<String> = db
        .query("SELECT page_id FROM snapshots WHERE indexed=FALSE")
        .map_err(db_error)?;
    for id in ids {
        let raw: String = db
            .exec_first(
                "SELECT JSON_EXTRACT(summary, '$.page') FROM snapshots WHERE page_id=?",
                (&id,),
            )
            .map_err(db_error)?
            .expect("the caller holds the lock");
        let page: PublishedPage = parse(&raw)?;
        add(db, &page.id, &page.slug, &page.template_id, &page.fields)?;
        db.exec_drop("UPDATE snapshots SET indexed=TRUE WHERE page_id=?", (id,))
            .map_err(db_error)?;
    }
    Ok(())
}
