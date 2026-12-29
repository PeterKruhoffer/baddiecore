//! Converts HTML from another CMS to the rich text Baddiecore stores. Rich text holds less
//! than HTML can say, so everything the result leaves out is returned beside it.
//!
//! Browsers repair broken markup by long rules. This reads what editors in a CMS produce:
//! unclosed `p`, `li` and table cells, stray end tags, and tags that overlap.

mod tables;

use quick_xml::escape::resolve_html5_entity;
use serde_json::{Map, Value, json};

/// Something the rich text does not hold.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    /// Whether a reader misses something, rather than sees it styled differently.
    pub content: bool,
    /// What kind of thing it is, such as `image` or `style color`.
    pub what: String,
    /// Which one, such as the image's address. Empty for styling.
    pub detail: String,
}

/// Where a link of the old site goes in the new one.
pub enum Target {
    /// An address that rich text accepts.
    To(String),
    /// A page, so that the link follows it when it moves.
    Page { id: String, address: String },
    /// Nowhere; the link's text stays without a link.
    Nowhere,
}

/// Elements deeper than this are read as if their tags were not there.
const MAX_DEPTH: usize = 100;
/// `richtext::validate` refuses nodes below this depth.
const MAX_RICHTEXT_DEPTH: usize = 20;

/// Returns the rich text document, or `None` when `html` has no text, and what it leaves out.
/// `link` decides where each `href` goes.
pub fn to_richtext(
    html: &str,
    link: &mut dyn FnMut(&str) -> Target,
) -> (Option<String>, Vec<Loss>) {
    let nodes = parse(html);
    let mut converter = Converter {
        link,
        losses: Vec::new(),
    };
    let blocks = converter.blocks(&nodes, &Marks::default(), 1);
    let document =
        (!blocks.is_empty()).then(|| json!({"type": "doc", "content": blocks}).to_string());
    (document, converter.losses)
}

/// The text of `html` without markup, for a field that holds plain text.
pub fn to_text(html: &str) -> String {
    fn collect(nodes: &[Node], text: &mut String) {
        for node in nodes {
            match node {
                Node::Text(part) => text.push_str(part),
                Node::Element(element) => {
                    if is_dropped(&element.name) {
                        continue;
                    }
                    let separate = element.name == "br" || is_block(&element.name);
                    if separate {
                        text.push('\n');
                    }
                    collect(&element.children, text);
                    if separate {
                        text.push('\n');
                    }
                }
            }
        }
    }
    let mut text = String::new();
    collect(&parse(html), &mut text);
    let lines = text
        .lines()
        .map(|line| line.split_ascii_whitespace().collect::<Vec<_>>().join(" "));
    lines
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

enum Node {
    Text(String),
    Element(Element),
}

struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
}

impl Element {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Elements that start a new line and end an open paragraph.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "center"
            | "dd"
            | "details"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "caption"
            | "ul"
    )
}

/// Elements whose content is not text for readers, or has no place in rich text.
fn is_dropped(name: &str) -> bool {
    matches!(
        name,
        "audio"
            | "canvas"
            | "embed"
            | "head"
            | "iframe"
            | "math"
            | "noscript"
            | "object"
            | "script"
            | "select"
            | "style"
            | "svg"
            | "template"
            | "textarea"
            | "title"
            | "video"
    )
}

/// Whether the start of `next` ends an open `open`, whose end tag HTML lets authors omit.
fn ends(next: &str, open: &str) -> bool {
    match open {
        "p" => is_block(next),
        "li" => next == "li",
        "dt" | "dd" => matches!(next, "dt" | "dd"),
        "td" | "th" => matches!(next, "td" | "th" | "tr" | "tbody" | "thead" | "tfoot"),
        "tr" => matches!(next, "tr" | "tbody" | "thead" | "tfoot"),
        "tbody" | "thead" | "tfoot" => matches!(next, "tbody" | "thead" | "tfoot"),
        _ => false,
    }
}

/// Elements that an omitted end tag, or a stray one, never reaches out of.
fn is_scope(name: &str) -> bool {
    matches!(name, "table" | "td" | "th")
}

