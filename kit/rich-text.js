// Turns a rich-text field's stored value into HTML. Plain JavaScript with no
// dependencies, so it runs on the server, in any framework and in the browser.
// See docs/headless.md#rich-text.

const escape = (text) =>
  String(text).replace(
    /[&<>"]/g,
    (character) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[character],
  );

const matching = (pattern) => (value) =>
  typeof value === "string" && pattern.test(value) ? value : undefined;
/** The CMS accepts site paths and http(s) URLs for images; check again before writing HTML. */
export const safeSrc = matching(/^(\/(?!\/)|https?:\/\/)[^\s\\]*$/i);
/** Links can also be email addresses and phone numbers. */
export const safeHref = matching(
  /^(\/(?!\/)|https?:\/\/|mailto:(\?|[^\s\\]*@)|tel:[^\s\\]*\d)[^\s\\]*$/i,
);

/** An address without its closing slash, to put before a path. */
export const base = (url) => url.replace(/\/$/, "");

/** A stored address as your app links to it, if it is safe. Files in the media library are on the CMS. */
export const publicHref = (value, cmsUrl = "") => {
  const href = safeHref(value);
  return href?.startsWith("/media/") ? base(cmsUrl) + href : href;
};

/** The stored value as a Tiptap document. Text saved before the field was rich text is literal. */
export function richTextDocument(value) {
  if (value.trimStart().startsWith("{")) {
    try {
      const doc = JSON.parse(value);
      if (doc.type === "doc" && Array.isArray(doc.content)) return doc;
    } catch {}
  }
  return {
    type: "doc",
    content: value
      .split("\n")
      .map((text) => ({ type: "paragraph", ...(text && { content: [{ type: "text", text }] }) })),
  };
}

const marks = { bold: "strong", italic: "em", underline: "u", strike: "s" };
const blocks = {
  paragraph: "p",
  bulletList: "ul",
  orderedList: "ol",
  listItem: "li",
  blockquote: "blockquote",
};

/**
 * HTML for a rich-text value, with all text escaped.
 * @param {string | undefined} value
 * @param {{ icons?: { id: string, label: string, src: string }[], cmsUrl?: string }} [options]
 *   The field's site icons, and the CMS address that links to files in the media library load from.
 */
export function richTextHtml(value, { icons = [], cmsUrl } = {}) {
  if (!value) return "";
  function html(node) {
    const children = () => (node.content ?? []).map(html).join("");
    if (node.type === "doc") return children();
    if (node.type === "hardBreak") return "<br>";
    if (node.type === "heading") {
      const tag = node.attrs?.level === 3 ? "h3" : "h2";
      return `<${tag}>${children()}</${tag}>`;
    }
    if (node.type === "text" || node.type === "icon") {
      const icon = node.type === "icon" && icons.find((icon) => icon.id === node.attrs?.id);
      if (node.type === "icon" && !safeSrc(icon?.src)) return "";
      let inline = icon
        ? `<img data-site-icon="${escape(icon.id)}" src="${escape(icon.src)}" alt="${escape(icon.label)}">`
        : escape(node.text);
      for (const { type, attrs } of node.marks ?? []) {
        const href = type === "link" && publicHref(attrs?.href, cmsUrl);
        const newTab = attrs?.new_tab === true ? ' target="_blank" rel="noopener"' : "";
        if (href) inline = `<a href="${escape(href)}"${newTab}>${inline}</a>`;
        else if (Object.hasOwn(marks, type)) inline = `<${marks[type]}>${inline}</${marks[type]}>`;
      }
      return inline;
    }
    if (node.type === "table") {
      const isHead = (row) => !!row?.content?.every((cell) => cell.type === "tableHeader");
      const rows = (node.content ?? []).map((row) => {
        const cells = (row.content ?? []).map((cell) => {
          const [tag, scope] =
            cell.type === "tableHeader" ? ["th", ` scope="${isHead(row) ? "col" : "row"}"`] : ["td", ""];
          return `<${tag}${scope}>${(cell.content ?? []).map(html).join("")}</${tag}>`;
        });
        return `<tr>${cells.join("")}</tr>`;
      });
      const head = isHead(node.content?.[0]) ? `<thead>${rows.shift()}</thead>` : "";
      // Your stylesheet says how a striped table looks. See docs/headless.md#rich-text.
      const striped = node.attrs?.striped === true ? " data-striped" : "";
      // A wide table scrolls sideways on a phone, also by keyboard, which needs the focus.
      return `<div style="overflow-x: auto" tabindex="0"><table${striped}>${head}<tbody>${rows.join("")}</tbody></table></div>`;
    }
    if (!Object.hasOwn(blocks, node.type)) return "";
    const start = node.type === "orderedList" && Number(node.attrs?.start);
    return `<${blocks[node.type]}${start > 1 ? ` start="${start}"` : ""}>${children()}</${blocks[node.type]}>`;
  }
  return html(richTextDocument(value));
}
