import { createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type { Media, MediaId, Page, PageSummary, Template } from "../types";
import { common } from "../common.stylex";
import { MediaField } from "./MediaPicker";
import { MovePage } from "./MovePage";
import type { PageDraft } from "./pageDraft";
import { editor } from "./pageEditor.stylex";

const styles = stylex.create({
  settings: {
    backgroundColor: "var(--paper)",
    padding: 14,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    marginBottom: 20,
  },
  summary: { cursor: "pointer", fontWeight: 600 },
  pathHelp: { fontSize: 12, lineHeight: 1.45, color: "var(--muted)" },
  pathPreview: { overflowWrap: "anywhere", color: "var(--accent)" },
});

/** What a page has besides its components: page fields, template, path, aliases, search and sharing. */
export function PageSettings(p: {
  edit: PageDraft;
  busy: boolean;
  templates: Template[];
  pages: PageSummary[];
  /** The paths below which the member may edit. */
  paths: string[];
  media: Media[];
  isAdmin: boolean;
  /** The inputs for the page fields of the template. */
  fields: () => JSX.Element;
  /** Follows a move that has already happened, of this page and those below it. */
  onMoved: (page: Page) => Promise<void>;
  onMediaUploaded: () => Promise<void>;
}) {
  const { draft, template, saving, unsaved, problem, update } = untrack(() => p.edit);
  const [aliasesText, setAliasesText] = createSignal(
    untrack(() => (draft().aliases ?? []).join("\n")),
  );
  const seo = () => draft().seo ?? { title: "", description: "", image: null };
  function changeTemplate(id: string) {
    // Values of page fields the new template lacks would fail validation on save.
    const names = new Set(p.templates.find((t) => t.id === id)?.fields?.map((f) => f.name));
    const fields = Object.fromEntries(
      Object.entries(draft().fields ?? {}).filter(([name]) => names.has(name)),
    );
    update({ ...draft(), template_id: id, fields });
  }
  return (
    <>
      <Show when={template()?.fields?.length}>
        <details {...stylex.attrs(styles.settings)} open>
          <summary {...stylex.attrs(styles.summary)}>Page fields</summary>
          {p.fields()}
          <p {...stylex.attrs(styles.pathHelp)}>
            Listings and menus on the site filter and sort pages by these fields.
          </p>
        </details>
      </Show>
      <details {...stylex.attrs(styles.settings)}>
        <summary {...stylex.attrs(styles.summary)}>Page details · {template()?.name}</summary>
        <label {...stylex.attrs(common.label)}>
          Template
          <select
            {...stylex.attrs(common.control)}
            onChange={(e) => changeTemplate(e.currentTarget.value)}
          >
            {/* Chosen on the option, because a reload of the templates replaces the options. */}
            <For each={p.templates}>
              {(t) => (
                <option value={t.id} selected={t.id === draft().template_id}>
                  {t.name}
                </option>
              )}
            </For>
          </select>
        </label>
        <h3 {...stylex.attrs(editor.heading)}>URL</h3>
        <Show
          when={draft().slug !== "/"}
          fallback={
            <p {...stylex.attrs(styles.pathHelp)}>
              The root page stays at <code>/</code> and cannot be moved or renamed.
            </p>
          }
        >
          <p {...stylex.attrs(styles.pathHelp)}>
            <code {...stylex.attrs(styles.pathPreview)}>{draft().slug}</code>
          </p>
          <MovePage
            page={draft()}
            pages={p.pages}
            paths={p.paths}
            isAdmin={p.isAdmin}
            blocked={
              p.busy || saving() || unsaved() ? "Save your changes before you move" : undefined
            }
            onMoved={async (moved) => {
              p.edit.amend({
                slug: moved.slug,
                aliases: moved.aliases,
                revision: moved.revision,
                published_revision: moved.published_revision,
              });
              setAliasesText((moved.aliases ?? []).join("\n"));
              await p.onMoved(moved);
            }}
          />
        </Show>
        <label {...stylex.attrs(common.label)}>
          Route aliases
          <textarea
            {...stylex.attrs(common.control, problem("aliases") ? common.problem : undefined)}
            rows={3}
            placeholder="/summer-sale"
            data-field-path="aliases"
            aria-invalid={problem("aliases") ? "true" : "false"}
            aria-describedby="route-alias-help"
            value={aliasesText()}
            onInput={(e) => {
              setAliasesText(e.currentTarget.value);
              update({
                ...draft(),
                aliases: e.currentTarget.value
                  .split("\n")
                  .map((path) => path.trim())
                  .filter(Boolean),
              });
            }}
          />
        </label>
        <Show when={problem("aliases")}>
          {(text) => <small {...stylex.attrs(common.problem)}>{text()}</small>}
        </Show>
        <p id="route-alias-help" {...stylex.attrs(styles.pathHelp)}>
          One absolute path per line, using letters, numbers, hyphens or underscores. After
          publication, each alias permanently redirects (301) to this page's published path. Query
          parameters are preserved. The page path stays canonical and appears in the browser. Clear
          this field and publish to remove aliases.
        </p>
      </details>
      <details {...stylex.attrs(styles.settings)}>
        <summary {...stylex.attrs(styles.summary)}>Search and sharing</summary>
        <label {...stylex.attrs(common.label)}>
          SEO title
          <input
            {...stylex.attrs(common.control)}
            placeholder={draft().title}
            value={draft().seo?.title ?? ""}
            onInput={(e) => update({ ...draft(), seo: { ...seo(), title: e.currentTarget.value } })}
          />
        </label>
        <label {...stylex.attrs(common.label)}>
          Meta description
          <textarea
            {...stylex.attrs(common.control)}
            rows={3}
            value={draft().seo?.description ?? ""}
            onInput={(e) =>
              update({ ...draft(), seo: { ...seo(), description: e.currentTarget.value } })
            }
          />
        </label>
        <MediaField
          field={{ name: "seo-image", label: "Social image", kind: "media", required: false }}
          value={draft().seo?.image ?? ""}
          media={p.media}
          onChange={(value) =>
            update({ ...draft(), seo: { ...seo(), image: (value || null) as MediaId | null } })
          }
          onUploaded={p.onMediaUploaded}
        />
        <p {...stylex.attrs(styles.pathHelp)}>
          Search engines and link previews show these after publication. An empty title uses the
          page title.
        </p>
      </details>
    </>
  );
}
