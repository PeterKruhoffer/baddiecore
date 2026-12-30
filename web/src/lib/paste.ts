// Turns pasted HTML into HTML that rich text can hold, with the headings, lists and tables of Word,
// Google Docs, Excel and web pages. kit/paste.js is this file without its types.

/** Word copies a list as paragraphs, each with its bullet or number as text and its level in a style. */
function wordLists(doc: Document) {
  let open: { list: Element; level: number; key: string }[] = [];
  for (const line of doc.querySelectorAll('p[style*="mso-list"]')) {
    const [, id, digits] =
      /mso-list:\s*(l\d+)\s+level(\d+)/i.exec(line.getAttribute("style") ?? "") ?? [];
    const marker = line.querySelector('[style*="mso-list:Ignore" i]');
    if (!id || !marker) continue;
    const label = marker.textContent?.trim() ?? "";
    const tag = /^\(?[\w.]+[.)]$/.test(label) ? "ol" : "ul";
    const level = Number(digits);
    const key = id + tag;
    if (line.previousElementSibling !== open[0]?.list) open = [];
    while (
      open.length &&
      (open.at(-1)!.level > level || (open.at(-1)!.level === level && open.at(-1)!.key !== key))
    )
      open.pop();
    if (open.at(-1)?.level !== level) {
      const list = doc.createElement(tag);
      if (tag === "ol" && parseInt(label) > 1) list.setAttribute("start", String(parseInt(label)));
      const around = open.at(-1)?.list.lastElementChild;
      if (around) around.append(list);
      else line.before(list);
      open.push({ list, level, key });
    }
    marker.remove();
    const item = doc.createElement("li");
    item.append(...line.childNodes);
    open.at(-1)!.list.append(item);
    line.remove();
  }
}

const blocks = "p, div, h1, h2, h3, h4, h5, h6, ul, ol, blockquote, pre, table";
const isFilled = (element: Element) =>
  !!element.textContent?.trim() || !!element.querySelector("img[data-site-icon]");

function wrap(doc: Document, tag: string, content: (Node | string)[]) {
  const element = doc.createElement(tag);
  element.append(...content);
  return element;
}

/** The nodes of a cell that shows one line of text, or nothing when it holds more than that. */
function lineOf(cell: Element) {
  const inner = [...cell.querySelectorAll(blocks)].filter((e) => !e.querySelector(blocks));
  const text =
    inner.length === 1 && inner[0].matches("p, div, h1, h2, h3, h4, h5, h6") ? inner[0] : cell;
  const isLine = text.textContent?.trim() === cell.textContent?.trim() && inner.length < 2;
  return isLine && !text.querySelector(blocks) ? [...text.childNodes] : undefined;
}

/**
 * Each row as a line with its cells apart, as in "Week 1 | 31 meetings". A row with more than one
 * block of text in a cell keeps them as blocks.
 */
function tableAsLines(table: HTMLTableElement) {
  const doc = table.ownerDocument;
  for (const inner of [...table.querySelectorAll("table")].reverse()) tableAsLines(inner);
  table.replaceWith(
    ...[...table.rows].filter(isFilled).flatMap((row) => {
      const cells = [...row.cells].map(lineOf);
      if (!cells.every((cell) => cell !== undefined))
        return [...row.cells].map((cell) => wrap(doc, "div", [...cell.childNodes]));
      return [
        wrap(
          doc,
          "p",
          cells.flatMap((cell, i) => (i ? [" | ", ...cell] : cell)),
        ),
      ];
    }),
  );
}

/** Whether all text in a cell is bold, as in a header row whose cells are not marked as one. */
function isBold(cell: Element) {
  const walker = cell.ownerDocument.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    if (!walker.currentNode.textContent?.trim()) continue;
    const by = walker.currentNode.parentElement?.closest<HTMLElement>(
      'b, strong, th, [style*="font-weight"]',
    );
    if (!by || !cell.contains(by)) return false;
    const weight = by.style.fontWeight;
    if (weight && !weight.startsWith("bold") && !(Number(weight) >= 600)) return false;
  }
  return true;
}

