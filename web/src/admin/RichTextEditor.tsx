// oxlint-disable-next-line no-restricted-imports -- gives Tiptap the text that something else changed, such as undo or a restored version
import { createEffect, createMemo, createSignal, For, onSettled, Show, untrack } from "solid-js";
import { isInTable } from "@tiptap/pm/tables";
import { Editor, Extension, Node, type JSONContent } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import * as stylex from "@stylexjs/stylex";
import type { Field, Media, PageSummary, RichTextFeature } from "../types";
import {
  defaultRichTextFeatures,
  richTextDocument,
  richTextFeatures,
  safeHref,
  safeSrc,
} from "../lib/richtext";
import { pastedHtml } from "../lib/paste";
import { canInsertTable, insertTable, tableExtensions, tableTools } from "../lib/tables";
import { richTextStyles } from "../components/RichText";
import { common } from "../common.stylex";
import { LinkForm, type Link } from "./LinkForm";

/** What a stored link holds besides Tiptap's own attributes. The kit's editor has a copy. */
const linkAttributes = Extension.create({
  name: "linkAttributes",
  addGlobalAttributes: () => [
    {
      types: ["link"],
      attributes: {
        // Tiptap marks every link target="_blank" by itself, so `target` cannot say what an
        // editor chose.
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

/**
 * The document of `editor` in two at the cursor, without the empty lines that leaves at the cut.
 * Undefined when that would leave one side empty.
 */
function splitAtCursor(editor: Editor): [string, string] | undefined {
  const { doc, selection } = editor.state;
  if (editor.isActive("table")) return;
  const holds = (node: JSONContent): boolean =>
    node.type === "text" || node.type === "icon" || (node.content ?? []).some(holds);
  const trim = (node: JSONContent, end: 0 | -1) => {
    const content = node.content ?? [];
    while (content.length && !holds(content.at(end)!)) content.splice(end, 1);
    // A table keeps its empty cells.
    if (content.length && content.at(end)!.type !== "table") trim(content.at(end)!, end);
  };
  const [before, after] = [doc.cut(0, selection.from), doc.cut(selection.from)].map(
    (half) => half.toJSON() as JSONContent,
  );
  if (!holds(before) || !holds(after)) return;
  trim(before, -1);
  trim(after, 0);
  return [JSON.stringify(before), JSON.stringify(after)];
}

const styles = stylex.create({
  frame: {
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    position: "relative",
  },
  toolbar: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    gap: "6px 0",
    padding: 6,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
    backgroundColor: "var(--surface)",
    borderTopLeftRadius: 4,
    borderTopRightRadius: 4,
  },
  group: {
    display: "flex",
    alignItems: "center",
    gap: 2,
    paddingInline: 6,
    borderRightWidth: 1,
    borderRightStyle: "solid",
    borderRightColor: "var(--line)",
  },
  history: { borderRightWidth: 0, marginLeft: "auto" },
  button: {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    width: 36,
    height: 36,
    padding: 0,
    fontSize: 18,
    borderWidth: 0,
    backgroundColor: { default: "transparent", ":hover": "var(--line)" },
    outlineColor: "var(--accent)",
    outlineOffset: 2,
    opacity: { default: 1, ":disabled": 0.35 },
    cursor: { default: "pointer", ":disabled": "default" },
  },
  wordButton: { width: "auto", padding: "0 8px", fontSize: 12 },
  tableTools: { paddingBlock: 2, gap: 0 },
  tableTool: { fontWeight: 400, padding: "0 6px" },
  notice: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 8,
    margin: 0,
    borderWidth: "0 0 1px",
    fontSize: 13,
  },
  // The form is as wide as the screen, whatever the table needs.
  tableBox: { contain: "inline-size" },
  cell: {
    backgroundColor: {
      default: null,
      ":is(.selectedCell)": "color-mix(in srgb, var(--cut) 20%, transparent)",
    },
  },
  header: {
    backgroundColor: {
      default: "color-mix(in srgb, currentColor 7%, transparent)",
      ":is(.selectedCell)": "color-mix(in srgb, var(--cut) 20%, transparent)",
    },
  },
  active: { backgroundColor: "var(--wash)", color: "var(--accent)" },
  glyph: { fontWeight: 700 },
  italic: { fontFamily: "Georgia, serif", fontStyle: "italic" },
  underline: { textDecoration: "underline" },
  strike: { textDecoration: "line-through" },
  input: {
    minHeight: 140,
    padding: 12,
    fontSize: 13,
    outlineStyle: { default: "none", ":focus-visible": "solid" },
    outlineColor: "var(--accent)",
    outlineWidth: 2,
    outlineOffset: -2,
  },
  linkForm: {
    position: "absolute",
    top: "calc(100% + 6px)",
    right: 0,
    zIndex: 20,
    width: 340,
    maxWidth: "100%",
    padding: 16,
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: 6,
    boxShadow: "var(--shadow-menu)",
    fontSize: 13,
    fontWeight: 400,
  },
  toolbarWrap: { position: "relative" },
  select: {
    width: "auto",
    maxWidth: "100%",
    padding: "7px 4px",
    height: 36,
    backgroundColor: "transparent",
    borderWidth: 0,
    fontSize: 12,
  },
});

function ToolIcon(p: { name: string }) {
  const paths: Record<string, string> = {
    bullet_list: "M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01",
    ordered_list: "M10 6h10M10 12h10M10 18h10M3 4h1v5M3 9h2M3 13c0-2 3-2 3 0 0 1-3 2-3 4h3",
    blockquote: "M9 5H4v7h5v-7ZM4 12c0 4 2 6 5 7M20 5h-5v7h5v-7ZM15 12c0 4 2 6 5 7",
    table: "M3 5h18v14H3zM3 10h18M3 14.5h18M9 5v14M15 5v14",
    link: "m10 13 4-4M8 16l-1 1a4 4 0 0 1-6-6l4-4a4 4 0 0 1 6 0M16 8l1-1a4 4 0 0 1 6 6l-4 4a4 4 0 0 1-6 0",
    undo: "M9 5 4 10l5 5M4 10h10a6 6 0 0 1 0 12",
    redo: "m15 5 5 5-5 5M20 10H10a6 6 0 0 0 0 12",
  };
  return (
    <svg
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d={paths[p.name]} />
    </svg>
  );
}

export function RichTextEditor(p: {
  field: Field;
  pages: PageSummary[];
  media: Media[];
  onMediaUploaded: () => Promise<void>;
  value: string;
  onChange: (value: string) => void;
  /** Splits the text in two components, when there is room for one more. */
  onSplit?: (halves: [string, string]) => void;
}) {
  let host!: HTMLDivElement;
  const [editor, setEditor] = createSignal<Editor>();
  const [version, setVersion] = createSignal(0);
  const [showLink, setShowLink] = createSignal(false);
  /** What pasting left out or changed. */
  const [pasteNotes, setPasteNotes] = createSignal<string[]>([]);
  /** The link under the cursor. */
  const link = (): Link | undefined => {
    const { href, page, new_tab } = editor()?.getAttributes("link") ?? {};
    return href ? { href, page: page ?? null, new_tab: new_tab === true } : undefined;
  };
  let linkPanel!: HTMLDivElement;
  let toolbar!: HTMLDivElement;
  let tableBar: HTMLDivElement | undefined;
  const glyphs: Partial<Record<RichTextFeature, string>> = {
    bold: "B",
    italic: "I",
    underline: "U",
    strike: "S",
  };
  const features = () => p.field.richtext?.features ?? defaultRichTextFeatures;
  const icons = () => p.field.richtext?.icons ?? [];
  const enabled = (feature: RichTextFeature) => features().includes(feature);

  onSettled(() => {
    const icon = Node.create({
      name: "icon",
      inline: true,
      group: "inline",
      atom: true,
      addAttributes: () => ({ id: { default: null } }),
      parseHTML: () => [
        {
          tag: "img[data-site-icon]",
          getAttrs: (element) => {
            const id = element.getAttribute("data-site-icon");
            return icons().some((icon) => icon.id === id) ? { id } : false;
          },
        },
      ],
      renderHTML: ({ node }) => {
        const icon = icons().find((icon) => icon.id === node.attrs.id);
        return [
          "img",
          {
            "data-site-icon": icon?.id,
            src: safeSrc(icon?.src),
            alt: icon?.label ?? "",
            ...stylex.attrs(richTextStyles.icon),
          },
        ];
      },
    });
    const lists = [
      ...(enabled("bullet_list") ? ["bulletList"] : []),
      ...(enabled("ordered_list") ? ["orderedList"] : []),
    ];
    const instance = new Editor({
      element: host,
      extensions: [
        StarterKit.configure({
          bold: enabled("bold") ? {} : false,
          italic: enabled("italic") ? {} : false,
          underline: enabled("underline") ? {} : false,
          strike: enabled("strike") ? {} : false,
          paragraph: { HTMLAttributes: stylex.attrs(richTextStyles.paragraph) },
          heading: enabled("heading")
            ? { levels: [2, 3], HTMLAttributes: stylex.attrs(richTextStyles.heading) }
            : false,
          bulletList: enabled("bullet_list") ? {} : false,
          orderedList: enabled("ordered_list") ? {} : false,
          listItem: enabled("bullet_list") || enabled("ordered_list") ? {} : false,
          listKeymap: enabled("bullet_list") || enabled("ordered_list") ? {} : false,
          blockquote: enabled("blockquote")
            ? { HTMLAttributes: stylex.attrs(richTextStyles.quote) }
            : false,
          link: enabled("link")
            ? {
                openOnClick: false,
                isAllowedUri: (url) => !!safeHref(url),
                HTMLAttributes: { target: null, rel: null },
              }
            : false,
          code: false,
          codeBlock: false,
          horizontalRule: false,
          document: enabled("table") ? false : undefined,
        }),
        ...(enabled("table")
          ? tableExtensions({
              lists,
              attributes: {
                box: stylex.attrs(richTextStyles.table, styles.tableBox),
                table: stylex.attrs(richTextStyles.grid),
                striped: stylex.attrs(richTextStyles.striped),
                row: stylex.attrs(richTextStyles.row),
                cell: stylex.attrs(richTextStyles.cell, styles.cell),
                header: stylex.attrs(richTextStyles.cell, richTextStyles.header, styles.header),
              },
              onTools: () =>
                (tableBar?.isConnected ? tableBar : toolbar).querySelector("button")?.focus(),
            })
          : []),
        ...(enabled("link")
          ? [
              linkAttributes,
              Extension.create({
                name: "linkShortcut",
                addKeyboardShortcuts: () => ({ "Mod-k": () => (toggle("link"), true) }),
              }),
            ]
          : []),
        ...(icons().length ? [icon] : []),
      ],
      content: untrack(() => richTextDocument(p.value)),
      editorProps: {
        transformPastedHTML: (html, view) => {
          const pasted = pastedHtml(html, {
            tables: enabled("table"),
            inTable: enabled("table") && isInTable(view.state),
          });
          setPasteNotes(pasted.notes);
          return pasted.html;
        },
        attributes: {
          ...stylex.attrs(richTextStyles.content, styles.input),
          role: "textbox",
          "aria-label": p.field.label,
          "aria-multiline": "true",
          "aria-required": String(p.field.required),
        },
      },
      onUpdate: ({ editor }) => p.onChange(JSON.stringify(editor.getJSON())),
      onTransaction: () => setVersion((value) => value + 1),
    });
    setEditor(instance);
    return () => instance.destroy();
  });
  createEffect(
    () => ({ value: p.value, editor: editor() }),
    ({ value, editor }) => {
      if (editor && JSON.stringify(editor.getJSON()) !== JSON.stringify(richTextDocument(value))) {
        editor.commands.setContent(richTextDocument(value), { emitUpdate: false });
      }
    },
  );
  function active(feature: RichTextFeature) {
    version();
    const name =
      feature === "bullet_list"
        ? "bulletList"
        : feature === "ordered_list"
          ? "orderedList"
          : feature;
    return editor()?.isActive(name) ?? false;
  }
  function toggle(feature: RichTextFeature) {
    const chain = editor()?.chain().focus();
    if (!chain) return;
    switch (feature) {
      case "bold":
        chain.toggleBold().run();
        break;
      case "italic":
        chain.toggleItalic().run();
        break;
      case "underline":
        chain.toggleUnderline().run();
        break;
      case "strike":
        chain.toggleStrike().run();
        break;
      case "heading":
        chain.toggleHeading({ level: 2 }).run();
        break;
      case "bullet_list":
        chain.toggleBulletList().run();
        break;
      case "ordered_list":
        chain.toggleOrderedList().run();
        break;
      case "blockquote":
        chain.toggleBlockquote().run();
        break;
      case "table":
        insertTable(editor()!);
        break;
      case "link":
        setShowLink(!showLink());
        if (showLink())
          queueMicrotask(() => linkPanel.querySelector<HTMLInputElement>("input:checked")?.focus());
        break;
    }
  }
  function closeLink() {
    setShowLink(false);
    editor()?.commands.focus();
  }
  const tools = createMemo(() => {
    version();
    const instance = editor();
    return instance ? tableTools(instance) : [];
  });
  const tool = (feature: { id: RichTextFeature; label: string }) => (
    <button
      type="button"
      {...stylex.attrs(
        common.button,
        styles.button,
        (active(feature.id) || (feature.id === "link" && showLink())) && styles.active,
      )}
      aria-label={feature.label}
      title={feature.label}
      aria-pressed={active(feature.id) ? "true" : "false"}
      aria-expanded={feature.id === "link" ? (showLink() ? "true" : "false") : undefined}
      disabled={feature.id === "table" && (version(), !!editor() && !canInsertTable(editor()!))}
      onMouseDown={(e) => e.preventDefault()}
      onClick={() => toggle(feature.id)}
    >
      <Show when={glyphs[feature.id]} fallback={<ToolIcon name={feature.id} />}>
        <span
          aria-hidden="true"
          {...stylex.attrs(
            styles.glyph,
            feature.id === "italic" && styles.italic,
            feature.id === "underline" && styles.underline,
            feature.id === "strike" && styles.strike,
          )}
        >
          {glyphs[feature.id]}
        </span>
      </Show>
    </button>
  );
  return (
    <div {...stylex.attrs(styles.frame)}>
      <div
        {...stylex.attrs(styles.toolbarWrap)}
        onFocusOut={(e) => {
          if (e.relatedTarget instanceof HTMLElement && !e.currentTarget.contains(e.relatedTarget))
            setShowLink(false);
        }}
      >
        <div
          ref={(element) => {
            toolbar = element;
          }}
          {...stylex.attrs(styles.toolbar)}
          role="group"
          aria-label={`${p.field.label} formatting`}
        >
          <Show when={enabled("heading")}>
            <div {...stylex.attrs(styles.group)}>
              <select
                {...stylex.attrs(common.control, styles.select)}
                aria-label="Text style"
                value={
                  (version(),
                  editor()?.isActive("heading", { level: 2 })
                    ? "2"
                    : editor()?.isActive("heading", { level: 3 })
                      ? "3"
                      : "paragraph")
                }
                onChange={(e) => {
                  const value = e.currentTarget.value;
                  const chain = editor()?.chain().focus();
                  if (value === "paragraph") chain?.setParagraph().run();
                  else chain?.setHeading({ level: Number(value) as 2 | 3 }).run();
                }}
              >
                <option value="paragraph">Paragraph</option>
                <option value="2">Heading 2</option>
                <option value="3">Heading 3</option>
              </select>
            </div>
          </Show>
          <For
            each={[
              ["bold", "italic", "underline", "strike"],
              ["bullet_list", "ordered_list", "blockquote"],
              ["link", "table"],
            ]}
          >
            {(group) => (
              <Show when={group.some((feature) => enabled(feature as RichTextFeature))}>
                <div {...stylex.attrs(styles.group)}>
                  <For
                    each={richTextFeatures.filter(
                      (feature) => group.includes(feature.id) && enabled(feature.id),
                    )}
                  >
                    {tool}
                  </For>
                </div>
              </Show>
            )}
          </For>
          <Show when={icons().length}>
            <div {...stylex.attrs(styles.group)}>
              <select
                {...stylex.attrs(common.control, styles.select)}
                aria-label="Insert site icon"
                value=""
                onChange={(e) => {
                  if (!e.currentTarget.value) return;
                  editor()
                    ?.chain()
                    .focus()
                    .insertContent({ type: "icon", attrs: { id: e.currentTarget.value } })
                    .run();
                  e.currentTarget.value = "";
                }}
              >
                <option value="">Site icon</option>
                <For each={icons()}>{(icon) => <option value={icon.id}>{icon.label}</option>}</For>
              </select>
            </div>
          </Show>
          <Show when={p.onSplit}>
            {(onSplit) => {
              const halves = () => {
                version();
                const instance = editor();
                return instance && splitAtCursor(instance);
              };
              return (
                <div {...stylex.attrs(styles.group)}>
                  <button
                    type="button"
                    {...stylex.attrs(common.button, styles.button, styles.wordButton)}
                    title="Split here, to put something in between"
                    disabled={!halves()}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => onSplit()(halves()!)}
                  >
                    Split
                  </button>
                </div>
              );
            }}
          </Show>
          <div {...stylex.attrs(styles.group, styles.history)}>
            <button
              type="button"
              {...stylex.attrs(common.button, styles.button)}
              aria-label="Undo"
              title="Undo"
              disabled={(version(), !editor()?.can().undo())}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => editor()?.chain().focus().undo().run()}
            >
              <ToolIcon name="undo" />
            </button>
            <button
              type="button"
              {...stylex.attrs(common.button, styles.button)}
              aria-label="Redo"
              title="Redo"
              disabled={(version(), !editor()?.can().redo())}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => editor()?.chain().focus().redo().run()}
            >
              <ToolIcon name="redo" />
            </button>
          </div>
        </div>
        <Show when={tools().length}>
          <div
            ref={(element) => {
              tableBar = element;
            }}
            {...stylex.attrs(styles.toolbar, styles.tableTools)}
            role="group"
            aria-label="Table"
            onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              e.preventDefault();
              e.stopPropagation();
              editor()?.commands.focus();
            }}
          >
            <For each={tools().map((tool) => tool.id)}>
              {(id) => {
                const tool = () => tools().find((tool) => tool.id === id);
                return (
                  <button
                    type="button"
                    {...stylex.attrs(
                      common.button,
                      styles.button,
                      styles.wordButton,
                      styles.tableTool,
                      tool()?.pressed && styles.active,
                    )}
                    title={tool()?.keys}
                    aria-pressed={
                      tool()?.pressed === undefined ? undefined : tool()!.pressed ? "true" : "false"
                    }
                    disabled={tool()?.disabled}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => tool()?.run()}
                  >
                    {tool()?.label}
                  </button>
                );
              }}
            </For>
          </div>
        </Show>
        <Show when={pasteNotes().length}>
          <div {...stylex.attrs(common.notice, styles.notice)} role="status">
            <span>{pasteNotes().join(" ")}</span>
            <button
              type="button"
              {...stylex.attrs(common.button)}
              onClick={() => setPasteNotes([])}
            >
              Dismiss
            </button>
          </div>
        </Show>
        <Show when={showLink()}>
          <div
            ref={(element) => {
              linkPanel = element;
            }}
            {...stylex.attrs(styles.linkForm)}
            role="group"
            aria-label="Edit link"
            onKeyDown={(e) => {
              // Escape in a picker that the form opened closes only the picker.
              const picker = (e.target as Element).closest("dialog");
              if (e.key === "Escape" && !e.currentTarget.contains(picker)) {
                e.preventDefault();
                e.stopPropagation();
                closeLink();
              }
            }}
          >
            <LinkForm
              link={link()}
              pages={p.pages}
              media={p.media}
              onMediaUploaded={p.onMediaUploaded}
              onApply={(link) => {
                editor()?.chain().focus().extendMarkRange("link").setMark("link", link).run();
                setShowLink(false);
              }}
              onRemove={() => {
                editor()?.chain().focus().extendMarkRange("link").unsetLink().run();
                setShowLink(false);
              }}
              onCancel={closeLink}
            />
          </div>
        </Show>
      </div>
      <div
        ref={(element) => {
          host = element;
        }}
      />
    </div>
  );
}
