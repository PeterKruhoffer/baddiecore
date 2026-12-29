//! Tables of another CMS as the simple ones that rich text holds: even rows of cells, without
//! merged cells or colors. A table that only lays out a page becomes the blocks in it.
use serde_json::{Value, json};

use super::{Converter, Element, Marks, Node, excerpt, inline_of, is_block, is_dropped, to_plain};

/// HTML's own limit for `colspan`.
const MAX_SPAN: usize = 1000;
/// The most places in one table. Merged cells and uneven rows let a short text ask for millions.
const MAX_PLACES: usize = 100_000;

struct Row<'a> {
    element: &'a Element,
    in_head: bool,
    cells: Vec<&'a Element>,
}

/// A place in the table. A merged cell has several, and its text goes in the first.
#[derive(Clone, Copy)]
struct Slot<'a> {
    cell: &'a Element,
    first: bool,
}

/// Collects the rows of `element`, and what browsers show before the table: captions, and content
/// that is in no cell.
fn read<'a>(
    element: &'a Element,
    in_head: bool,
    rows: &mut Vec<Row<'a>>,
    before: &mut Vec<&'a Node>,
) {
    for child in &element.children {
        match child {
            Node::Element(e) if e.name == "tr" => {
                let mut cells = Vec::new();
                for child in &e.children {
                    match child {
                        Node::Element(cell) if is_cell(cell) => cells.push(cell),
                        other => before.push(other),
                    }
                }
                rows.push(Row {
                    element: e,
                    in_head,
                    cells,
                });
            }
            Node::Element(e) if matches!(e.name.as_str(), "tbody" | "thead" | "tfoot") => {
                read(e, e.name == "thead", rows, before);
            }
            Node::Element(e) if matches!(e.name.as_str(), "colgroup" | "col") => {}
            child => before.push(child),
        }
    }
}

fn is_cell(element: &Element) -> bool {
    matches!(element.name.as_str(), "td" | "th")
}

/// Where each cell goes, with a `None` where a row is too short. Nothing for a table that is too
/// large.
fn grid<'a>(rows: &[Row<'a>]) -> Option<Vec<Vec<Option<Slot<'a>>>>> {
    let mut grid: Vec<Vec<Option<Slot>>> = vec![Vec::new(); rows.len()];
    for (y, row) in rows.iter().enumerate() {
        let mut x = 0;
        for cell in &row.cells {
            while grid[y].get(x).is_some_and(Option::is_some) {
                x += 1;
            }
            let span = |name| cell.attribute(name).and_then(|n| n.trim().parse().ok());
            let wide = span("colspan").unwrap_or(1).clamp(1, MAX_SPAN);
            if (x + wide) * rows.len() > MAX_PLACES {
                return None;
            }
            // Zero reaches to the last row.
            let high = match span("rowspan") {
                Some(0) => rows.len(),
                high => high.unwrap_or(1),
            };
            for (down, line) in grid[y..].iter_mut().take(high).enumerate() {
                if line.len() < x + wide {
                    line.resize(x + wide, None);
                }
                for (right, slot) in line[x..x + wide].iter_mut().enumerate() {
                    let first = down == 0 && right == 0;
                    // Where merged cells overlap, each cell keeps the place that has its text.
                    if first || slot.is_none() {
                        *slot = Some(Slot { cell, first });
                    }
                }
            }
            x += wide;
        }
    }
    Some(grid)
}

/// Whether readers get any words from `nodes`.
fn has_text(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Text(text) => !text.trim().is_empty(),
        Node::Element(e) => !is_dropped(&e.name) && has_text(&e.children),
    })
}

/// How many pieces of text `nodes` show below each other.
fn lines(nodes: &[Node]) -> usize {
    let mut found = 0;
    let mut open = false;
    for node in nodes {
        match node {
            Node::Element(e) if is_dropped(&e.name) => {}
            Node::Element(e) if is_block(&e.name) => {
                found += lines(&e.children);
                open = false;
            }
            Node::Element(e) => {
                // Formatting may go around blocks.
                let inside = lines(&e.children);
                found += inside.saturating_sub(usize::from(open));
                open |= inside > 0;
            }
            Node::Text(text) => {
                if !text.trim().is_empty() && !open {
                    found += 1;
                    open = true;
                }
            }
        }
    }
    found
}

