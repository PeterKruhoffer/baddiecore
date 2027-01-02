//! The values of fields, from the text that Sitecore stores for them.

use std::io::{Seek, Write};

use uuid::Uuid;

use crate::{
    FieldValue, Fields, SelectOption,
    dates::{civil_from_days, days_from_civil, is_date},
    html,
};

use super::{
    Converter,
    export::{Item, parse_id, parse_ids},
    mapping::{FieldRule, Kind, Ordered, TimeZone},
    paths::page_id,
    report::{Severity, shorten},
};

impl<'a, W: Write + Seek> Converter<'a, W> {
    /// Converts the fields of `item` that have a rule, and reports the others with a value.
    /// `group` names the group field that the result is an entry of.
    pub(super) fn fields(
        &mut self,
        owner: &(&'static str, String),
        group: Option<&str>,
        item: &'a Item,
        rules: &'a Ordered<FieldRule>,
        known: &mut Vec<&'a str>,
        at: &str,
    ) -> Fields {
        let mut fields = Fields::new();
        for (name, rule) in &rules.0 {
            known.push(name);
            if rule.skip {
                continue;
            }
            let raw = match self.export.value(item, name) {
                Some(raw) if !raw.trim().is_empty() => raw,
                _ => continue,
            };
            self.field(owner, group, rule, raw, at, name, &mut fields);
        }
        for name in self.export.filled(item) {
            if !known.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                let template = self.template_name(item);
                self.lose(
                    format!("field {name} of {template}, which has no mapping"),
                    at,
                );
            }
        }
        fields
    }

    /// Adds the value of one field to `fields`, or reports why it cannot.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn field(
        &mut self,
        owner: &(&'static str, String),
        group: Option<&str>,
        rule: &FieldRule,
        raw: &str,
        at: &str,
        name: &str,
        fields: &mut Fields,
    ) {
        let Some(kind) = rule.kind else { return };
        let at = format!("{at}, {name}");
        let trimmed = raw.trim();
        let value = match kind {
            Kind::Text => {
                let line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                Some(FieldValue::Text(line))
            }
            Kind::Textarea => Some(FieldValue::Text(trimmed.to_owned())),
            Kind::Richtext => self.richtext(raw, &at).map(FieldValue::Text),
            Kind::Boolean => Some(FieldValue::Boolean(
                trimmed == "1" || trimmed.eq_ignore_ascii_case("true"),
            )),
            Kind::Number => match trimmed.parse() {
                Ok(number) => Some(FieldValue::Number(number)),
                Err(_) => {
                    self.lose("value that is not a number", format!("{at}: {trimmed}"));
                    None
                }
            },
            Kind::Date => match local_date(trimmed, self.mapping.time_zone) {
                Some((date, time)) => {
                    if time != "00:00" {
                        self.change("time of day", format!("{at}: {date} {time}"));
                    }
                    Some(date.into())
                }
                // Sitecore writes the year 1 for "no date".
                None if trimmed.starts_with("0001") => None,
                None => {
                    self.lose("value that is not a date", format!("{at}: {trimmed}"));
                    None
                }
            },
            Kind::Media | Kind::File => {
                let stored = self.field_media(raw, &at, "file");
                match stored {
                    Some(stored) if stored.is_image == (kind == Kind::Media) => {
                        Some(stored.id.as_str().into())
                    }
                    Some(stored) => {
                        let wanted = if stored.is_image { "a PDF" } else { "an image" };
                        self.lose(
                            format!("file in a field that takes {wanted}"),
                            format!("{at}: {}", stored.path),
                        );
                        None
                    }
                    None => None,
                }
            }
            Kind::Url | Kind::Page => {
                let (value, text) = self.link(raw, kind, &at);
                if let Some(text) = text {
                    match &rule.text {
                        Some(name) => {
                            fields.insert(name.clone(), text.into());
                        }
                        None => self.change("link text", format!("{at}: {text}")),
                    }
                }
                value.map(FieldValue::Text)
            }
            Kind::Pages => {
                let mut ids: Vec<String> = Vec::new();
                for id in parse_ids(raw) {
                    if let Some(path) = self.pages.get(&id) {
                        let page = page_id(id, path);
                        if !ids.contains(&page) {
                            ids.push(page);
                        }
                    } else {
                        self.lose_reference(id, &at);
                    }
                }
                (!ids.is_empty()).then_some(FieldValue::Ids(ids))
            }
            Kind::Item | Kind::Items => {
                let mut ids: Vec<String> = Vec::new();
                for id in parse_ids(raw) {
                    let Some(kind) = self.items.get(&id).copied() else {
                        self.lose_reference(id, &at);
                        continue;
                    };
                    let accepted = self.defined(owner, group, &rule.name);
                    if let Some(accepted) = accepted.map(|field| &mut field.item_types)
                        && !accepted.contains(kind)
                    {
                        accepted.push(kind.clone());
                        accepted.sort();
                    }
                    if !ids.contains(&id.to_string()) {
                        ids.push(id.to_string());
                    }
                }
                if ids.is_empty() && parse_ids(raw).is_empty() {
                    self.lose("value that names no item", format!("{at}: {trimmed}"));
                }
                match kind {
                    _ if ids.is_empty() => None,
                    Kind::Items => Some(FieldValue::Ids(ids)),
                    _ => {
                        for extra in ids.iter().skip(1) {
                            self.lose("item after the first", format!("{at}: {extra}"));
                        }
                        ids.into_iter().next().map(FieldValue::Text)
                    }
                }
            }
            Kind::Select => {
                // A list that holds IDs is still clearer by name.
                let id = parse_id(trimmed).and_then(|id| self.export.get(id));
                let value = id.map_or(trimmed, |item| item.name()).to_owned();
                let options = self.defined(owner, group, &rule.name);
                if let Some(options) = options.map(|field| &mut field.options)
                    && !options.iter().any(|option| option.value == value)
                {
                    options.push(SelectOption {
                        value: value.clone(),
                        label: value.clone(),
                    });
                    options.sort_by(|a, b| a.value.cmp(&b.value));
                }
                Some(value.into())
            }
        };
        let Some(value) = value else { return };
        if fields.contains_key(&rule.name) {
            let what = "second value for one field";
            self.lose(what, format!("{at}: {}", shorten(trimmed)));
            return;
        }
        fields.insert(rule.name.clone(), value);
    }

