// Rich-text editing on the page, with the same editor the CMS form uses.
// bridge.js loads this file only when an editor opens a page with rich text,
// so published pages never download it.
import { Editor, Extension, Node } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { richTextDocument, safeHref, safeSrc } from "./rich-text.js";

const names = { bullet_list: "bulletList", ordered_list: "orderedList" };
const toggles = {
  bold: "toggleBold",
  italic: "toggleItalic",
  underline: "toggleUnderline",
  strike: "toggleStrike",
  bullet_list: "toggleBulletList",
  ordered_list: "toggleOrderedList",
  blockquote: "toggleBlockquote",
};

// The same attribute the CMS form gives a link. Tiptap marks every link target="_blank" by
// itself, so `target` cannot say what an editor chose.
const linkAttributes = Extension.create({
  name: "linkAttributes",
  addGlobalAttributes: () => [
    {
      types: ["link"],
      attributes: {
        new_tab: {
          default: false,
          parseHTML: (link) => link.hasAttribute("data-new-tab"),
          renderHTML: ({ new_tab }) => (new_tab ? { "data-new-tab": "" } : {}),
        },
        // The page a link leads to, so the link follows the page when it moves.
        page: {
          default: null,
          parseHTML: (link) => link.getAttribute("data-page"),
          renderHTML: ({ page }) => (page ? { "data-page": page } : {}),
        },
      },
    },
  ],
});

/** Word copies a list as paragraphs, each with its bullet or number as text and its level in a style. */
function wordLists(doc) {
  let open = [];
  for (const line of doc.querySelectorAll('p[style*="mso-list"]')) {
    const [, id, digits] = /mso-list:\s*(l\d+)\s+level(\d+)/i.exec(line.getAttribute("style") ?? "") ?? [];
    const marker = line.querySelector('[style*="mso-list:Ignore" i]');
    if (!id || !marker) continue;
    const label = marker.textContent.trim();
    const tag = /^\(?[\w.]+[.)]$/.test(label) ? "ol" : "ul";
    const level = Number(digits);
    const key = id + tag;
    if (line.previousElementSibling !== open[0]?.list) open = [];
    while (open.length && (open.at(-1).level > level || (open.at(-1).level === level && open.at(-1).key !== key)))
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
    open.at(-1).list.append(item);
    line.remove();
  }
}

/**
 * Rich text cannot hold a table. A row becomes a line with its cells apart, as in
 * "Week 1 | 31 meetings". A row with more than one block of text in a cell keeps them as blocks,
 * since tables also lay out pages.
 */
function tablesAsLines(doc) {
  const wrap = (tag, content) => {
    const element = doc.createElement(tag);
    element.append(...content);
    return element;
  };
  const blocks = "p, div, h1, h2, h3, h4, h5, h6, ul, ol, blockquote, pre";
  // Inner tables come last in the list, so each is gone before the one around it is read.
  for (const table of [...doc.querySelectorAll("table")].reverse()) {
    const lines = [...table.rows].flatMap((row) => {
      if (!row.textContent.trim()) return [];
      const cells = [...row.cells].map((cell) => {
        const inner = [...cell.querySelectorAll(blocks)].filter((e) => !e.querySelector(blocks));
        const text = inner.length === 1 && inner[0].matches("p, div") ? inner[0] : cell;
        const line = text.textContent.trim() === cell.textContent.trim() && inner.length < 2;
        return line && !text.querySelector(blocks) ? [...text.childNodes] : undefined;
      });
      if (!cells.every((cell) => cell !== undefined))
        return [...row.cells].map((cell) => wrap("div", [...cell.childNodes]));
      return [wrap("p", cells.flatMap((cell, i) => (i ? [" | ", ...cell] : cell)))];
    });
    const caption = table.caption?.textContent.trim();
    table.replaceWith(...(caption ? [wrap("p", [caption])] : []), ...lines);
  }
}

/**
 * Pasted HTML as rich text can hold it, with the headings, lists and tables of Word and Google
 * Docs. web/src/lib/richtext.ts has the same functions.
 */
