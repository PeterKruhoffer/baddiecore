import type { JSONContent } from "@tiptap/core";
import type { PageLink, PageSummary, RichTextConfig, RichTextFeature } from "../types";

export const richTextFeatures: { id: RichTextFeature; label: string }[] = [
  { id: "bold", label: "Bold" },
  { id: "italic", label: "Italic" },
  { id: "underline", label: "Underline" },
  { id: "strike", label: "Strikethrough" },
  { id: "heading", label: "Headings" },
  { id: "bullet_list", label: "Bullet list" },
  { id: "ordered_list", label: "Numbered list" },
  { id: "blockquote", label: "Quote" },
  { id: "link", label: "Link" },
];
export const defaultRichTextFeatures = richTextFeatures.map((feature) => feature.id);

/** What a stored link may point to: what `safeSrc` takes, or an email address or phone number. */
export function safeHref(href?: string): string | undefined {
  return /^(mailto:(\?|[^\s\\]*@)|tel:[^\s\\]*\d)[^\s\\]*$/i.test(href ?? "")
    ? href
    : safeSrc(href);
}

/** The address to store for what an editor typed. An email address needs no `mailto:`. */
export const typedHref = (typed: string) =>
  typed.trim().replace(/^[^\s@:/?#\\]+@[^\s@:/?#\\]+\.[^\s@:/?#\\]+$/, "mailto:$&");

/** The page that a site path leads to, also with a query or fragment such as `#team` after it. */
export const pageAt = (href: string, pages: Pick<PageLink, "id" | "slug">[]) =>
  pages.find((page) => page.slug === href.replace(/[?#].*/, ""));

/** What to tell someone who typed a site path that no page in `pages` has, now or before a move. */
export function pathNotice(typed: string, pages: Pick<PageSummary, "slug" | "aliases">[]) {
  const href = typed.trim();
  if (!href.startsWith("/") || href.startsWith("//") || href.startsWith("/media/")) return;
  const path = href.replace(/[?#].*/, "").replace(/\/+$/, "") || "/";
  if (pages.some((page) => page.slug === path || page.aliases.includes(path))) return;
  return "No page you can see has this address, so the link may not work. Check the spelling.";
}

/** Where a stored link leads now: a link that names a page follows it when the page moves. */
export function linkAddress(
  link: { href?: string | null; page?: string | null },
  pages: Pick<PageLink, "id" | "slug">[],
): string {
  const href = link.href ?? "";
  const page = pages.find((page) => page.id === link.page);
  return page ? page.slug + (/[?#].*/.exec(href)?.[0] ?? "") : href;
}

/** Where an image may load from: a site path or an http(s) URL. */
export function safeSrc(href?: string): string | undefined {
  // Match the server's relative-path or HTTP(S) policy before URL normalization.
  // oxlint-disable-next-line no-control-regex
  if (!href || /[\u0000-\u0020\u007f\\\s]/.test(href) || href.startsWith("//")) return;
  if (href.startsWith("/")) return href;
  try {
    const url = new URL(href);
    if (url.protocol === "http:" || url.protocol === "https:") return href;
  } catch {}
}

export function richTextDocument(value: string): JSONContent {
  if (value.trimStart().startsWith("{")) {
    try {
      const doc = JSON.parse(value);
      if (doc.type === "doc" && Array.isArray(doc.content)) return doc;
    } catch {}
  }
  // Do not pass legacy strings to Tiptap's HTML parser.
  return {
    type: "doc",
    content: value.split("\n").map((text) => ({
      type: "paragraph",
      ...(text ? { content: [{ type: "text", text }] } : {}),
    })),
  };
}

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

/**
 * Rich text cannot hold a table. A row becomes a line with its cells apart, as in
 * "Week 1 | 31 meetings". A row with more than one block of text in a cell keeps them as blocks,
 * since tables also lay out pages.
 */
function tablesAsLines(doc: Document) {
  const wrap = (tag: string, content: (Node | string)[]) => {
    const element = doc.createElement(tag);
    element.append(...content);
    return element;
  };
  const blocks = "p, div, h1, h2, h3, h4, h5, h6, ul, ol, blockquote, pre";
  // Inner tables come last in the list, so each is gone before the one around it is read.
  for (const table of [...doc.querySelectorAll("table")].reverse()) {
    const lines = [...table.rows].flatMap((row) => {
      if (!row.textContent?.trim()) return [];
      const cells = [...row.cells].map((cell) => {
        const inner = [...cell.querySelectorAll(blocks)].filter((e) => !e.querySelector(blocks));
        const text = inner.length === 1 && inner[0].matches("p, div") ? inner[0] : cell;
        const line = text.textContent?.trim() === cell.textContent?.trim() && inner.length < 2;
        return line && !text.querySelector(blocks) ? [...text.childNodes] : undefined;
      });
      if (!cells.every((cell) => cell !== undefined))
        return [...row.cells].map((cell) => wrap("div", [...cell.childNodes]));
      return [
        wrap(
          "p",
          cells.flatMap((cell, i) => (i ? [" | ", ...cell] : cell)),
        ),
      ];
    });
    const caption = table.caption?.textContent?.trim();
    table.replaceWith(...(caption ? [wrap("p", [caption])] : []), ...lines);
  }
}

/** Pasted HTML as rich text can hold it, with the headings, lists and tables of Word and Google Docs. */
export function pastedHtml(html: string): string {
  // What was copied from an editor like this one is right already, blank lines included.
  if (html.includes("data-pm-slice")) return html;
  // Without the tag, the parser drops a space that the pasted text starts with.
  const doc = new DOMParser().parseFromString("<body>" + html, "text/html");
  wordLists(doc);
  // Word and Google Docs leave blank lines to space paragraphs, which the site's design does.
  for (const block of doc.querySelectorAll("p, div, h1, h2, h3, h4, h5, h6"))
    if (!block.textContent?.trim() && !block.querySelector("img[data-site-icon]")) block.remove();
  const blocks = "p, div, h1, h2, h3, h4, h5, h6, ul, ol, blockquote, table";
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
  tablesAsLines(doc);
  // The page has the only first-level heading, so a text that uses one moves down a level.
  const down = doc.querySelector("h1") ? 1 : 0;
  for (const heading of doc.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    const level = Math.min(Number(heading.tagName[1]) + down, 3);
    const moved = doc.createElement(`h${level}`);
    moved.append(...heading.childNodes);
    heading.replaceWith(moved);
  }
  return doc.body.innerHTML;
}

export function richTextPlainText(value: string, config?: RichTextConfig): string {
  function text(node: JSONContent, depth = 0): string {
    if (depth > 20) return "";
    if (node.type === "text") return node.text ?? "";
    if (node.type === "hardBreak") return "\n";
    if (node.type === "icon")
      return config?.icons?.find((icon) => icon.id === node.attrs?.id)?.label ?? "";
    const separator = node.type === "paragraph" || node.type === "heading" ? "" : "\n";
    return (node.content ?? []).map((node) => text(node, depth + 1)).join(separator);
  }
  return text(richTextDocument(value));
}
