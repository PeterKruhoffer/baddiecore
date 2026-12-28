// Rich-text editing on the page, with the same editor the CMS form uses.
// bridge.js loads this file only when an editor opens a page with rich text,
// so published pages never download it.
import { Editor, Extension, Node } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { isInTable } from "@tiptap/pm/tables";
import { pastedHtml } from "./paste.js";
import { richTextDocument, safeHref, safeSrc } from "./rich-text.js";
import { canInsertTable, insertTable, isInFirstCell, tableExtensions, tableTools } from "./tables.js";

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

/** Leaves out attributes without a value, so an older CMS does not refuse one it doesn't know. */
const withoutUnset = (_, value) => value || undefined;

/**
 * The document of `editor` in two at the cursor, without the empty lines that leaves at the cut.
 * Undefined when that would leave one side empty.
 */
function splitAtCursor(editor) {
  const { doc, selection } = editor.state;
  if (editor.isActive("table")) return;
  const holds = (node) =>
    node.type === "text" || node.type === "icon" || (node.content ?? []).some(holds);
  const trim = (node, end) => {
    const content = node.content ?? [];
    while (content.length && !holds(content.at(end))) content.splice(end, 1);
    // A table keeps its empty cells.
    if (content.length && content.at(end).type !== "table") trim(content.at(end), end);
  };
  const [before, after] = [doc.cut(0, selection.from), doc.cut(selection.from)].map((half) => half.toJSON());
  if (!holds(before) || !holds(after)) return;
  trim(before, -1);
  trim(after, 0);
  return [JSON.stringify(before, withoutUnset), JSON.stringify(after, withoutUnset)];
}

/** Makes `element` editable in place. `at` is where the editor clicked, if they did. */
export function editRichText({ element, field, at, onChange, onSelection, onLink, onTools, onPasted }) {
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
        document: on("table") ? false : undefined,
      }),
      ...(on("table")
        ? tableExtensions({
            lists: [...(on("bullet_list") ? ["bulletList"] : []), ...(on("ordered_list") ? ["orderedList"] : [])],
            onTools,
          })
        : []),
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
      transformPastedHTML: (html, view) => {
        const tables = on("table");
        const pasted = pastedHtml(html, { tables, inTable: tables && isInTable(view.state) });
        onPasted(pasted.notes);
        return pasted.html;
      },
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
    focus: () => editor.commands.focus(),
    canInsertTable: () => canInsertTable(editor),
    insertTable: () => insertTable(editor),
    tableTools: () => tableTools(editor),
    /** Whether Tab does something in the text: it moves a list item, or goes to the next cell. */
    usesTab: (back) =>
      editor.isActive("table")
        ? !(back && isInFirstCell(editor.state))
        : ["bulletList", "orderedList"].some((list) => editor.isActive(list)),
    split: () => splitAtCursor(editor),
    stop: () => {
      const html = editor.getHTML();
      editor.destroy();
      element.innerHTML = html;
    },
  };
}