fn parse(html: &str) -> Vec<Node> {
    // The last element is the innermost open one. The first stands for the document.
    let mut open = vec![Element {
        name: String::new(),
        attributes: Vec::new(),
        children: Vec::new(),
    }];
    fn close(open: &mut Vec<Element>) {
        if open.len() > 1
            && let Some(element) = open.pop()
            && let Some(parent) = open.last_mut()
        {
            parent.children.push(Node::Element(element));
        }
    }
    let mut rest = html;
    while !rest.is_empty() {
        let Some(start) = rest.find('<') else {
            push_text(&mut open, rest);
            break;
        };
        push_text(&mut open, &rest[..start]);
        rest = &rest[start..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        if let Some(tag) = rest.strip_prefix("</")
            && tag.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            let end = tag.find('>').unwrap_or(tag.len());
            let name = tag[..end].trim().to_ascii_lowercase();
            rest = tag.get(end + 1..).unwrap_or("");
            let found = open.iter().rposition(|element| element.name == name);
            let scope = open.iter().rposition(|element| is_scope(&element.name));
            if let Some(at) = found.filter(|at| {
                *at > 0
                    && (scope.is_none_or(|scope| *at >= scope)
                        || matches!(name.as_str(), "table" | "tr" | "tbody" | "thead" | "tfoot"))
            }) {
                while open.len() > at {
                    close(&mut open);
                }
            }
            continue;
        }
        let Some((name, attributes, closed, after)) = start_tag(rest) else {
            // A lone `<`, as in "a < b".
            push_text(&mut open, "<");
            rest = &rest[1..];
            continue;
        };
        rest = after;
        // An unclosed element ends where one starts that cannot be inside it, whatever
        // formatting is still open between them.
        while let Some(at) = open.iter().rposition(|element| ends(&name, &element.name)) {
            let blocked = open[at + 1..].iter().any(|element| {
                is_scope(&element.name) || matches!(element.name.as_str(), "ul" | "ol" | "dl")
            });
            if blocked {
                break;
            }
            while open.len() > at {
                close(&mut open);
            }
        }
        if matches!(name.as_str(), "script" | "style" | "textarea" | "title") {
            // Markup in these is text up to their own end tag.
            let end = find_end(rest, &name).unwrap_or(rest.len());
            let children = vec![Node::Text(rest[..end].to_owned())];
            rest = &rest[end..];
            if let Some(parent) = open.last_mut() {
                parent.children.push(Node::Element(Element {
                    name,
                    attributes,
                    children,
                }));
            }
            continue;
        }
        let alone = is_void(&name) || closed || open.len() > MAX_DEPTH;
        open.push(Element {
            name,
            attributes,
            children: Vec::new(),
        });
        if alone {
            close(&mut open);
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().map(|root| root.children).unwrap_or_default()
}

fn push_text(open: &mut [Element], raw: &str) {
    if raw.is_empty() {
        return;
    }
    if let Some(parent) = open.last_mut() {
        let text = decode(raw);
        match parent.children.last_mut() {
            Some(Node::Text(before)) => before.push_str(&text),
            _ => parent.children.push(Node::Text(text)),
        }
    }
}

fn find_end(html: &str, name: &str) -> Option<usize> {
    html.match_indices("</").map(|(at, _)| at).find(|at| {
        html.as_bytes()
            .get(at + 2..at + 2 + name.len())
            .is_some_and(|tag| tag.eq_ignore_ascii_case(name.as_bytes()))
    })
}

type Tag<'a> = (String, Vec<(String, String)>, bool, &'a str);

/// Reads a start tag: its name, its attributes, whether it closes itself, and what follows.
fn start_tag(html: &str) -> Option<Tag<'_>> {
    let inside = html.strip_prefix('<')?;
    if !inside.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let ends_name = |c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/');
    let end = inside.find(ends_name).unwrap_or(inside.len());
    let name = inside[..end].to_ascii_lowercase();
    let mut rest = &inside[end..];
    let mut attributes: Vec<(String, String)> = Vec::new();
    loop {
        rest = rest.trim_ascii_start();
        if rest.is_empty() {
            return Some((name, attributes, false, rest));
        }
        if let Some(after) = rest.strip_prefix('>') {
            return Some((name, attributes, false, after));
        }
        if let Some(after) = rest.strip_prefix('/') {
            if let Some(after) = after.strip_prefix('>') {
                return Some((name, attributes, true, after));
            }
            rest = after;
            continue;
        }
        // The first character belongs to the name whatever it is, so this always advances.
        let end = rest
            .char_indices()
            .skip(1)
            .find(|(_, c)| ends_name(*c) || *c == '=')
            .map_or(rest.len(), |(at, _)| at);
        let key = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_ascii_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_ascii_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
            if let Some(quote) = quote {
                let end = after[1..].find(quote).map_or(after.len(), |at| at + 1);
                value = &after[1..end];
                rest = after.get(end + 1..).unwrap_or("");
            } else {
                let end = after
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .unwrap_or(after.len());
                value = &after[..end];
                rest = &after[end..];
            }
        }
        if !attributes.iter().any(|(existing, _)| *existing == key) {
            attributes.push((key, decode(value)));
        }
    }
}

/// Replaces character references. One that names nothing stays as written.
fn decode(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        // The longest name has 31 characters.
        let name = rest
            .bytes()
            .take(40)
            .position(|b| b == b';')
            .map(|end| &rest[1..end]);
        let numeric = name.and_then(|name| name.strip_prefix('#')).and_then(|n| {
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            windows_1252(code).or_else(|| char::from_u32(code).filter(|c| *c != '\0'))
        });
        if let (Some(name), Some(character)) = (name, numeric) {
            text.push(character);
            rest = &rest[name.len() + 2..];
        } else if let Some((name, found)) =
            name.and_then(|name| Some((name, resolve_html5_entity(name)?)))
        {
            text.push_str(found);
            rest = &rest[name.len() + 2..];
        } else {
            text.push('&');
            rest = &rest[1..];
        }
    }
    text.push_str(rest);
    text
}

/// HTML reads references to these control codes as Windows-1252, as Word writes them.
fn windows_1252(code: u32) -> Option<char> {
    const CHARACTERS: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    let index = code.checked_sub(0x80).filter(|index| *index < 32)?;
    CHARACTERS.chars().nth(index as usize)
}

/// The formatting around a piece of text.
#[derive(Clone, Default)]
struct Marks {
    link: Option<Map<String, Value>>,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    /// Whether spaces and line breaks count, as in `pre`.
    preserve: bool,
}

