import { createMemo, createSignal, flush, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { ItemType, TrashedItem, TrashedPage } from "../types";
import { api } from "../lib/api";
import { createRequest } from "../lib/resource";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { AudienceMark } from "./Audience";
import { ErrorAlert } from "./ErrorAlert";
import { isBelow } from "./pageTree";

const styles = stylex.create({
  header: {
    display: "flex",
    flexWrap: "wrap",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
    marginBottom: 30,
  },
  heading: { fontSize: 28, fontWeight: 650, margin: 0 },
  list: {
    listStyleType: "none",
    margin: 0,
    padding: 0,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    backgroundColor: "var(--paper)",
  },
  row: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 12,
    padding: "10px 18px",
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  name: { flex: "1 1 260px", minWidth: 0, overflowWrap: "anywhere" },
  detail: { display: "block", fontSize: 12, color: "var(--muted)", marginTop: 3 },
  actions: { display: "flex", flexWrap: "wrap", gap: 8 },
  footer: { display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 22 },
  check: { display: "flex", alignItems: "center", gap: 8, fontSize: 13, margin: "12px 0" },
  leftOut: { margin: "6px 0 0", paddingLeft: 18 },
  status: { display: "flex", alignItems: "center", gap: 12, marginBottom: 16 },
});

type Entry = { kind: "page"; draft: TrashedPage } | { kind: "item"; draft: TrashedItem };
const nameOf = (entry: Entry) => (entry.kind === "page" ? entry.draft.title : entry.draft.name);
const count = (number: number, noun: string) => `${number} ${noun}${number === 1 ? "" : "s"}`;

/** Deleted pages and shared items: restore them, or delete them for good. */
export function Trash(p: {
  itemTypes: ItemType[];
  onRefresh: () => Promise<void>;
  onOpenPage: (id: string) => void;
  onOpenItem: (id: string) => void;
}) {
  const request = createRequest(api.trash);
  const entries = createMemo((): Entry[] =>
    [
      ...(request.value()?.pages ?? []).map((draft) => ({ kind: "page" as const, draft })),
      ...(request.value()?.items ?? []).map((draft) => ({ kind: "item" as const, draft })),
    ].sort((a, b) => b.draft.deleted_at - a.draft.deleted_at),
  );
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [restored, setRestored] = createSignal<Entry>();
  const [restoring, setRestoring] = createSignal<Entry>();
  const [purging, setPurging] = createSignal<Entry[]>([]);
  const [slug, setSlug] = createSignal("");
  const [descendants, setDescendants] = createSignal(false);
  /** What the server says would happen: paths that are taken, and what cannot come back. */
  const [plan, setPlan] = createSignal<{ taken: string[]; left_out: string[] }>();
  let restoreDialog!: HTMLDialogElement;
  let purgeDialog!: HTMLDialogElement;
  const below = createMemo(() => {
    const entry = restoring();
    if (entry?.kind !== "page") return 0;
    const pages = request.value()?.pages ?? [];
    return new Set(pages.map((page) => page.slug).filter((slug) => isBelow(slug, entry.draft.slug)))
      .size;
  });
  /** Runs one request at a time, and keeps its error for the dialog that asked for it. */
  async function run(action: () => Promise<void>) {
    if (busy()) return;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy(false);
    }
  }
  let checks = 0;
  /** Runs beside `run`, so that pressing Enter in a changed path still restores. */
  async function check(entry: Entry, to: string, withBelow: boolean) {
    const mine = ++checks;
    setError("");
    try {
      const found =
        entry.kind === "page"
          ? await api.checkPageRestore(entry.draft.id, to, withBelow)
          : { taken: [], ...(await api.checkItemRestore(entry.draft.id)) };
      if (mine === checks) setPlan(found);
    } catch (e) {
      if (mine !== checks) return;
      setPlan(undefined);
      setError(e instanceof Error ? e.message : "Request failed");
    }
  }
  function askRestore(entry: Entry) {
    const path = entry.kind === "page" ? entry.draft.slug : "";
    setRestored(undefined);
    setRestoring(entry);
    setSlug(path);
    setDescendants(false);
    setPlan(undefined);
    // The dialog focuses what is in it when it opens, so draw its content first.
    flush();
    restoreDialog.showModal();
    void check(entry, path, false);
  }
  const restore = () =>
    run(async () => {
      const entry = restoring();
      if (!entry) return;
      try {
        if (entry.kind === "page")
          await api.restorePage(entry.draft.id, slug(), descendants(), plan()?.left_out ?? []);
        else await api.restoreItem(entry.draft.id);
      } catch (e) {
        // Shows what stands in the way now, or what else would be left out.
        await check(entry, slug(), descendants());
        throw e;
      }
      restoreDialog.close();
      setRestored(entry);
      await Promise.all([request.refetch(), p.onRefresh()]);
    });
  function askPurge(chosen: Entry[]) {
    setError("");
    setRestored(undefined);
    setPurging(chosen);
    purgeDialog.showModal();
  }
  /** Deletes exactly what the dialog named, so nothing that was deleted meanwhile goes too. */
  const purge = () =>
    run(async () => {
      try {
        for (const { kind, draft } of purging())
          await (kind === "page" ? api.purgePage(draft.id) : api.purgeItem(draft.id));
        purgeDialog.close();
      } finally {
        await request.refetch();
      }
    });
  return (
    <section {...stylex.attrs(common.screen)}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Content</p>
          <h1 {...stylex.attrs(styles.heading)}>Trash</h1>
          <p {...stylex.attrs(common.muted)}>
            Deleted pages and shared items stay here until you delete them permanently. They are
            offline, and other pages can use their paths.
          </p>
        </div>
        <Show when={entries().length}>
          <button
            {...stylex.attrs(common.button)}
            disabled={busy()}
            onClick={() => askPurge(entries())}
          >
            Empty trash
          </button>
        </Show>
      </header>
      <Show when={request.error()}>
        <ErrorAlert message={(request.error() as Error).message} screen="Trash" />
      </Show>
      <div role="status">
        <Show when={restored()}>
          {(entry) => (
            <p {...stylex.attrs(common.notice, styles.status)}>
              Restored {nameOf(entry())} as an unpublished draft.
              <button
                {...stylex.attrs(common.button)}
                onClick={() =>
                  entry().kind === "page"
                    ? p.onOpenPage(entry().draft.id)
                    : p.onOpenItem(entry().draft.id)
                }
              >
                Open
              </button>
            </p>
          )}
        </Show>
      </div>
      <Show
        when={entries().length}
        fallback={
          <Show when={request.value()}>
            <p {...stylex.attrs(common.muted)}>The trash is empty.</p>
          </Show>
        }
      >
        <ul {...stylex.attrs(styles.list)} aria-label="Trash">
          <For each={entries()}>
            {(entry) => (
              <li {...stylex.attrs(styles.row)}>
                <span {...stylex.attrs(styles.name)}>
                  <strong>{nameOf(entry)}</strong>{" "}
                  {entry.kind === "page" ? (
                    <>
                      <code>{entry.draft.slug}</code>
                      <AudienceMark
                        page={{ audience: entry.draft.audience, published_revision: null }}
                        liveForMembers={false}
                      />
                    </>
                  ) : (
                    <span>
                      ·{" "}
                      {p.itemTypes.find((t) => t.id === entry.draft.type_id)?.name ?? "Shared item"}
                    </span>
                  )}
                  <span {...stylex.attrs(styles.detail)}>
                    Deleted {formatTime(entry.draft.deleted_at)} by {entry.draft.deleted_by}
                    {entry.draft.was_live ? " · was live" : ""}
                  </span>
                </span>
                <span {...stylex.attrs(styles.actions)}>
                  <button
                    {...stylex.attrs(common.button)}
                    aria-label={`Restore ${nameOf(entry)}`}
                    disabled={busy()}
                    onClick={() => askRestore(entry)}
                  >
                    Restore
                  </button>
                  <button
                    {...stylex.attrs(common.button, common.danger)}
                    aria-label={`Delete ${nameOf(entry)} permanently`}
                    disabled={busy()}
                    onClick={() => askPurge([entry])}
                  >
                    Delete permanently
                  </button>
                </span>
              </li>
            )}
          </For>
        </ul>
      </Show>
      <dialog
        {...stylex.attrs(common.dialog)}
        aria-labelledby="restore-heading"
        ref={(element) => {
          restoreDialog = element;
        }}
        onClose={() => {
          // This event comes a moment after closing, when the dialog may be open again.
          if (!restoreDialog.open) setRestoring(undefined);
        }}
      >
        <Show when={restoring()}>
          {(entry) => (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void restore();
              }}
            >
              <h2 id="restore-heading" {...stylex.attrs(common.heading)}>
                Restore {nameOf(entry())}
              </h2>
              <p {...stylex.attrs(common.muted)}>
                It comes back as an unpublished draft with its history. A schedule or review it had
                does not come back.
              </p>
              <Show when={entry().kind === "page"}>
                <label {...stylex.attrs(common.label)}>
                  Path
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    value={slug()}
                    onInput={(e) => setSlug(e.currentTarget.value)}
                    onChange={() => void check(entry(), slug(), descendants())}
                  />
                </label>
                <Show when={below()}>
                  <label {...stylex.attrs(styles.check)}>
                    <input
                      type="checkbox"
                      checked={descendants()}
                      onChange={(e) => {
                        setDescendants(e.currentTarget.checked);
                        void check(entry(), slug(), e.currentTarget.checked);
                      }}
                    />
                    Also restore the {below() === 1 ? "deleted page" : `${below()} deleted pages`}{" "}
                    below it
                  </label>
                </Show>
              </Show>
              <Show when={plan()?.taken.length}>
                <p {...stylex.attrs(common.notice, common.warning)} role="alert">
                  Another page now uses {plan()!.taken.join(", ")}. Choose another path.
                </p>
              </Show>
              <Show when={plan()?.left_out.length}>
                <div {...stylex.attrs(common.notice, common.warning)}>
                  This will be left out, and its content is then gone for good. To keep it, cancel
                  and first bring back what it needs: restore a page or item that is still in the
                  trash, or let the region take the component again.
                  <ul {...stylex.attrs(styles.leftOut)}>
                    <For each={plan()!.left_out}>{(text) => <li>{text}</li>}</For>
                  </ul>
                </div>
              </Show>
              <Show when={error()}>
                <ErrorAlert message={error()} screen="Trash: restore dialog" />
              </Show>
              <footer {...stylex.attrs(styles.footer)}>
                <button
                  {...stylex.attrs(common.button)}
                  type="button"
                  onClick={() => restoreDialog.close()}
                >
                  Cancel
                </button>
                <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
                  Restore
                </button>
              </footer>
            </form>
          )}
        </Show>
      </dialog>
      <dialog
        {...stylex.attrs(common.dialog)}
        aria-labelledby="purge-heading"
        ref={(element) => {
          purgeDialog = element;
        }}
      >
        <h2 id="purge-heading" {...stylex.attrs(common.heading)}>
          {purging().length === 1
            ? `Delete ${nameOf(purging()[0])} permanently?`
            : `Delete all ${purging().length} permanently?`}
        </h2>
        <p>
          <Show when={purging().length > 1}>
            {count(purging().filter((e) => e.kind === "page").length, "page")} and{" "}
            {count(purging().filter((e) => e.kind === "item").length, "shared item")}.{" "}
          </Show>
          The draft and every earlier version are deleted. Nobody can bring them back.
        </p>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Trash: delete permanently dialog" />
        </Show>
        <footer {...stylex.attrs(styles.footer)}>
          {/* Focus starts here, so pressing Enter twice deletes nothing. */}
          <button {...stylex.attrs(common.button)} autofocus onClick={() => purgeDialog.close()}>
            Cancel
          </button>
          <button
            {...stylex.attrs(common.button, common.danger)}
            disabled={busy()}
            onClick={() => void purge()}
          >
            {busy() ? "Deleting…" : "Delete permanently"}
          </button>
        </footer>
      </dialog>
    </section>
  );
}