fn has_heading(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element(e) => {
            matches!(e.name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                || (e.name != "table" && has_heading(&e.children))
        }
        Node::Text(_) => false,
    })
}

fn has_color(element: &Element) -> bool {
    let is_color = |value: &str| {
        !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "" | "none" | "transparent" | "white" | "#fff" | "#ffffff" | "inherit" | "initial"
        )
    };
    let style = element.attribute("style").unwrap_or_default();
    element.attribute("bgcolor").is_some_and(is_color)
        || style.split(';').any(|declaration| {
            declaration.split_once(':').is_some_and(|(name, value)| {
                let name = name.trim().to_ascii_lowercase();
                matches!(name.as_str(), "background" | "background-color") && is_color(value)
            })
        })
}

/// Whether all text in `blocks` is bold, as in a header row whose cells are not marked as one.
fn is_bold(blocks: &[Value]) -> bool {
    blocks.iter().all(|block| {
        if block["type"] == "text" {
            let marks = block["marks"].as_array().into_iter().flatten();
            return marks.into_iter().any(|mark| mark["type"] == "bold");
        }
        block["content"].as_array().is_none_or(|c| is_bold(c))
    })
}

impl Converter<'_> {
    pub(super) fn table(
        &mut self,
        table: &Element,
        marks: &Marks,
        depth: usize,
        blocks: &mut Vec<Value>,
    ) {
        let (mut rows, mut before) = (Vec::new(), Vec::new());
        read(table, false, &mut rows, &mut before);
        for node in before {
            blocks.extend(self.blocks(std::slice::from_ref(node), marks, depth));
        }
        let Some(slots) = grid(&rows) else {
            let first = rows.first().map(|row| to_plain(&row.element.children));
            let first = excerpt(&first.unwrap_or_default());
            self.lose(true, "table (became lines of text)", first);
            self.table_as_lines(&rows, marks, depth, blocks);
            return;
        };
        let filled = |slot: &Option<Slot>| {
            slot.is_some_and(|slot| slot.first && has_text(&slot.cell.children))
        };
        // Empty rows only make space. A column where no cell starts comes from uneven merging.
        let shown: Vec<usize> = (0..rows.len())
            .filter(|y| slots[*y].iter().any(filled))
            .collect();
        let columns: Vec<usize> = (0..slots.iter().map(Vec::len).max().unwrap_or(0))
            .filter(|x| {
                let mut column = shown.iter().filter_map(|y| slots[*y].get(*x)?.as_ref());
                column.any(|slot| slot.first)
            })
            .collect();
        let cells = || rows.iter().flat_map(|row| &row.cells);
        let in_line = shown.len() < 2 || columns.len() < 2;
        let is_layout = shown.len() * columns.len() < 2
            || cells()
                .any(|cell| lines(&cell.children) > 1 && (in_line || has_heading(&cell.children)));
        let first_row = || {
            let row = shown.first().map(|y| to_plain(&rows[*y].element.children));
            excerpt(&row.unwrap_or_default())
        };
        if is_layout {
            if shown.len() * columns.len() > 1 {
                self.lose(false, "table for layout (became paragraphs)", first_row());
            }
            for cell in cells() {
                blocks.extend(self.cell(cell, marks, depth));
            }
            return;
        }
        if depth > 1 {
            self.lose(true, "table (became lines of text)", first_row());
            self.table_as_lines(&rows, marks, depth, blocks);
            return;
        }

        let merged = shown.iter().any(|y| {
            let slot = |x: &usize| slots[*y].get(*x).copied().flatten();
            columns.iter().filter_map(slot).any(|slot| !slot.first)
        });
        if merged {
            self.lose(false, "merged table cells (split)", first_row());
        }
        let mut elements = rows.iter().map(|row| row.element).chain(cells().copied());
        if has_color(table) || elements.any(has_color) {
            self.lose(false, "table colors", first_row());
        }

        // Also reads the rows that are left out, which may hold pictures to report.
        let mut texts: Vec<Vec<Vec<Value>>> = Vec::new();
        for line in &slots {
            let mut row = Vec::new();
            for slot in line {
                row.push(match slot {
                    Some(slot) if slot.first => {
                        let inside = self.blocks(&slot.cell.children, marks, depth + 3);
                        self.simple_blocks(inside)
                    }
                    _ => Vec::new(),
                });
            }
            texts.push(row);
        }
        let is_header = |y: usize, x: usize| {
            let slot = slots[y].get(x).copied().flatten();
            slot.is_none_or(|slot| {
                slot.cell.name == "th" || !slot.first || !has_text(&slot.cell.children)
            })
        };
        let bold = |y: usize| texts[y].iter().all(|cell| is_bold(cell));
        let top = shown[0];
        let header_row = rows[top].in_head
            || columns.iter().all(|x| is_header(top, *x))
            || (bold(top) && !shown.iter().all(|y| bold(*y)));
        let below = &shown[usize::from(header_row)..];
        let header_column = !below.is_empty()
            && below.iter().all(|y| is_header(*y, columns[0]))
            && below.iter().any(|y| {
                let slot = slots[*y].first().copied().flatten();
                slot.is_some_and(|slot| slot.cell.name == "th")
            });
        let mut content = Vec::new();
        for y in &shown {
            let mut row = Vec::new();
            for x in &columns {
                let slot = slots[*y].get(*x).copied().flatten();
                let header = (header_row && *y == top)
                    || (header_column && *x == columns[0])
                    || slot.is_some_and(|slot| slot.cell.name == "th");
                let mut inside = match texts[*y].get_mut(*x) {
                    Some(inside) => std::mem::take(inside),
                    None => Vec::new(),
                };
                if inside.is_empty() {
                    inside.push(json!({"type": "paragraph"}));
                }
                let kind = if header { "tableHeader" } else { "tableCell" };
                row.push(json!({"type": kind, "content": inside}));
            }
            content.push(json!({"type": "tableRow", "content": row}));
        }
        blocks.push(json!({"type": "table", "content": content}));
    }

    /// The blocks of a cell whose table goes away.
    fn cell(&mut self, cell: &Element, marks: &Marks, depth: usize) -> Vec<Value> {
        let mut marks = marks.clone();
        marks.bold |= cell.name == "th";
        self.blocks(&cell.children, &marks, depth)
    }

    /// `blocks` as a cell can hold them, which is paragraphs and lists.
    fn simple_blocks(&mut self, blocks: Vec<Value>) -> Vec<Value> {
        let mut simple = Vec::new();
        for mut block in blocks {
            if block["type"] == "blockquote" {
                self.lose(false, "quote in a table", "");
                if let Value::Array(inside) = block["content"].take() {
                    simple.extend(self.simple_blocks(inside));
                }
                continue;
            }
            if block["type"] == "heading" {
                self.lose(false, "heading in a table", "");
                block = json!({"type": "paragraph", "content": block["content"].take()});
            }
            simple.push(block);
        }
        simple
    }

    /// Each row as a paragraph with a bar between its cells, for a table inside a list, a quote or
    /// another table, or one that is too large. A row with one filled cell keeps that cell's blocks.
    fn table_as_lines(
        &mut self,
        rows: &[Row],
        marks: &Marks,
        depth: usize,
        blocks: &mut Vec<Value>,
    ) {
        for row in rows {
            let mut cells: Vec<Vec<Value>> = Vec::new();
            for cell in &row.cells {
                cells.push(self.cell(cell, marks, depth));
            }
            cells.retain(|cell| !cell.is_empty());
            if cells.len() < 2 {
                blocks.extend(cells.into_iter().flatten());
                continue;
            }
            let mut line = Vec::new();
            for (index, cell) in cells.iter().enumerate() {
                if index > 0 {
                    line.push(json!({"type": "text", "text": " | "}));
                }
                for (index, block) in cell.iter().enumerate() {
                    if index > 0 {
                        line.push(json!({"type": "hardBreak"}));
                    }
                    inline_of(block, &mut line);
                }
            }
            blocks.push(json!({"type": "paragraph", "content": line}));
        }
    }
}