function hasColor(element: HTMLElement) {
  const colors = [element.getAttribute("bgcolor") ?? "", element.style.backgroundColor];
  return colors.some(
    (color) =>
      color &&
      !/^(transparent|white|inherit|initial|#fff|#ffffff|rgb\(255, 255, 255\))$/i.test(color),
  );
}

/** What pasting left out or changed, for the editor to read. */
const notes = {
  merged: "Merged cells were split. Their text is in the first of the cells.",
  colors: "Colors in the table were left out.",
  layout: "A table that only arranged text became paragraphs.",
  large: "A table was too large, so each row became a line of text.",
  nested: "A table inside a table became lines of text.",
  inTable: "A table cannot hold another one, so each row became a line of text.",
  off: "This text cannot hold tables, so each row became a line of text.",
};

/** The most places in one table. Merged cells and uneven rows let a short text ask for millions. */
const maxPlaces = 100_000;
const isTooLarge = (table: HTMLTableElement) =>
  [...table.rows].some((row) => row.cells.length * table.rows.length > maxPlaces);

/** Makes `table` even rows of cells that hold paragraphs and lists, or blocks if it lays out a page. */
function simplifyTable(table: HTMLTableElement, note: (text: string) => void) {
  const doc = table.ownerDocument;
  const caption = table.caption?.textContent?.trim();
  if (caption) table.before(wrap(doc, "p", [caption]));
  table.caption?.remove();
  const slots: { cell: HTMLTableCellElement; first: boolean }[][] = [...table.rows].map(() => []);
  for (const [y, row] of [...table.rows].entries()) {
    let x = 0;
    for (const cell of row.cells) {
      while (slots[y][x]) x++;
      if ((x + cell.colSpan) * slots.length > maxPlaces) {
        note(notes.large);
        tableAsLines(table);
        return;
      }
      // A rowspan of zero reaches to the last row.
      for (const line of slots.slice(y, y + (cell.rowSpan || slots.length)))
        for (let right = 0; right < cell.colSpan; right++)
          line[x + right] ??= { cell, first: false };
      slots[y][x] = { cell, first: true };
      x += cell.colSpan;
    }
  }
  // Empty rows only make space. A column where no cell starts comes from uneven merging.
  const rows = [...table.rows].flatMap((row, y) => (isFilled(row) ? [y] : []));
  const width = Math.max(0, ...slots.map((line) => line.length));
  const columns = Array.from({ length: width }, (_, x) => x).filter((x) =>
    rows.some((y) => slots[y][x]?.first),
  );
  const cells = [...table.rows].flatMap((row) => [...row.cells]);
  const inLine = rows.length < 2 || columns.length < 2;
  if (
    rows.length * columns.length < 2 ||
    cells.some((cell) => !lineOf(cell) && (inLine || cell.querySelector("h1, h2, h3, h4, h5, h6")))
  ) {
    if (rows.length * columns.length > 1) note(notes.layout);
    table.replaceWith(...cells.map((cell) => wrap(doc, "div", [...cell.childNodes])));
    return;
  }
  if (rows.some((y) => columns.some((x) => slots[y][x]?.first === false))) note(notes.merged);
  if ([table, ...table.rows, ...cells].some(hasColor)) note(notes.colors);
  if (table.querySelector("table")) note(notes.nested);
  for (const inner of [...table.querySelectorAll("table")].reverse()) tableAsLines(inner);
  for (const cell of cells) {
    for (const block of cell.querySelectorAll("blockquote, pre"))
      block.replaceWith(wrap(doc, "div", [...block.childNodes]));
    for (const heading of cell.querySelectorAll("h1, h2, h3, h4, h5, h6"))
      heading.replaceWith(wrap(doc, "p", [wrap(doc, "strong", [...heading.childNodes])]));
  }

  const isHeader = (y: number, x: number) => {
    const slot = slots[y][x];
    return !slot?.first || slot.cell.tagName === "TH" || !isFilled(slot.cell);
  };
  const isBoldRow = (y: number) => [...table.rows[y].cells].every(isBold);
  const [top] = rows;
  const headerRow =
    table.rows[top].parentElement?.tagName === "THEAD" ||
    columns.every((x) => isHeader(top, x)) ||
    (isBoldRow(top) && !rows.every(isBoldRow));
  const below = headerRow ? rows.slice(1) : rows;
  const headerColumn =
    below.every((y) => isHeader(y, columns[0])) &&
    below.some((y) => slots[y][columns[0]]?.cell.tagName === "TH");
  const lines = rows.map((y) =>
    wrap(
      doc,
      "tr",
      columns.map((x) => {
        const slot = slots[y][x];
        const header =
          (headerRow && y === top) ||
          (headerColumn && x === columns[0]) ||
          slot?.cell.tagName === "TH";
        return wrap(doc, header ? "th" : "td", slot?.first ? [...slot.cell.childNodes] : []);
      }),
    ),
  );
  table.replaceChildren(wrap(doc, "tbody", lines));
}

/**
 * Pasted HTML as rich text can hold it, and what to tell the editor about it. `tables` says
 * whether the text may hold tables, and `inTable` whether the cursor is in one.
 */
export function pastedHtml(
  html: string,
  { tables, inTable }: { tables: boolean; inTable: boolean },
): { html: string; notes: string[] } {
  const told = new Set<string>();
  // What was copied from an editor like this one is right already, blank lines included.
  const isOwn = html.includes("data-pm-slice");
  if (isOwn && !/<table/i.test(html)) return { html, notes: [] };
  // Without the tag, the parser drops a space that the pasted text starts with.
  const doc = new DOMParser().parseFromString("<body>" + html, "text/html");
  if (!isOwn) {
    wordLists(doc);
    // Word and Google Docs leave blank lines to space paragraphs, which the site's design does.
    for (const block of doc.querySelectorAll("p, div, h1, h2, h3, h4, h5, h6"))
      if (!isFilled(block)) block.remove();
    const besideBlock = (br: Element, side: "previousSibling" | "nextSibling") => {
      let node = br[side];
      while (node && !(node instanceof Element) && !node.textContent?.trim()) node = node[side];
      return !node || (node instanceof Element && node.matches(blocks));
    };
    for (const br of doc.querySelectorAll("br"))
      if (
        br.parentElement?.querySelector(blocks) &&
        besideBlock(br, "previousSibling") &&
        besideBlock(br, "nextSibling")
      )
        br.remove();
  }
  // Cells that are pasted in a table go in its cells.
  const outer = [...doc.querySelectorAll("table")].filter(
    (table) => !table.parentElement?.closest("table"),
  );
  const isCells =
    outer.length === 1 && doc.body.textContent?.trim() === outer[0].textContent?.trim();
  if (!tables || (inTable && !isCells)) {
    if (outer.length) told.add(tables ? notes.inTable : notes.off);
    for (const table of outer) {
      const caption = table.caption?.textContent?.trim();
      if (caption) table.before(wrap(doc, "p", [caption]));
      tableAsLines(table);
    }
  } else {
    // Any page can say that it is an editor like this one, so the limit counts there too.
    const isRight = isOwn && !/(col|row)span=/.test(html);
    // A table around other tables may leave them in the text, and they come later in the list.
    for (const table of doc.querySelectorAll("table"))
      if (table.isConnected && (!isRight || isTooLarge(table)))
        simplifyTable(table, (text) => told.add(text));
  }
  if (!isOwn) {
    // The page has the only first-level heading, so a text that uses one moves down a level.
    const down = doc.querySelector("h1") ? 1 : 0;
    for (const heading of doc.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
      const level = Math.min(Number(heading.tagName[1]) + down, 3);
      heading.replaceWith(wrap(doc, `h${level}`, [...heading.childNodes]));
    }
  }
  return { html: doc.body.innerHTML, notes: [...told] };
}
