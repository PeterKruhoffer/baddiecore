import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Expiry, HistoryEntry, HistoryEvent, Page, Version } from "../types";
import { api } from "../lib/api";
import { errorMessage } from "../lib/resource";
import { formatTime } from "../lib/time";
import { Components } from "../components/Renderer";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { SiteFrame } from "./SiteFrame";
const narrow = "@media (max-width: 900px)";
const styles = stylex.create({
  list: { listStyle: "none", padding: 0, margin: "12px 0 0", display: "grid", gap: 10 },
  entry: { fontSize: 13, lineHeight: 1.5, display: "grid", gap: 4 },
  meta: { color: "var(--muted)", fontSize: 12 },
  feedback: { margin: 0, fontStyle: "italic" },
  row: { display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 },
  dialog: { width: "calc(100vw - 32px)", maxWidth: 1600, padding: 0 },
  layout: {
    display: "grid",
    gridTemplateColumns: { default: "300px minmax(0, 1fr)", [narrow]: "minmax(0, 1fr)" },
    gridTemplateRows: { default: "minmax(0, 1fr)", [narrow]: "minmax(0, 2fr) minmax(0, 3fr)" },
    height: "calc(100dvh - 34px)",
  },
  events: { overflow: "auto", padding: 20 },
  version: {
    display: "grid",
    gridTemplateRows: "auto minmax(0, 1fr)",
    minHeight: 0,
    borderWidth: 0,
    borderLeftWidth: { default: 1, [narrow]: 0 },
    borderTopWidth: { default: 0, [narrow]: 1 },
    borderStyle: "solid",
    borderColor: "var(--line)",
  },
  about: { display: "grid", gap: 8, padding: 20 },
  restore: { flexShrink: 0 },
  hint: { color: "var(--muted)", placeSelf: "center", padding: 20, gridRow: "1 / -1" },
  // SiteFrame places itself in the first cell and takes its width from the variable.
  site: { display: "grid", gridTemplateRows: "minmax(0, 1fr)", "--preview-width": "100%" },
  preview: { overflow: "auto", minHeight: 0 },
});
const label: Record<HistoryEntry["event"], string> = {
  published: "Published",
  submitted: "Submitted for review",
  approved: "Approved",
  changes_requested: "Changes requested",
  unpublished: "Unpublished",
  expiry_changed: "Expiry changed",
  deleted: "Moved to the trash",
  restored: "Restored from the trash",
};
const via: Record<NonNullable<HistoryEntry["via"]>, string> = {
  publish: "directly",
  schedule: "on schedule",
  review: "on approval",
  move: "by moving it",
};
export const eventLabel = (entry: HistoryEvent) =>
  entry.via ? `${label[entry.event]} ${via[entry.via]}` : label[entry.event];