impl Marks {
    fn to_json(&self) -> Vec<Value> {
        let mut marks = Vec::new();
        if let Some(attributes) = &self.link {
            marks.push(json!({"type": "link", "attrs": attributes}));
        }
        for (set, name) in [
            (self.bold, "bold"),
            (self.italic, "italic"),
            (self.underline, "underline"),
            (self.strike, "strike"),
        ] {
            if set {
                marks.push(json!({"type": name}));
            }
        }
        marks
    }
}

struct Converter<'a> {
    link: &'a mut dyn FnMut(&str) -> Target,
    losses: Vec<Loss>,
}

impl Converter<'_> {
    fn lose(&mut self, content: bool, what: impl Into<String>, detail: impl Into<String>) {
        self.losses.push(Loss {
            content,
            what: what.into(),
            detail: detail.into(),
        });
    }

    /// Converts `nodes` to blocks that sit `depth` levels into the document.
    fn blocks(&mut self, nodes: &[Node], marks: &Marks, depth: usize) -> Vec<Value> {
        let mut blocks = Vec::new();
        let mut line = Vec::new();
        self.collect(nodes, marks, depth, &mut line, &mut blocks);
        flush(&mut line, &mut blocks);
        blocks
    }

    /// Adds inline content to `line`. A block element ends the line, so text around it
    /// becomes paragraphs of its own, also when the block is inside formatting or a link.
    fn collect(
        &mut self,
        nodes: &[Node],
        marks: &Marks,
        depth: usize,
        line: &mut Vec<Value>,
        blocks: &mut Vec<Value>,
    ) {
        for node in nodes {
            match node {
                Node::Text(text) => push_line_text(line, text, marks),
                Node::Element(element) => self.element(element, marks, depth, line, blocks),
            }
        }
    }

    fn element(
        &mut self,
        element: &Element,
        marks: &Marks,
        depth: usize,
        line: &mut Vec<Value>,
        blocks: &mut Vec<Value>,
    ) {
        let name = element.name.as_str();
        if is_dropped(name) {
            let source = ["src", "data", "href"]
                .iter()
                .find_map(|key| element.attribute(key))
                .map(str::to_owned)
                .or_else(|| source_of(&element.children))
                .unwrap_or_else(|| excerpt(&to_plain(&element.children)));
            let visible = !matches!(name, "head" | "style" | "title" | "template");
            self.lose(visible, name, source);
            return;
        }
        let mut marks = marks.clone();
        self.attributes(element, &mut marks);
        match name {
            "br" => {
                line.push(json!({"type": "hardBreak"}));
                return;
            }
            "wbr" => return,
            "img" => {
                let source = element.attribute("src").unwrap_or_default();
                let detail = match element.attribute("alt").unwrap_or_default().trim() {
                    "" => source.to_owned(),
                    alt => format!("{source} ({alt})"),
                };
                self.lose(true, "image", detail);
                return;
            }
            "hr" => {
                self.lose(false, "dividing line", "");
                flush(line, blocks);
                return;
            }
            "input" => {
                self.lose(
                    true,
                    "form field",
                    element.attribute("name").unwrap_or_default(),
                );
                return;
            }
            "b" | "strong" => marks.bold = true,
            "i" | "em" | "cite" | "dfn" | "var" => marks.italic = true,
            "u" | "ins" => marks.underline = true,
            "s" | "strike" | "del" => marks.strike = true,
            "a" => {
                self.anchor(element, &mut marks, depth, line, blocks);
                return;
            }
            "sup" | "sub" => {
                let text = to_plain(&element.children);
                match raised(text.trim(), name == "sup") {
                    Some(text) => push_line_text(line, &text, &marks),
                    None => {
                        self.lose(false, name, excerpt(&text));
                        self.collect(&element.children, &marks, depth, line, blocks);
                    }
                }
                return;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                flush(line, blocks);
                let level = if matches!(name, "h1" | "h2") { 2 } else { 3 };
                if !matches!(name, "h2" | "h3") {
                    self.lose(false, format!("{name} (became level {level})"), "");
                }
                for mut block in self.blocks(&element.children, &marks, depth) {
                    if block["type"] == "paragraph" {
                        block["type"] = "heading".into();
                        block["attrs"] = json!({"level": level});
                    }
                    blocks.push(block);
                }
                return;
            }
            "ul" | "ol" | "menu" => {
                flush(line, blocks);
                if depth + 3 > MAX_RICHTEXT_DEPTH {
                    self.lose(false, "list nested too deep", "");
                    blocks.extend(self.blocks(&element.children, &marks, depth));
                } else {
                    blocks.extend(self.list(element, &marks, depth));
                }
                return;
            }
            "blockquote" => {
                flush(line, blocks);
                let deep = depth + 2 > MAX_RICHTEXT_DEPTH;
                let inside = self.blocks(&element.children, &marks, depth + usize::from(!deep));
                if deep {
                    self.lose(false, "quote nested too deep", "");
                    blocks.extend(inside);
                } else if !inside.is_empty() {
                    blocks.push(json!({"type": "blockquote", "content": inside}));
                }
                return;
            }
            "table" => {
                flush(line, blocks);
                self.table(element, &marks, depth, blocks);
                return;
            }
            "pre" => {
                self.lose(false, "preformatted text", "");
                marks.preserve = true;
            }
            "span" | "font" | "p" | "div" | "section" | "article" | "header" | "footer"
            | "main" | "figure" | "figcaption" | "address" | "center" | "li" | "html" | "body"
            | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" => {}
            // The text stays; what the element said about it goes.
            _ => self.lose(false, format!("element {name}"), ""),
        }
        let block = is_block(name);
        if block {
            flush(line, blocks);
        }
        self.collect(&element.children, &marks, depth, line, blocks);
        if block {
            flush(line, blocks);
        }
    }

    /// Reports the attributes rich text has no place for, and reads formatting from `style`.
    fn attributes(&mut self, element: &Element, marks: &mut Marks) {
        for (key, value) in &element.attributes {
            let used = match (element.name.as_str(), key.as_str()) {
                ("a", "href" | "title" | "target" | "rel" | "name" | "id") => true,
                ("img", _) | ("input", _) => true,
                ("ol", "start" | "type") => true,
                // The table is reported as a whole.
                ("table" | "tbody" | "thead" | "tr" | "td" | "th" | "col", _) => true,
                _ => value.trim().is_empty(),
            };
            if used {
                continue;
            }
            match key.as_str() {
                "style" => {
                    for declaration in value.split(';') {
                        let Some((property, setting)) = declaration.split_once(':') else {
                            continue;
                        };
                        let property = property.trim().to_ascii_lowercase();
                        let setting = setting.trim().to_ascii_lowercase();
                        self.style(&property, &setting, marks);
                    }
                }
                "class" => {
                    for class in value.split_ascii_whitespace() {
                        self.lose(false, format!("class {class}"), "");
                    }
                }
                "id" => self.lose(false, "place to link to", format!("#{value}")),
                _ => self.lose(false, format!("attribute {key}"), ""),
            }
        }
    }

    fn style(&mut self, property: &str, setting: &str, marks: &mut Marks) {
        let has = |word: &str| setting.split_ascii_whitespace().any(|part| part == word);
        match property {
            "font-weight" => {
                let weight = setting.parse::<u32>().ok();
                marks.bold = has("bold") || has("bolder") || weight.is_some_and(|w| w >= 600);
            }
            "font-style" => marks.italic = has("italic") || has("oblique"),
            // Nested decorations add up, so `none` inside an underlined text changes nothing.
            "text-decoration" | "text-decoration-line" => {
                marks.underline |= has("underline");
                marks.strike |= has("line-through");
            }
            _ => self.lose(false, format!("style {property}"), ""),
        }
    }

    fn anchor(
        &mut self,
        element: &Element,
        marks: &mut Marks,
        depth: usize,
        line: &mut Vec<Value>,
        blocks: &mut Vec<Value>,
    ) {
        if let Some(place) = ["name", "id"].iter().find_map(|key| element.attribute(key)) {
            self.lose(false, "place to link to", format!("#{place}"));
        }
        let href = element.attribute("href").unwrap_or_default().trim();
        if href.is_empty() {
            self.collect(&element.children, marks, depth, line, blocks);
            return;
        }
        let (address, page) = match (self.link)(href) {
            Target::To(address) => (Some(address), None),
            Target::Page { id, address } => (Some(address), Some(id)),
            Target::Nowhere => (None, None),
        };
        if let Some(address) = address {
            let mut attributes = Map::from_iter([("href".to_owned(), Value::from(address))]);
            if let Some(page) = page {
                attributes.insert("page".into(), page.into());
            }
            for key in ["target", "title"] {
                if let Some(value) = element.attribute(key).filter(|v| !v.trim().is_empty()) {
                    attributes.insert(key.into(), value.into());
                }
            }
            marks.link = Some(attributes);
            self.collect(&element.children, marks, depth, line, blocks);
            return;
        }
        let text = to_plain(&element.children);
        self.lose(true, "link", format!("{href} on \"{}\"", excerpt(&text)));
        self.collect(&element.children, marks, depth, line, blocks);
        // An address or number that readers could only reach through the link stays readable.
        let contact = ["mailto:", "tel:"].iter().find_map(|scheme| {
            let (found, rest) = href.split_at_checked(scheme.len())?;
            found.eq_ignore_ascii_case(scheme).then_some(rest)
        });
        if let Some(contact) = contact.and_then(|c| c.split('?').next()) {
            let digits = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            if !contact.is_empty() && !digits(&text).contains(&digits(contact)) {
                push_line_text(line, &format!(" ({contact})"), marks);
            }
        }
    }

    fn list(&mut self, list: &Element, marks: &Marks, depth: usize) -> Option<Value> {
        let mut items: Vec<Vec<Value>> = Vec::new();
        for child in &list.children {
            match child {
                Node::Element(item) if item.name == "li" => {
                    let mut marks = marks.clone();
                    self.attributes(item, &mut marks);
                    let blocks = self.blocks(&item.children, &marks, depth + 2);
                    if !blocks.is_empty() {
                        items.push(blocks);
                    }
                }
                other => {
                    let blocks = self.blocks(std::slice::from_ref(other), marks, depth + 2);
                    // Word and older editors put a nested list beside its item, not inside.
                    let nested =
                        matches!(other, Node::Element(e) if matches!(e.name.as_str(), "ul" | "ol"));
                    match items.last_mut() {
                        Some(last) if nested => last.extend(blocks),
                        _ if blocks.is_empty() => {}
                        _ => items.push(blocks),
                    }
                }
            }
        }
        if items.is_empty() {
            return None;
        }
        let content: Vec<Value> = items
            .into_iter()
            .map(|mut blocks| {
                // An item must open with a paragraph.
                if blocks[0]["type"] == "heading" {
                    self.lose(false, "heading in a list", "");
                    if let Some(heading) = blocks[0].as_object_mut() {
                        heading.remove("attrs");
                        heading.insert("type".into(), "paragraph".into());
                    }
                } else if blocks[0]["type"] != "paragraph" {
                    blocks.insert(0, json!({"type": "paragraph"}));
                }
                json!({"type": "listItem", "content": blocks})
            })
            .collect();
        if list.name != "ol" {
            return Some(json!({"type": "bulletList", "content": content}));
        }
        let mut attributes = Map::new();
        if let Some(start) = list
            .attribute("start")
            .and_then(|s| s.trim().parse::<i32>().ok())
            .filter(|start| *start > 0)
        {
            attributes.insert("start".into(), start.into());
        }
        if let Some(kind) = list
            .attribute("type")
            .filter(|t| matches!(*t, "1" | "a" | "A" | "i" | "I"))
        {
            attributes.insert("type".into(), kind.into());
        }
        let mut list = json!({"type": "orderedList", "content": content});
        if !attributes.is_empty() {
            list["attrs"] = attributes.into();
        }
        Some(list)
    }
}

