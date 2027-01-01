import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Fields, FieldValue, Media, Page, PageSummary, Template } from "../types";
import { common } from "../common.stylex";
import { defaultFields } from "../lib/fields";
import { createAction } from "../lib/resource";
import { ErrorAlert } from "./ErrorAlert";
import { FieldInput } from "./FieldInput";
import type { SharedContent } from "./ItemField";
import {
  freeSegment,
  isBelow,
  joinPath,
  NOT_FOUND_PATH,
  parentPath,
  pathSegment,
  sectionPaths,
  segmentFor,
  usualTemplate,
} from "./pageTree";
import { ParentField } from "./ParentField";

/** Where this browser last created a page, since an editor mostly works in one section. */
const parentKey = "baddiecore.new-page-parent";
function lastParent() {
  try {
    return localStorage.getItem(parentKey);
  } catch {
    return null;
  }
}

const styles = stylex.create({
  checkbox: { display: "flex", alignItems: "center", gap: 8, fontSize: 13, margin: "12px 0" },
  preview: { fontFamily: "monospace", color: "var(--accent)", overflowWrap: "anywhere" },
  footer: {
    display: "flex",
    justifyContent: "flex-end",
    gap: 8,
    marginTop: 22,
  },
});

export type NewPageDialogControls = {
  /** Starts below `parent`, or else where this browser last created a page. */
  add: (parent?: string) => void;
  addNotFound: () => void;
  duplicate: (page: PageSummary) => void;
};