function pastedHtml(html) {
  // What was copied from an editor like this one is right already, blank lines included.
  if (html.includes("data-pm-slice")) return html;
  // Without the tag, the parser drops a space that the pasted text starts with.
  const doc = new DOMParser().parseFromString("<body>" + html, "text/html");
  wordLists(doc);
  // Word and Google Docs leave blank lines to space paragraphs, which the site's design does.
  for (const block of doc.querySelectorAll("p, div, h1, h2, h3, h4, h5, h6"))
    if (!block.textContent.trim() && !block.querySelector("img[data-site-icon]")) block.remove();
  const blocks = "p, div, h1, h2, h3, h4, h5, h6, ul, ol, blockquote, table";
  const besideBlock = (br, side) => {
    let node = br[side];
    while (node && !(node instanceof Element) && !node.textContent.trim()) node = node[side];
    return !node || (node instanceof Element && node.matches(blocks));
  };
  for (const br of doc.querySelectorAll("br"))
    if (br.parentElement.querySelector(blocks) && besideBlock(br, "previousSibling") && besideBlock(br, "nextSibling"))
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

/** Leaves out attributes without a value, so an older CMS does not refuse one it doesn't know. */
const withoutUnset = (_, value) => value || undefined;

/**
 * The document of `editor` in two at the cursor, without the empty lines that leaves at the cut.
 * Undefined when that would leave one side empty.
 */
function splitAtCursor(editor) {
  const { doc, selection } = editor.state;
  const holds = (node) =>
    node.type === "text" || node.type === "icon" || (node.content ?? []).some(holds);
  const trim = (node, end) => {
    const content = node.content ?? [];
    while (content.length && !holds(content.at(end))) content.splice(end, 1);
    if (content.length) trim(content.at(end), end);
  };
  const [before, after] = [doc.cut(0, selection.from), doc.cut(selection.from)].map((half) => half.toJSON());
  if (!holds(before) || !holds(after)) return;
  trim(before, -1);
  trim(after, 0);
  return [JSON.stringify(before, withoutUnset), JSON.stringify(after, withoutUnset)];
}

/** Makes `element` editable in place. `at` is where the editor clicked, if they did. */
export function editRichText({ element, field, at, onChange, onSelection, onLink }) {
  const on = (feature) => field.features.includes(feature);
  const lists = on("bullet_list") || on("ordered_list");
  const icon = Node.create({
    name: "icon",
    inline: true,
    group: "inline",
    atom: true,
    addAttributes: () => ({ id: { default: null } }),
    parseHTML: () => [
      { tag: "img[data-site-icon]", getAttrs: (img) => ({ id: img.dataset.siteIcon }) },
    ],
    renderHTML: ({ node }) => {
      const icon = field.icons.find((icon) => icon.id === node.attrs.id);
      return [
        "img",
        { "data-site-icon": icon?.id, src: safeSrc(icon?.src), alt: icon?.label ?? "" },
      ];
    },
  });
  const editor = new Editor({
    element: { mount: element },
    extensions: [
      StarterKit.configure({
        bold: on("bold") && {},
        italic: on("italic") && {},
        underline: on("underline") && {},
        strike: on("strike") && {},
        heading: on("heading") && { levels: [2, 3] },
        bulletList: on("bullet_list") && {},
        orderedList: on("ordered_list") && {},
        listItem: lists && {},
        listKeymap: lists && {},
        blockquote: on("blockquote") && {},
        link: on("link") && {
          openOnClick: false,
          isAllowedUri: (url) => !!safeHref(url),
          HTMLAttributes: { target: null, rel: null },
        },
        code: false,
        codeBlock: false,
        horizontalRule: false,
        // Otherwise an empty paragraph after a closing list or quote moves the page and is saved.
        trailingNode: false,
      }),
      ...(on("link")
        ? [
            linkAttributes,
            Extension.create({
              name: "linkShortcut",
              addKeyboardShortcuts: () => ({ "Mod-k": () => (onLink(), true) }),
            }),
          ]
        : []),
      ...(field.icons.length ? [icon] : []),
    ],
    content: richTextDocument(field.value),
    editorProps: {
      transformPastedHTML: pastedHtml,
      attributes: { role: "textbox", "aria-label": field.label, "aria-multiline": "true" },
    },
    onUpdate: ({ editor }) => onChange(JSON.stringify(editor.getJSON(), withoutUnset)),
    // Focus leaves the text while its link address is typed; the tools must stay as they are.
    onTransaction: ({ editor }) => {
      if (editor.isFocused) onSelection();
    },
  });
  const pressed = at && editor.view.posAtCoords({ left: at.x, top: at.y })?.pos;
  editor.commands.focus(pressed ?? "end");
  return {
    active: (feature) => editor.isActive(names[feature] ?? feature),
    toggle: (feature) => {
      const chain = editor.chain().focus();
      // One button steps through paragraph, large heading and small heading.
      if (feature === "heading") {
        if (editor.isActive("heading", { level: 2 })) chain.setHeading({ level: 3 }).run();
        else if (editor.isActive("heading")) chain.setParagraph().run();
        else chain.setHeading({ level: 2 }).run();
      } else chain[toggles[feature]]().run();
    },
    canLink: () => editor.isActive("link") || !editor.state.selection.empty,
    /** The link under the cursor. */
    link: () => {
      const { href, page, new_tab } = editor.getAttributes("link");
      return href ? { href, page, new_tab } : undefined;
    },
    /** Links the selection. Null removes the link, and undefined leaves the text as it was. */
    setLink: (link) => {
      const chain = editor.chain().focus();
      if (link === undefined) chain.run();
      else if (!link) chain.extendMarkRange("link").unsetLink().run();
      else if (safeHref(link.href)) {
        const { href, page = null, new_tab = false } = link;
        chain.extendMarkRange("link").setMark("link", { href, page, new_tab }).run();
      }
    },
    split: () => splitAtCursor(editor),
    stop: () => {
      const html = editor.getHTML();
      editor.destroy();
      element.innerHTML = html;
    },
  };
}