/// Adds the inline nodes of `block`, at any depth, with a line break between inner blocks.
fn inline_of(block: &Value, line: &mut Vec<Value>) {
    for (index, child) in block["content"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if matches!(child["type"].as_str(), Some("text" | "hardBreak")) {
            line.push(child.clone());
        } else {
            if index > 0 {
                line.push(json!({"type": "hardBreak"}));
            }
            inline_of(child, line);
        }
    }
}

/// Appends `text`, joining spaces as browsers do. Non-breaking spaces stay.
fn push_line_text(line: &mut Vec<Value>, text: &str, marks: &Marks) {
    if marks.preserve {
        for (index, part) in text.trim_matches('\n').split('\n').enumerate() {
            if index > 0 {
                line.push(json!({"type": "hardBreak"}));
            }
            push_text_node(line, part.trim_end_matches('\r').to_owned(), marks);
        }
        return;
    }
    // A space at the start of a line, or after another space, shows nothing.
    let mut spaced = match line.last() {
        None => true,
        Some(last) => match last["text"].as_str() {
            Some(before) => before.ends_with(' '),
            None => true,
        },
    };
    let mut joined = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_whitespace() {
            if !spaced {
                joined.push(' ');
            }
            spaced = true;
        } else if !c.is_control() {
            joined.push(c);
            spaced = false;
        }
    }
    push_text_node(line, joined, marks);
}

