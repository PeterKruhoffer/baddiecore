// Rich-text editing on the page, with the same editor the CMS form uses.
// bridge.js loads this file only when an editor opens a page with rich text,
// so published pages never download it.
import { Editor, Node } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { richTextDocument, safeHref } from "./rich-text.js";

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

/** Makes `element` editable in place. `at` is where the editor clicked. */
export function editRichText({ element, field, at, onChange, onSelection }) {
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
        { "data-site-icon": icon?.id, src: safeHref(icon?.src), alt: icon?.label ?? "" },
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
        link: on("link") && { openOnClick: false, isAllowedUri: (url) => !!safeHref(url) },
        code: false,
        codeBlock: false,
        horizontalRule: false,
        // Otherwise an empty paragraph after a closing list or quote moves the page and is saved.
        trailingNode: false,
      }),
      ...(field.icons.length ? [icon] : []),
    ],
    content: richTextDocument(field.value),
    editorProps: {
      attributes: { role: "textbox", "aria-label": field.label, "aria-multiline": "true" },
    },
    onUpdate: ({ editor }) => onChange(JSON.stringify(editor.getJSON())),
    // Focus leaves the text while its link address is typed; the tools must stay as they are.
    onTransaction: ({ editor }) => {
      if (editor.isFocused) onSelection();
    },
  });
  editor.commands.focus(editor.view.posAtCoords({ left: at.x, top: at.y })?.pos ?? "end");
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
    href: () => editor.getAttributes("link").href ?? "",
    canLink: () => editor.isActive("link") || !editor.state.selection.empty,
    focus: () => editor.commands.focus(),
    /** Links the selection; an empty address removes the link. False when the address is not allowed. */
    link: (href) => {
      if (href && !safeHref(href)) return false;
      const chain = editor.chain().focus().extendMarkRange("link");
      if (href) chain.setLink({ href }).run();
      else chain.unsetLink().run();
      return true;
    },
    stop: () => {
      const html = editor.getHTML();
      editor.destroy();
      element.innerHTML = html;
    },
  };
}