    pub(super) fn lose_reference(&mut self, id: Uuid, at: &str) {
        let (what, target) = match self.export.get(id) {
            Some(item) => (
                "reference to something that is not in the package",
                item.path.clone(),
            ),
            None => ("reference to an item the export lacks", id.to_string()),
        };
        self.lose(what, format!("{at}: {target}"));
    }

    fn richtext(&mut self, raw: &str, at: &str) -> Option<String> {
        let mut dead = Vec::new();
        let (document, losses) = html::to_richtext(raw, &mut |href| {
            let (target, note) = self.address(href);
            dead.extend(note);
            target
        });
        for address in dead {
            self.lose(
                "link to a page that is not in the package",
                format!("{at}: {address}"),
            );
        }
        // Sitecore's rules, for one, are elements without text, so all of the value is gone.
        if document.is_none() && losses.iter().any(|loss| loss.what.starts_with("element ")) {
            self.lose("markup without text", format!("{at}: {}", shorten(raw)));
            return None;
        }
        for loss in losses {
            let mut what = loss.what;
            let mut line = match loss.detail.as_str() {
                "" => at.to_owned(),
                detail => format!("{at}: {detail}"),
            };
            if what == "image" {
                // Editors can place the image themselves once it is in the library.
                let source = loss.detail.split(" (").next().unwrap_or_default();
                let stored = self.media_at(source).and_then(|id| self.stored(id, ""));
                if let Some(draft) = stored.and_then(|s| self.drafts.get(&s.id)) {
                    what = "image in text (the file is in the media library)".into();
                    line = format!("{at}: {} in {}", draft.filename, draft.folder);
                } else {
                    what = "image in text (no file)".into();
                }
            }
            let severity = if loss.content {
                Severity::Content
            } else {
                Severity::Styling
            };
            self.report.lose(severity, what, line);
        }
        document
    }
}

/// The calendar date and time of day in `zone` for a Sitecore date such as
/// `20261223T230000Z`. Older values have no `Z` and are local already.
pub(super) fn local_date(value: &str, zone: TimeZone) -> Option<(String, String)> {
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = value.get(range)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let (year, month, day) = (number(0..4)?, number(4..6)?, number(6..8)?);
    let (hour, minute) = match value.get(8..9) {
        None => (0, 0),
        Some("T") => (number(9..11)?, number(11..13)?),
        Some(_) => return None,
    };
    let mut minutes = days_from_civil(year, month, day) * 1440 + hour * 60 + minute;
    if value.ends_with(['Z', 'z']) && zone == TimeZone::CentralEurope {
        // Summer time runs from 01:00 UTC on the last Sunday of March to that of October.
        let last_sunday = |month| {
            let last = days_from_civil(year, month, 31);
            (last - (last + 4).rem_euclid(7)) * 1440 + 60
        };
        let summer = (last_sunday(3)..last_sunday(10)).contains(&minutes);
        minutes += if summer { 120 } else { 60 };
    }
    let (days, time) = (minutes.div_euclid(1440), minutes.rem_euclid(1440));
    let (year, month, day) = civil_from_days(days);
    let date = format!("{year:04}-{month:02}-{day:02}");
    let valid = is_date(&date) && year > 1;
    // A day that does not exist, such as 20260231, would come back as another one.
    let exists = civil_from_days(days_from_civil(number(0..4)?, number(4..6)?, number(6..8)?))
        == (number(0..4)?, number(4..6)?, number(6..8)?);
    (valid && exists).then(|| (date, format!("{:02}:{:02}", time / 60, time % 60)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_calendar_of_the_time_zone() {
        for (value, utc, copenhagen) in [
            ("20261223T230000Z", "2026-12-23 23:00", "2026-12-24 00:00"),
            ("20260630T220000Z", "2026-06-30 22:00", "2026-07-01 00:00"),
            // The hours around the changes of 2026-03-29 and 2026-10-25.
            ("20260329T005900Z", "2026-03-29 00:59", "2026-03-29 01:59"),
            ("20260329T010000Z", "2026-03-29 01:00", "2026-03-29 03:00"),
            ("20261025T005900Z", "2026-10-25 00:59", "2026-10-25 02:59"),
            ("20261025T010000Z", "2026-10-25 01:00", "2026-10-25 02:00"),
            ("20241231T233000Z", "2024-12-31 23:30", "2025-01-01 00:30"),
            ("20240229T120000", "2024-02-29 12:00", "2024-02-29 12:00"),
            ("20260704", "2026-07-04 00:00", "2026-07-04 00:00"),
        ] {
            for (zone, expected) in [(TimeZone::Utc, utc), (TimeZone::CentralEurope, copenhagen)] {
                let (date, time) = local_date(value, zone).unwrap();
                assert_eq!(format!("{date} {time}"), expected, "{value}");
            }
        }
        for bad in [
            "",
            "tomorrow",
            "20260231T000000Z",
            "2026-07-04",
            "00010101T000000Z",
        ] {
            assert!(local_date(bad, TimeZone::CentralEurope).is_none(), "{bad}");
        }
    }
}