fn push_text_node(line: &mut Vec<Value>, text: String, marks: &Marks) {
    if text.is_empty() {
        return;
    }
    let marks = marks.to_json();
    if let Some(last) = line.last_mut()
        && last["type"] == "text"
        && last["marks"].as_array().map_or(&[][..], Vec::as_slice) == marks
        && let Some(before) = last["text"].as_str()
    {
        last["text"] = format!("{before}{text}").into();
        return;
    }
    let mut node = json!({"type": "text", "text": text});
    if !marks.is_empty() {
        node["marks"] = marks.into();
    }
    line.push(node);
}

/// Ends the line as a paragraph. One without text, such as a spacer, shows nothing.
fn flush(line: &mut Vec<Value>, blocks: &mut Vec<Value>) {
    let mut line = std::mem::take(line);
    while let Some(last) = line.last_mut() {
        let Some(text) = last["text"].as_str() else {
            line.pop();
            continue;
        };
        let trimmed = text.trim_end_matches(' ');
        if trimmed.is_empty() {
            line.pop();
            continue;
        }
        if trimmed.len() < text.len() {
            last["text"] = trimmed.to_owned().into();
        }
        break;
    }
    let blank = |node: &Value| node["text"].as_str().is_none_or(|t| t.trim().is_empty());
    if line.iter().all(blank) {
        return;
    }
    let start = line.iter().position(|node| node["type"] == "text");
    line.drain(..start.unwrap_or(0));
    blocks.push(json!({"type": "paragraph", "content": line}));
}

/// The address of the first `source` or `iframe` among `nodes`, for a `video` or `object`.
fn source_of(nodes: &[Node]) -> Option<String> {
    nodes.iter().find_map(|node| match node {
        Node::Element(element) => element
            .attribute("src")
            .map(str::to_owned)
            .or_else(|| source_of(&element.children)),
        Node::Text(_) => None,
    })
}

fn to_plain(nodes: &[Node]) -> String {
    let mut text = String::new();
    for node in nodes {
        match node {
            Node::Text(part) => text.push_str(part),
            Node::Element(element) => {
                text.push_str(&to_plain(&element.children));
                if is_block(&element.name) || element.name == "br" {
                    text.push(' ');
                }
            }
        }
    }
    text
}