type Props = {
  page: Page;
  expiry?: Expiry;
  /** The connected app shows its own pages, so it can show the page's versions too. */
  appPreview: boolean;
  /** Puts an earlier version's content into the unsaved draft. */
  onRestore: (version: Version) => void;
};
/** A button for the page's publications and review decisions, where each publication can be seen and restored. */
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
  /** The version asked for last, because an earlier one can take longer to load. */
  let asked: number | undefined;
  async function view(entry: HistoryEntry) {
    setError("");
    asked = entry.id;
    try {
      const found = await api.version(p.page.id, entry.id);
      if (asked === entry.id) setVersion(found);
    } catch (e) {
      if (asked === entry.id) setError(errorMessage(e));
    }
  }
  return (
    <>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        aria-haspopup="dialog"
        onClick={() => {
          setOpen(true);
          dialog.showModal();
        }}
      >
        History
      </button>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog, styles.dialog)}
        aria-labelledby="history-heading"
        onClose={() => {
          asked = undefined;
          setOpen(false);
          setVersion();
        }}
      >
        <Show when={open()}>
          <div {...stylex.attrs(styles.layout)}>
            <div {...stylex.attrs(styles.events)}>
              <div {...stylex.attrs(styles.row)}>
                <h2 id="history-heading" {...stylex.attrs(common.heading)}>
                  History
                </h2>
                <button {...stylex.attrs(common.button)} onClick={() => dialog.close()}>
                  Close
                </button>
              </div>
              <Show when={error()}>
                <ErrorAlert message={error()} screen="Page editor: history" />
              </Show>
              <Show when={entries()} fallback={<p {...stylex.attrs(styles.meta)}>Loading…</p>}>
                {(list) => (
                  <Show
                    when={list().length}
                    fallback={<p {...stylex.attrs(styles.meta)}>Not published or reviewed yet.</p>}
                  >
                    <ul {...stylex.attrs(styles.list)} aria-label="Page history" data-page-history>
                      <For each={list()} keyed={(entry) => entry.id}>
                        {(entry) => (
                          <li {...stylex.attrs(styles.entry)}>
                            <div {...stylex.attrs(styles.row)}>
                              <strong>{eventLabel(entry())}</strong>
                              <Show when={entry().event === "published"}>
                                <button
                                  {...stylex.attrs(
                                    common.button,
                                    version()?.entry.id === entry().id && common.selected,
                                  )}
                                  aria-pressed={
                                    version()?.entry.id === entry().id ? "true" : "false"
                                  }
                                  aria-label={`View revision ${entry().revision} published ${formatTime(entry().at)}`}
                                  onClick={() => void view(entry())}
                                >
                                  View
                                </button>
                              </Show>
                            </div>
                            <span {...stylex.attrs(styles.meta)}>
                              Revision {entry().revision} · {entry().by} · {formatTime(entry().at)}
                            </span>
                            <Show when={entry().publish_at}>
                              {(at) => (
                                <span {...stylex.attrs(styles.meta)}>
                                  {entry().event === "approved" ? "Scheduled for" : "Requested for"}{" "}
                                  {formatTime(at())}
                                </span>
                              )}
                            </Show>
                            <Show when={entry().unpublish_at || entry().event === "expiry_changed"}>
                              <span {...stylex.attrs(styles.meta)}>
                                {entry().unpublish_at
                                  ? `Expiry: ${formatTime(entry().unpublish_at!)}`
                                  : "Expiry removed"}
                              </span>
                            </Show>
                            <Show when={entry().message || entry().feedback}>
                              <p {...stylex.attrs(styles.feedback)}>
                                {entry().message || entry().feedback}
                              </p>
                            </Show>
                          </li>
                        )}
                      </For>
                    </ul>
                  </Show>
                )}
              </Show>
            </div>
            <section {...stylex.attrs(styles.version)} aria-label="Chosen version">
              <Show
                when={version()}
                fallback={
                  <p {...stylex.attrs(styles.hint)}>
                    Choose View on a publication to see the page as it was then.
                  </p>
                }
              >
                {(v) => (
                  <>
                    <div {...stylex.attrs(styles.about)}>
                      <div {...stylex.attrs(styles.row)}>
                        <h3 {...stylex.attrs(common.heading)}>{v().content.page.title}</h3>
                        <button
                          {...stylex.attrs(common.button, common.primary, styles.restore)}
                          onClick={() => {
                            p.onRestore(v());
                            dialog.close();
                          }}
                        >
                          Restore into draft
                        </button>
                      </div>
                      <span {...stylex.attrs(styles.meta)}>
                        Revision {v().entry.revision} at <code>{v().content.page.slug}</code>,
                        published by {v().entry.by} {formatTime(v().entry.at)}
                      </span>
                      <span {...stylex.attrs(styles.meta)}>
                        Restoring replaces the draft's title, template, page fields, components and
                        search details. The path, the aliases and who can read the page stay as they
                        are. Readers see nothing of it until you publish.
                      </span>
                    </div>
                    <Show
                      when={p.appPreview}
                      fallback={
                        <div {...stylex.attrs(styles.preview)} data-site="">
                          <Components
                            components={v().content.page.components}
                            componentTypes={v().content.component_types}
                            regions={v().content.template.regions}
                            media={v().content.media}
                            links={v().content.links}
                            items={v().content.items}
                          />
                        </div>
                      }
                    >
                      <div {...stylex.attrs(styles.site)}>
                        <For each={[v().entry.id]}>
                          {(entry) => (
                            <SiteFrame
                              load={() =>
                                api.previewVersion(
                                  untrack(() => p.page.id),
                                  entry,
                                )
                              }
                              title={`Revision ${untrack(() => v().entry.revision)} as it was published`}
                              shown
                              changed={[]}
                              onKey={(key) => {
                                if (key === "Escape") dialog.close();
                              }}
                            />
                          )}
                        </For>
                      </div>
                    </Show>
                  </>
                )}
              </Show>
            </section>
          </div>
        </Show>
      </dialog>
    </>
  );
}