/** Makes a new page, or a copy of one with the pages below it. */
export function NewPageDialog(p: {
  pages: PageSummary[];
  templates: Template[];
  media: Media[];
  shared: SharedContent;
  onMediaUploaded: () => Promise<void>;
  /** The paths the member may edit under. */
  paths: string[];
  onCreate: (v: Pick<Page, "title" | "slug" | "template_id" | "fields">) => Promise<void>;
  onDuplicate: (
    id: string,
    v: Pick<Page, "title" | "slug"> & { descendants: boolean },
  ) => Promise<void>;
  /** Gives the functions that open the dialog. */
  controls: (controls: NewPageDialogControls) => void;
}) {
  let dialog!: HTMLDialogElement;
  const [parent, setParent] = createSignal("/");
  const [title, setTitle] = createSignal("");
  /** The segment that someone typed. Until then the title gives it. */
  const [typedSegment, setSegment] = createSignal<string>();
  const hasHome = () => p.pages.some((page) => page.slug === "/");
  /** Only the homepage has no segment, and it can only be made while there is none. */
  const needsSegment = () => parent() !== "/" || hasHome();
  const segment = createMemo(() => {
    const suggested = p.pages.length ? segmentFor(title()) : "";
    return typedSegment() ?? (suggested && freeSegment(p.pages, parent(), suggested));
  });
  const [templateId, setTemplateId] = createSignal("");
  /** What was filled in. A field that is missing here still has its default. */
  const [fields, setFields] = createSignal<Record<string, FieldValue | undefined>>({});
  const chosenTemplate = createMemo(() => {
    const id = templateId() || usualTemplate(p.pages, parent());
    return p.templates.find((t) => t.id === id) ?? p.templates[0];
  });
  const starts = createMemo(() => defaultFields(chosenTemplate()?.fields ?? []));
  const fieldValue = (name: string) => (name in fields() ? fields()[name] : starts()[name]);
  // A page cannot be saved without its required page fields, so the dialog asks for them.
  const requiredFields = () => chosenTemplate()?.fields?.filter((f) => f.required) ?? [];
  const { busy, error, setError, run } = createAction();
  const [creating, setCreating] = createSignal(false);
  /** The page that the dialog duplicates. Without one it makes a new page. */
  const [source, setSource] = createSignal<PageSummary>();
  const below = createMemo(() => {
    const page = source();
    return page ? p.pages.filter((other) => isBelow(other.slug, page.slug)).length : 0;
  });
  const usualParent = () => {
    const last = lastParent();
    return last && sectionPaths(p.pages, p.paths).includes(last) ? last : p.paths[0] || "/";
  };
  /** The server gives a new page the audience of the nearest page above it, and a copy its original's. */
  const startsForMembers = () => {
    const original = source();
    if (original) return original.audience === "members";
    for (let path = parent(); ; path = parentPath(path)) {
      const above = p.pages.find((page) => page.slug === path);
      if (above || path === "/") return above?.audience === "members";
    }
  };
  const add = (path = usualParent()) => {
    setSource(undefined);
    setParent(path);
    setTitle("");
    setSegment();
    setTemplateId("");
    setFields({});
    setError("");
    setCreating(true);
    dialog.showModal();
  };
  untrack(() => p.controls)({
    add,
    addNotFound() {
      add("/");
      setTitle("Page not found");
      setSegment(pathSegment(NOT_FOUND_PATH));
    },
    duplicate(page) {
      const parent = parentPath(page.slug);
      add(parent);
      setSegment(freeSegment(p.pages, parent, `${pathSegment(page.slug) || "home"}-copy`));
      setTitle(`${page.title} copy`);
      setSource(page);
    },
  });
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const form = new FormData(e.currentTarget as HTMLFormElement);
    const slug = joinPath(parent(), segment());
    const original = source();
    const template = chosenTemplate();
    const values: Fields = {};
    for (const { name } of template.fields ?? []) {
      const value = fieldValue(name);
      if (value !== undefined) values[name] = value;
    }
    await run(async () => {
      await (original
        ? p.onDuplicate(original.id, { title: title(), slug, descendants: form.has("descendants") })
        : p.onCreate({ title: title(), slug, template_id: template.id, fields: values }));
      if (!original)
        try {
          localStorage.setItem(parentKey, parent());
        } catch {
          // Without storage the dialog starts at the member's first path.
        }
      dialog.close();
    });
  }
  return (
    <dialog
      {...stylex.attrs(common.dialog)}
      aria-labelledby="new-page-heading"
      ref={(element) => {
        dialog = element;
      }}
      onCancel={(e) => {
        if (busy()) e.preventDefault();
      }}
      onClose={() => {
        // This event comes a moment after closing, when the dialog may be open again.
        if (dialog.open) return;
        setSource(undefined);
        setCreating(false);
      }}
    >
      <form onSubmit={submit}>
        <h2 id="new-page-heading" {...stylex.attrs(common.heading)}>
          {source() ? `Duplicate ${source()!.title}` : "New page"}
        </h2>
        <Show when={source()}>
          <p {...stylex.attrs(common.muted)}>
            Copies the saved draft with its components. The copy is not published.
          </p>
        </Show>
        <label {...stylex.attrs(common.label)}>
          Title
          <input
            {...stylex.attrs(common.control)}
            name="title"
            required
            autofocus
            value={title()}
            onInput={(e) => setTitle(e.currentTarget.value)}
          />
        </label>
        <Show when={creating()}>
          <ParentField pages={p.pages} paths={p.paths} value={parent()} onChange={setParent} />
        </Show>
        <label {...stylex.attrs(common.label)}>
          URL segment
          <input
            {...stylex.attrs(common.control)}
            name="segment"
            required={needsSegment()}
            pattern="[A-Za-z0-9_\-]+"
            placeholder="about"
            value={segment()}
            onInput={(e) => setSegment(e.currentTarget.value)}
            onBlur={(e) => {
              // Emptied, so the title gives it again.
              if (!e.currentTarget.value && needsSegment()) setSegment();
            }}
          />
        </label>
        <p>
          Path preview:{" "}
          <code {...stylex.attrs(styles.preview)}>{joinPath(parent(), segment())}</code>
        </p>
        <Show when={joinPath(parent(), segment()) === NOT_FOUND_PATH}>
          <p {...stylex.attrs(common.notice)}>
            Once published, visitors see this page at every address that has no page. Menus, lists
            and search engines leave it out.
          </p>
        </Show>
        <Show when={startsForMembers()}>
          <p {...stylex.attrs(common.muted)}>
            {source()
              ? "The original is for members only, so the copy is too."
              : "The page above is for members only, so this one starts that way too."}{" "}
            You can change it on the page.
          </p>
        </Show>
        <Show when={!hasHome() && p.paths.includes("/")}>
          <p {...stylex.attrs(common.muted)}>
            For a homepage, choose / and leave the segment empty.
          </p>
        </Show>
        <Show
          when={!source()}
          fallback={
            <Show when={below()}>
              <label {...stylex.attrs(styles.checkbox)}>
                <input type="checkbox" name="descendants" />
                Also duplicate the {below() === 1 ? "page" : `${below()} pages`} below it
              </label>
            </Show>
          }
        >
          <label {...stylex.attrs(common.label)}>
            Template
            <select
              {...stylex.attrs(common.control)}
              name="template_id"
              required
              value={chosenTemplate()?.id ?? ""}
              onChange={(e) => setTemplateId(e.currentTarget.value)}
            >
              <For each={p.templates}>{(t) => <option value={t.id}>{t.name}</option>}</For>
            </select>
          </label>
          <For each={requiredFields()}>
            {(field) => (
              <FieldInput
                field={field}
                value={fieldValue(field.name)}
                pages={p.pages}
                media={p.media}
                shared={p.shared}
                onMediaUploaded={p.onMediaUploaded}
                onChange={(value) => setFields({ ...fields(), [field.name]: value })}
              />
            )}
          </For>
        </Show>
        {error() && <ErrorAlert message={error()} screen="Pages: new page or duplicate dialog" />}
        <footer {...stylex.attrs(styles.footer)}>
          <button
            {...stylex.attrs(common.button)}
            type="button"
            disabled={busy()}
            onClick={() => dialog.close()}
          >
            Cancel
          </button>
          <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
            {source()
              ? busy()
                ? "Duplicating…"
                : "Duplicate"
              : busy()
                ? "Creating…"
                : "Create page"}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