/// The start of a text, on one line, for the report.
fn excerpt(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// Digits as Unicode superscripts or subscripts, as in m² and CO₂. `None` for anything else.
fn raised(text: &str, up: bool) -> Option<String> {
    const UP: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    const DOWN: [char; 10] = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];
    let digits = if up { UP } else { DOWN };
    if text.is_empty() {
        return None;
    }
    text.chars()
        .map(|c| c.to_digit(10).map(|digit| digits[digit as usize]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::richtext;

    /// Writes a document compactly, such as `p[Hi *you*]`, after checking it is valid.
    fn convert(html: &str) -> (String, Vec<Loss>) {
        fn show(node: &Value) -> String {
            let inside = || -> String {
                let content = node["content"].as_array().into_iter().flatten();
                content.map(show).collect()
            };
            match node["type"].as_str().unwrap() {
                "text" => {
                    let mut text = node["text"].as_str().unwrap().replace('\u{a0}', "~");
                    for mark in node["marks"].as_array().into_iter().flatten().rev() {
                        text = match mark["type"].as_str().unwrap() {
                            "bold" => format!("*{text}*"),
                            "italic" => format!("/{text}/"),
                            "underline" => format!("_{text}_"),
                            "strike" => format!("-{text}-"),
                            _ => format!("<{} {text}>", mark["attrs"]["href"].as_str().unwrap()),
                        };
                    }
                    text
                }
                "hardBreak" => "¶".into(),
                "paragraph" => format!("p[{}]", inside()),
                "heading" => format!("h{}[{}]", node["attrs"]["level"], inside()),
                "bulletList" => format!("ul[{}]", inside()),
                "orderedList" => format!("ol{}[{}]", node["attrs"]["start"], inside()),
                "listItem" => format!("li[{}]", inside()),
                "blockquote" => format!("q[{}]", inside()),
                "table" => format!("t[{}]", inside()),
                "tableRow" => format!("r[{}]", inside()),
                "tableHeader" => format!("th[{}]", inside()),
                "tableCell" => format!("td[{}]", inside()),
                _ => inside(),
            }
        }
        let mut link = |href: &str| match href {
            "/old" => Target::To("/new".into()),
            href if href.starts_with("http") => Target::To(href.into()),
            _ => Target::Nowhere,
        };
        let (document, losses) = to_richtext(html, &mut link);
        if let Some(document) = &document {
            assert!(richtext::validate(document, None).unwrap(), "{document}");
        }
        let shown = document.map(|d| show(&serde_json::from_str(&d).unwrap()));
        (shown.unwrap_or_default(), losses)
    }

    #[test]
    fn converts_what_rich_text_can_hold() {
        for (html, expected) in [
            ("", ""),
            ("Just text", "p[Just text]"),
            ("<p>One</p>\n  <p>Two</p>", "p[One]p[Two]"),
            ("<p>  a\n   b </p>", "p[a b]"),
            ("<p>a <b> b</b> c</p>", "p[a *b* c]"),
            (
                "<P CLASS=''>S&oslash;ren &amp; co&nbsp;&#8217;&#146;</P>",
                "p[Søren & co~’’]",
            ),
            ("a &unknown; b & c?x=1&y=2", "p[a &unknown; b & c?x=1&y=2]"),
            ("1 < 2 <3", "p[1 < 2 <3]"),
            (
                "<strong>b<em>bi</em></strong><u>u</u><del>s</del>",
                "p[*b**/bi/*_u_-s-]",
            ),
            (
                "<span style='font-weight: 700; text-decoration: underline'>x</span>",
                "p[*_x_*]",
            ),
            (
                "<b>x<span style='font-weight:normal'>y</span></b>",
                "p[*x*y]",
            ),
            (
                "<a href='/old'>go <b>on</b></a>",
                "p[</new go ></new *on*>]",
            ),
            ("<h2>Two</h2><h3>Three</h3>", "h2[Two]h3[Three]"),
            ("a<br>b<br/>", "p[a¶b]"),
            ("text<p>para</p>tail", "p[text]p[para]p[tail]"),
            ("<div>a<div>b</div>c</div>", "p[a]p[b]p[c]"),
            ("<p>&nbsp;</p><p><br></p><p>x</p>", "p[x]"),
            ("<blockquote>said</blockquote>", "q[p[said]]"),
            ("m<sup>2</sup> CO<sub>2</sub>", "p[m² CO₂]"),
            ("<!-- c --><?xml x?><p>x</p>", "p[x]"),
        ] {
            assert_eq!(convert(html), (expected.to_owned(), vec![]), "{html}");
        }
    }

    #[test]
    fn lists_keep_their_nesting_and_numbering() {
        for (html, expected) in [
            ("<ul><li>a<li>b</ul>", "ul[li[p[a]]li[p[b]]]"),
            (
                "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>",
                "ul[li[p[a]ul[li[p[b]]]]li[p[c]]]",
            ),
            // Beside the item instead of inside, as Word writes it.
            (
                "<ul><li>a</li><ul><li>b</li></ul></ul>",
                "ul[li[p[a]ul[li[p[b]]]]]",
            ),
            (
                "<ol start='3'><li><p>a</p><p>b</p></li></ol>",
                "ol3[li[p[a]p[b]]]",
            ),
            (
                "<ul><li><ul><li>b</li></ul></li></ul>",
                "ul[li[p[]ul[li[p[b]]]]]",
            ),
            ("<ul><li></li></ul>", ""),
        ] {
            assert_eq!(
                convert(html),
                (expected.replace("null", ""), vec![]),
                "{html}"
            );
        }
    }

    #[test]
    fn broken_markup_keeps_all_its_text() {
        for (html, expected) in [
            ("<p>a<p>b", "p[a]p[b]"),
            ("<b>a<i>b</b>c</i>d", "p[*a**/b/*cd]"),
            ("</div></b>x", "p[x]"),
            ("<p><b>a<p>b</p>", "p[*a*]p[b]"),
            (
                "<a href=http://x.dk/a?b=1&c=2>x</a>",
                "p[<http://x.dk/a?b=1&c=2 x>]",
            ),
            ("<p title=\"a > b\"", ""),
            ("x<", "p[x<]"),
            ("<b", ""),
        ] {
            assert_eq!(convert(html).0, expected, "{html}");
        }
    }

    #[test]
    fn everything_left_out_is_reported() {
        let content = |what: &str, detail: &str| Loss {
            content: true,
            what: what.into(),
            detail: detail.into(),
        };
        let style = |what: &str, detail: &str| Loss {
            content: false,
            what: what.into(),
            detail: detail.into(),
        };
        for (html, expected, losses) in [
            (
                "<p>a<img src='/-/media/x.ashx' alt='Boat'>b</p>",
                "p[ab]",
                vec![content("image", "/-/media/x.ashx (Boat)")],
            ),
            (
                "<iframe src='https://youtu.be/1'></iframe>",
                "",
                vec![content("iframe", "https://youtu.be/1")],
            ),
            (
                "<video><source src='a.mp4'></video><script>if (a</b>) x()</script>y",
                "p[y]",
                vec![
                    content("video", "a.mp4"),
                    content("script", "if (a</b>) x()"),
                ],
            ),
            (
                "<a href='/gone'>here</a>",
                "p[here]",
                vec![content("link", "/gone on \"here\"")],
            ),
            (
                "<a href='mailto:a@b.dk?subject=x'>Write</a> <a href='mailto:a@b.dk'>a@b.dk</a>",
                "p[Write (a@b.dk) a@b.dk]",
                vec![
                    content("link", "mailto:a@b.dk?subject=x on \"Write\""),
                    content("link", "mailto:a@b.dk on \"a@b.dk\""),
                ],
            ),
            (
                "<a id='top'></a><p class='intro big' style='color:red' lang='da'>x</p>",
                "p[x]",
                vec![
                    style("place to link to", "#top"),
                    style("class intro", ""),
                    style("class big", ""),
                    style("style color", ""),
                    style("attribute lang", ""),
                ],
            ),
            (
                "<h1>a</h1><hr><h5>b</h5><small>c</small><sup>th</sup>",
                "h2[a]h3[b]p[cth]",
                vec![
                    style("h1 (became level 2)", ""),
                    style("dividing line", ""),
                    style("h5 (became level 3)", ""),
                    style("element small", ""),
                    style("sup", "th"),
                ],
            ),
            (
                "<table><tr><td><h2>a</h2>b</td></tr></table>",
                "h2[a]p[b]",
                vec![],
            ),
            (
                "<ul><li><h3>a</h3>b</li></ul>",
                "ul[li[p[a]p[b]]]",
                vec![style("heading in a list", "")],
            ),
        ] {
            assert_eq!(convert(html), (expected.to_owned(), losses), "{html}");
        }
    }

    #[test]
    fn tables_stay_tables_and_say_what_became_simpler() {
        let split = ("merged table cells (split)", false);
        let layout = ("table for layout (became paragraphs)", false);
        let lines = ("table (became lines of text)", true);
        for (html, expected, losses) in [
            (
                "<table><tr><th>Year<th>Pay<tr><td>2026<td><p>1</p><p>2</p></table>z",
                "t[r[th[p[Year]]th[p[Pay]]]r[td[p[2026]]td[p[1]p[2]]]]p[z]",
                vec![],
            ),
            // A title, an empty row and a row that is too short.
            (
                "<table><caption>Pay</caption><thead><tr><td>A<td>B</thead><tr><td>&nbsp;<td><tr><td>1</table>",
                "p[Pay]t[r[th[p[A]]th[p[B]]]r[td[p[1]]td[p[]]]]",
                vec![("element caption", false)],
            ),
            // A header row that is only bold, and one that is as bold as the rest.
            (
                "<table><tr><td><b>A</b><td><strong>B</strong><tr><td><b>1</b><td>2</table>",
                "t[r[th[p[*A*]]th[p[*B*]]]r[td[p[*1*]]td[p[2]]]]",
                vec![],
            ),
            (
                "<table><tr><td><b>A</b><td><b>B</b><tr><td><b>1</b><td><b>2</b></table>",
                "t[r[td[p[*A*]]td[p[*B*]]]r[td[p[*1*]]td[p[*2*]]]]",
                vec![],
            ),
            (
                "<table><tr><td><td>B<tr><th>x<td>1<tr><th>y<td>2</table>",
                "t[r[th[p[]]td[p[B]]]r[th[p[x]]td[p[1]]]r[th[p[y]]td[p[2]]]]",
                vec![],
            ),
            (
                "<table><tr><th colspan=2>A<th>B<tr><td rowspan=2>1<td>2<td>3<tr><td>4<td>5</table>",
                "t[r[th[p[A]]th[p[]]th[p[B]]]r[td[p[1]]td[p[2]]td[p[3]]]r[td[p[]]td[p[4]]td[p[5]]]]",
                vec![split],
            ),
            // Every row spans the same columns, so there is one fewer and nothing is split.
            (
                "<table><tr><td colspan=2>A<td>B<tr><td colspan=2>1<td>2</table>",
                "t[r[td[p[A]]td[p[B]]]r[td[p[1]]td[p[2]]]]",
                vec![],
            ),
            (
                "<table><tr><td bgcolor='#eee'>A<td>B<tr><td><h3>1</h3><td><ul><li>x</ul></table>",
                "t[r[td[p[A]]td[p[B]]]r[td[p[1]]td[ul[li[p[x]]]]]]",
                vec![("table colors", false), ("heading in a table", false)],
            ),
            (
                "<table><tr><td>A<td>B<tr><td>1<td><table><tr><td>x<td>y</table></table>",
                "t[r[td[p[A]]td[p[B]]]r[td[p[1]]td[p[x | y]]]]",
                vec![lines],
            ),
            (
                "<ul><li>a<table><tr><th>1<td>2</table></li></ul>",
                "ul[li[p[a]p[*1* | 2]]]",
                vec![lines],
            ),
            // Two articles beside each other, one of which has a table of its own.
            (
                "<table><tr><td><h2>N</h2><p>One</p><table><tr><td>1<td>2</table><td>Two</table>",
                "h2[N]p[One]t[r[td[p[1]]td[p[2]]]]p[Two]",
                vec![layout],
            ),
            (
                "<table><tr><td><a href='/old'>go</a><td><img src='x'>b</table>",
                "t[r[td[p[</new go>]]td[p[b]]]]",
                vec![("image", true)],
            ),
        ] {
            let (shown, found) = convert(html);
            assert_eq!(shown, expected, "{html}");
            let found: Vec<_> = found.iter().map(|l| (l.what.as_str(), l.content)).collect();
            assert_eq!(found, losses, "{html}");
        }
        // A span that would fill the memory.
        let (shown, _) =
            convert("<table><tr><td colspan=999999999 rowspan=999999999>A<td>B<tr><td>1</table>");
        assert!(shown.starts_with("t[r[td[p[A]]"), "{shown}");
        // Spans and uneven rows that only together would.
        for (html, expected) in [
            (
                "<tr><td colspan=1000 rowspan=0>a".repeat(1000),
                "p[a]".repeat(1000),
            ),
            (
                format!("<tr>{}{}", "<td>a".repeat(1000), "<tr><td>b".repeat(1000)),
                format!("p[a{}]{}", " | a".repeat(999), "p[b]".repeat(1000)),
            ),
        ] {
            let (shown, found) = convert(&format!("<table>{html}</table>"));
            assert!(shown == expected, "{}", &shown[..200]);
            assert_eq!(found[0].what, lines.0);
        }
    }

    #[test]
    fn deep_nesting_is_flattened_without_losing_text() {
        for tag in ["ul><li", "blockquote", "div", "b"] {
            let html = format!("{}deep", format!("<{tag}>").repeat(5000));
            assert!(convert(&html).0.contains("deep"), "{tag}");
        }
        let (_, losses) = convert(&format!("{}x", "<blockquote>".repeat(30)));
        assert!(losses.iter().any(|l| l.what == "quote nested too deep"));
    }

    /// Any pile of tags must give a valid document that holds every word, or name the
    /// element that swallowed it.
    #[test]
    fn random_markup_stays_valid_and_loses_no_word() {
        const TAGS: [&str; 28] = [
            "p",
            "div",
            "ul",
            "ol",
            "li",
            "b",
            "i",
            "span",
            "a",
            "a href='/old'",
            "a href='#x'",
            "h1",
            "h3",
            "blockquote",
            "table",
            "tr",
            "td",
            "th",
            "tbody",
            "br",
            "img src='x'",
            "sup",
            "pre",
            "section",
            "u style='font-style:italic'",
            "dl",
            "dd",
            "hr",
        ];
        let mut seed = 42_u64;
        let mut next = |below: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % below
        };
        for _ in 0..20_000 {
            let mut html = String::new();
            let mut words = Vec::new();
            for index in 0..next(24) {
                let tag = TAGS[next(TAGS.len())];
                match next(3) {
                    0 => html.push_str(&format!("<{tag}>")),
                    1 => html.push_str(&format!("</{}>", tag.split(' ').next().unwrap())),
                    _ => {
                        words.push(format!("word{index}x"));
                        html.push_str(&format!(" {} ", words.last().unwrap()));
                    }
                }
            }
            let (shown, _) = convert(&html);
            for word in words {
                assert_eq!(shown.matches(&word).count(), 1, "{word} in {html}\n{shown}");
            }
        }
    }

    #[test]
    fn plain_text_keeps_lines_and_drops_markup() {
        assert_eq!(
            to_text("<p>One <b>two</b><br>three</p><script>x</script><p>four&nbsp;&amp;</p>"),
            "One two\nthree\nfour\u{a0}&"
        );
    }
}
