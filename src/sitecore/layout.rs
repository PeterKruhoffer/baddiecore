//! Reads the presentation details of an item: which renderings it places, where, and with
//! what data source. Sitecore stores them as XML in layers, each a full layout or a list of
//! changes to the layer below: standard values, the item's shared layout, and the same two
//! for its final layout.

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use uuid::{Uuid, uuid};

use super::export::{Export, FINAL_RENDERINGS, Item, RENDERINGS, parse_id};

const DEFAULT_DEVICE: Uuid = uuid!("fe5d7fdf-89c0-4d99-9aa3-b5fbd009c9f3");

/// A rendering on a page.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Rendering {
    pub(super) uid: Option<Uuid>,
    /// The rendering's definition item.
    pub(super) id: Option<Uuid>,
    pub(super) placeholder: String,
    pub(super) source: String,
    /// `name=value&…`, percent-encoded.
    pub(super) parameters: String,
    /// Whether rules or a test can show visitors something else.
    pub(super) personalized: bool,
}

/// One element of a layer. `None` leaves the value of the layer below.
#[derive(Default)]
struct Element {
    uid: Option<Uuid>,
    /// A placeholder's own settings. They hold no content, but others are placed after them.
    is_placeholder: bool,
    id: Option<Uuid>,
    placeholder: Option<String>,
    source: Option<String>,
    parameters: Option<String>,
    personalized: bool,
    deleted: bool,
    position: Option<Position>,
}

enum Position {
    First,
    Before(Uuid),
    After(Uuid),
}

#[derive(Default)]
struct Layer {
    /// Whether it changes the layer below rather than replacing it.
    is_delta: bool,
    elements: Vec<Element>,
    /// Whether another device than the default one places renderings.
    other_devices: bool,
}

#[derive(Default)]
pub(super) struct Layout {
    pub(super) renderings: Vec<Rendering>,
    pub(super) other_devices: bool,
}

/// The renderings that visitors get with the default device, or what is wrong with the XML.
pub(super) fn of_item(export: &Export, item: &Item) -> Result<Layout, String> {
    let layers = [
        export.standard_system(item, RENDERINGS),
        export.own_system(item, RENDERINGS),
        export.standard_system(item, FINAL_RENDERINGS),
        export.own_system(item, FINAL_RENDERINGS),
    ];
    resolve(layers.into_iter().flatten())
}

fn resolve<'a>(layers: impl Iterator<Item = &'a str>) -> Result<Layout, String> {
    let mut placed: Vec<(bool, Rendering)> = Vec::new();
    let mut other_devices = false;
    for xml in layers.filter(|xml| !xml.trim().is_empty()) {
        let layer = parse(xml)?;
        if !layer.is_delta {
            placed.clear();
            other_devices = false;
        }
        other_devices |= layer.other_devices;
        for element in layer.elements {
            apply(&mut placed, element);
        }
    }
    Ok(Layout {
        renderings: placed
            .into_iter()
            .filter(|(is_placeholder, _)| !is_placeholder)
            .map(|(_, rendering)| rendering)
            .collect(),
        other_devices,
    })
}

fn apply(placed: &mut Vec<(bool, Rendering)>, element: Element) {
    let find = |placed: &[(bool, Rendering)], uid: Uuid| {
        placed.iter().position(|(_, other)| other.uid == Some(uid))
    };
    let old = element.uid.and_then(|uid| find(placed, uid));
    if element.deleted {
        if let Some(old) = old {
            placed.remove(old);
        }
        return;
    }
    let is_new = old.is_none();
    let index = old.unwrap_or_else(|| {
        placed.push((element.is_placeholder, Rendering::default()));
        placed.len() - 1
    });
    let rendering = &mut placed[index].1;
    rendering.uid = element.uid;
    rendering.id = element.id.or(rendering.id);
    for (value, target) in [
        (element.placeholder, &mut rendering.placeholder),
        (element.source, &mut rendering.source),
        (element.parameters, &mut rendering.parameters),
    ] {
        if let Some(value) = value {
            *target = value;
        }
    }
    rendering.personalized |= element.personalized;
    let Some(position) = element.position else {
        return;
    };
    let moved = placed.remove(index);
    let target = match position {
        Position::First => Some(0),
        Position::Before(uid) => find(placed, uid),
        Position::After(uid) => find(placed, uid).map(|at| at + 1),
    };
    // Beside something that is gone, a new element goes last and an old one stays.
    let fallback = if is_new { placed.len() } else { index };
    placed.insert(target.unwrap_or(fallback), moved);
}

fn parse(xml: &str) -> Result<Layer, String> {
    let mut layer = Layer::default();
    let mut reader = Reader::from_str(xml);
    let mut depth = 0;
    let mut device = None;
    loop {
        let event = reader
            .read_event()
            .map_err(|e| format!("unreadable presentation details: {e}"))?;
        let (tag, opens) = match &event {
            Event::Start(tag) => (tag, true),
            Event::Empty(tag) => (tag, false),
            Event::End(_) => {
                depth -= 1;
                continue;
            }
            Event::Eof => return Ok(layer),
            _ => continue,
        };
        let name = tag.name();
        match (depth, name.as_ref()) {
            (0, _) => layer.is_delta = attribute(tag, "p:p").is_some_and(|v| v == "1"),
            (1, b"d") => device = attribute(tag, "id").as_deref().and_then(parse_id),
            (2, b"r" | b"p") => {
                if device == Some(DEFAULT_DEVICE) {
                    layer.elements.push(element(tag));
                } else {
                    layer.other_devices = true;
                }
            }
            (3, b"p:d") if device == Some(DEFAULT_DEVICE) => {
                if let Some(element) = layer.elements.last_mut() {
                    element.deleted = true;
                }
            }
            (3, b"rls") if device == Some(DEFAULT_DEVICE) && opens => {
                if let Some(element) = layer.elements.last_mut() {
                    element.personalized = true;
                }
            }
            _ => {}
        }
        if opens {
            depth += 1;
        }
    }
}

