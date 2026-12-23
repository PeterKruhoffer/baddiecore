import { createEffect, createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Expiry, HistoryEntry, HistoryEvent, Page, Version } from "../types";
import { api } from "../lib/api";
import { formatTime } from "../lib/time";
import { ComponentRenderer, componentsInTemplateOrder } from "../components/Renderer";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
const styles = stylex.create({
  panel: {
    backgroundColor: "var(--paper)",
    padding: 14,
    borderRadius: "var(--radius)",
    marginTop: 20,
  },
  summary: { cursor: "pointer", fontWeight: 600 },
  list: { listStyle: "none", padding: 0, margin: "12px 0 0", display: "grid", gap: 10 },
  entry: { fontSize: 13, lineHeight: 1.5, display: "grid", gap: 4 },
  meta: { color: "var(--muted)", fontSize: 12 },
  feedback: { margin: 0, fontStyle: "italic" },
  row: { display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 },
  dialog: { width: "min(960px, calc(100vw - 32px))" },
  preview: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    maxHeight: "55vh",
    overflow: "auto",
    margin: "16px 0",
  },
  actions: { display: "flex", gap: 8, justifyContent: "flex-end" },
});
const label: Record<HistoryEntry["event"], string> = {
  published: "Published",
  submitted: "Submitted for review",
  approved: "Approved",
  changes_requested: "Changes requested",
  unpublished: "Unpublished",
  expiry_changed: "Expiry changed",
};
const via: Record<NonNullable<HistoryEntry["via"]>, string> = {
  publish: "directly",
  schedule: "on schedule",
  review: "on approval",
};
export const eventLabel = (entry: HistoryEvent) =>
  entry.via ? `${label[entry.event]} ${via[entry.via]}` : label[entry.event];
type Props = {
  page: Page;
  expiry?: Expiry;
  /** Puts an earlier version's content into the unsaved draft. */
  onRestore: (version: Version) => void;
};
/** The page's publications and review decisions, with a preview and restore for each publication. */
export function PageHistory(p: Props) {
  const [open, setOpen] = createSignal(false);
  const [entries, setEntries] = createSignal<HistoryEntry[]>();
  const [version, setVersion] = createSignal<Version>();
  const [error, setError] = createSignal("");
  let dialog!: HTMLDialogElement;
  // Reload while open whenever the page is saved, published, reviewed or given an expiry.
  createEffect(
    () =>
      open()
        ? [p.page.id, p.page.revision, p.page.published_revision, p.expiry?.unpublish_at]
        : undefined,
    (key) => {
      if (!key) return;
      setError("");
      api.history(key[0] as string).then(setEntries, (e) => setError(e.message));
    },
  );
  async function view(entry: HistoryEntry) {
    setError("");
    try {
      setVersion(await api.version(p.page.id, entry.id));
      dialog.showModal();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not load version");
    }
  }
  return (
    <details {...stylex.attrs(styles.panel)} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary {...stylex.attrs(styles.summary)}>History</summary>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Page editor: history" />
      </Show>
      <Show when={entries()} fallback={<p {...stylex.attrs(styles.meta)}>Loading…</p>}>
        {(list) => (
          <Show
            when={list().length}
            fallback={<p {...stylex.attrs(styles.meta)}>Not published or reviewed yet.</p>}
          >
            <ul {...stylex.attrs(styles.list)} aria-label="Page history">
              <For each={list()}>
                {(entry) => (
                  <li {...stylex.attrs(styles.entry)}>
                    <div {...stylex.attrs(styles.row)}>
                      <strong>{eventLabel(entry)}</strong>
                      <Show when={entry.event === "published"}>
                        <button
                          {...stylex.attrs(common.button)}
                          aria-label={`View revision ${entry.revision} published ${formatTime(entry.at)}`}
                          onClick={() => void view(entry)}
                        >
                          View
                        </button>
                      </Show>
                    </div>
                    <span {...stylex.attrs(styles.meta)}>
                      Revision {entry.revision} · {entry.by} · {formatTime(entry.at)}
                    </span>
                    <Show when={entry.publish_at}>
                      {(at) => (
                        <span {...stylex.attrs(styles.meta)}>
                          {entry.event === "approved" ? "Scheduled for" : "Requested for"}{" "}
                          {formatTime(at())}
                        </span>
                      )}
                    </Show>
                    <Show when={entry.unpublish_at || entry.event === "expiry_changed"}>
                      <span {...stylex.attrs(styles.meta)}>
                        {entry.unpublish_at
                          ? `Expiry: ${formatTime(entry.unpublish_at)}`
                          : "Expiry removed"}
                      </span>
                    </Show>
                    <Show when={entry.feedback}>
                      <p {...stylex.attrs(styles.feedback)}>{entry.feedback}</p>
                    </Show>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        )}
      </Show>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog, styles.dialog)}
        aria-labelledby="version-heading"
      >
        <Show when={version()}>
          {(v) => (
            <>
              <h2 id="version-heading" {...stylex.attrs(common.heading)}>
                {v().content.page.title}
              </h2>
              <p {...stylex.attrs(styles.meta)}>
                Revision {v().entry.revision} at <code>{v().content.page.slug}</code>, published by{" "}
                {v().entry.by} {formatTime(v().entry.at)}
              </p>
              <div {...stylex.attrs(styles.preview)} data-site="">
                <For
                  each={componentsInTemplateOrder(
                    v().content.page.components,
                    v().content.template.regions,
                  )}
                >
                  {(component) => (
                    <Show
                      when={v().content.component_types.find((c) => c.id === component.type_id)}
                    >
                      {(definition) => (
                        <ComponentRenderer
                          component={component}
                          definition={definition()}
                          media={v().content.media}
                          links={v().content.links}
                          items={v().content.items}
                        />
                      )}
                    </Show>
                  )}
                </For>
              </div>
              <div {...stylex.attrs(common.notice)}>
                Restoring copies this version's title, template, components and search details into
                the draft. The path and aliases stay as they are. Nothing goes live until you save
                and publish or submit for review.
              </div>
              <div {...stylex.attrs(styles.actions)}>
                <button {...stylex.attrs(common.button)} onClick={() => dialog.close()}>
                  Close
                </button>
                <button
                  {...stylex.attrs(common.button, common.primary)}
                  onClick={() => {
                    p.onRestore(v());
                    dialog.close();
                  }}
                >
                  Restore into draft
                </button>
              </div>
            </>
          )}
        </Show>
      </dialog>
    </details>
  );
}