fn element(tag: &BytesStart<'_>) -> Element {
    // Full layouts write `ds`, and layers of changes `s:ds`.
    let value = |name: &str| attribute(tag, &format!("s:{name}")).or_else(|| attribute(tag, name));
    let position = if let Some(before) = attribute(tag, "p:before") {
        Some(quoted_id(&before).map_or(Position::First, Position::Before))
    } else {
        // `*[1=2]` matches nothing, which Sitecore writes for "after nothing": first.
        attribute(tag, "p:after")
            .map(|after| quoted_id(&after).map_or(Position::First, Position::After))
    };
    let filled = |name| value(name).is_some_and(|value| !value.trim().is_empty());
    Element {
        uid: value("uid").as_deref().and_then(parse_id),
        is_placeholder: tag.name().as_ref() == b"p",
        id: value("id").as_deref().and_then(parse_id),
        placeholder: value("ph"),
        source: value("ds"),
        parameters: value("par"),
        personalized: filled("cnd") || filled("mvt") || filled("test"),
        deleted: false,
        position,
    }
}

/// The GUID in a position such as `r[@uid='{…}']`.
fn quoted_id(position: &str) -> Option<Uuid> {
    parse_id(position.split('\'').nth(1)?)
}

fn attribute(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = tag.try_get_attribute(name).ok()??;
    let raw = std::str::from_utf8(&found.value).ok()?;
    // A value with a stray `&` is still worth reading.
    Some(quick_xml::escape::unescape(raw).map_or_else(|_stray| raw.to_owned(), Into::into))
}

/// The attributes of the first element in `xml`, which is how link, image and file fields
/// hold their values.
pub(super) fn first_element(xml: &str) -> Option<impl Fn(&str) -> Option<String>> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) | Event::Empty(tag) => {
                let tag = tag.into_owned();
                return Some(move |name: &str| {
                    attribute(&tag, name).filter(|value| !value.trim().is_empty())
                });
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(n: u8) -> String {
        format!("{{00000000-0000-4000-8000-0000000000{n:02}}}")
    }

    fn names(layout: &Layout) -> Vec<(String, &str)> {
        let last = |r: &Rendering| r.uid.unwrap().to_string()[34..].to_owned();
        let all = layout.renderings.iter();
        all.map(|r| (last(r), r.source.as_str())).collect()
    }

    #[test]
    fn layers_add_change_move_and_delete_renderings() {
        let device = "{FE5D7FDF-89C0-4D99-9AA3-B5FBD009C9F3}";
        let full = format!(
            "<r><d id=\"{device}\" l=\"x\"><r uid=\"{}\" id=\"{}\" ph=\"main\" ds=\"a\" par=\"x=1&amp;y=2\"/>\
             <r uid=\"{}\" ds=\"b\"/><r uid=\"{}\" ds=\"c\"/></d>\
             <d id=\"{{46D2F427-4CE5-4E1F-BA10-EF3636F43534}}\"><r uid=\"{}\"/></d></r>",
            uid(1),
            uid(9),
            uid(2),
            uid(3),
            uid(8)
        );
        let layout = resolve([full.as_str()].into_iter()).unwrap();
        assert_eq!(
            names(&layout),
            [("01".into(), "a"), ("02".into(), "b"), ("03".into(), "c")]
        );
        assert_eq!(layout.renderings[0].parameters, "x=1&y=2");
        assert_eq!(layout.renderings[0].placeholder, "main");
        assert!(layout.other_devices);

        let delta = |inside: String| {
            format!("<r xmlns:p=\"p\" xmlns:s=\"s\" p:p=\"1\"><d id=\"{device}\">{inside}</d></r>")
        };
        let changes = delta(format!(
            "<p uid=\"{3}\" p:before=\"*\"/>\
             <r uid=\"{4}\" p:after=\"p[@uid='{3}']\" s:ds=\"new\"/>\
             <r uid=\"{0}\" s:ds=\"changed\"/>\
             <r uid=\"{1}\"><p:d/></r>\
             <r uid=\"{2}\" p:before=\"r[@uid='{0}']\"/>\
             <r uid=\"{5}\" s:ds=\"last\" p:after=\"r[@uid='{1}']\"><rls><ruleset/></rls></r>",
            uid(1),
            uid(2),
            uid(3),
            uid(4),
            uid(5),
            uid(6)
        ));
        let layout = resolve([full.as_str(), "", &changes].into_iter()).unwrap();
        assert_eq!(
            names(&layout),
            [
                ("05".into(), "new"),
                ("03".into(), "c"),
                ("01".into(), "changed"),
                ("06".into(), "last"),
            ]
        );
        // What the change leaves out stays as it was.
        assert_eq!(layout.renderings[2].placeholder, "main");
        assert!(layout.renderings[3].personalized && !layout.renderings[2].personalized);

        // A full layout replaces the layers below it.
        let layout = resolve([changes.as_str(), full.as_str()].into_iter()).unwrap();
        assert_eq!(layout.renderings.len(), 3);
        assert!(resolve(["<r><d></r>"].into_iter()).is_err());
    }

    #[test]
    fn link_and_image_fields_are_read_by_attribute() {
        let link = first_element("<link text=\"R &amp; D\" linktype=\"internal\" id=\"{x}\"/>");
        let link = link.unwrap();
        assert_eq!(link("text").as_deref(), Some("R & D"));
        assert_eq!(link("anchor"), None);
        assert!(first_element("/sitecore/content/Home").is_none());
    }
}
