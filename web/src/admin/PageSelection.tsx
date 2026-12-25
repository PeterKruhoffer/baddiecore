import { createMemo, createSignal, flush, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { PageSummary, ReviewSummary } from "../types";
import { api, type BatchAction } from "../lib/api";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { ParentField } from "./ParentField";
import { isBelow, joinPath, pathSegment } from "./pageTree";

const styles = stylex.create({
  // Always there and always one line high, so that no row moves under the pointer.
  bar: {
    position: "sticky",
    top: 0,
    zIndex: 1,
    display: "flex",
    alignItems: "center",
    gap: 8,
    height: 56,
    overflowX: "auto",
    whiteSpace: "nowrap",
    padding: "0 18px",
    backgroundColor: "var(--surface)",
    fontSize: 13,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  chosen: { boxShadow: "inset 3px 0 0 var(--cut)" },
  all: { display: "flex", alignItems: "center", gap: 10, marginRight: "auto", cursor: "pointer" },
  hint: { color: "var(--muted)", fontSize: 12 },
  action: { padding: "6px 10px" },
  box: {
    width: 16,
    height: 16,
    margin: 0,
    flexShrink: 0,
    accentColor: "var(--cut)",
    // Keeps a row that the arrow keys scroll to out from under the bar.
    scrollMarginTop: 76,
  },
  list: {
    maxHeight: "32vh",
    overflowY: "auto",
    margin: "8px 0",
    padding: "8px 8px 8px 26px",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    fontSize: 13,
    overflowWrap: "anywhere",
  },
  footer: { display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 22 },
});

/** The server refuses more in one batch. */
const MAX_PAGES = 200;
/** These change each page by itself, so more pages can go as several batches in a row. */
const splits = (kind: Kind) => kind === "publish" || kind === "submit" || kind === "unpublish";
const count = (number: number) => `${number} ${number === 1 ? "page" : "pages"}`;

/** Which pages are ticked. Only `shown` pages count, so no action reaches a page that a filter hides. */
export function createPageSelection(shown: () => PageSummary[]) {
  const [ticked, setTicked] = createSignal<ReadonlySet<string>>(new Set<string>());
  const pages = createMemo(() => shown().filter((page) => ticked().has(page.id)));
  const set = (ids: string[], on: boolean) =>
    setTicked((current) => {
      const next = new Set(current);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  /** Where a Shift+click or Shift+arrow starts. */
  let anchor: string | undefined;
  const boxes = (box: HTMLElement) => [
    ...box.closest("[data-pages]")!.querySelectorAll<HTMLInputElement>("input[data-page]"),
  ];
  return {
    pages,
    has: (id: string) => ticked().has(id),
    all: () => shown().length > 0 && pages().length === shown().length,
    setAll: (on: boolean) => setTicked(new Set(on ? shown().map((page) => page.id) : [])),
    /** Ticks one row, or with Shift every row from the last one ticked. */
    onClick(e: MouseEvent & { currentTarget: HTMLInputElement }) {
      const box = e.currentTarget;
      const ids = boxes(box).map((other) => other.dataset.page!);
      const [from, to] = [ids.indexOf(anchor ?? ""), ids.indexOf(box.dataset.page!)];
      const range =
        e.shiftKey && from >= 0
          ? ids.slice(Math.min(from, to), Math.max(from, to) + 1)
          : [box.dataset.page!];
      set(range, box.checked);
      anchor = box.dataset.page;
    },
    /** Arrows go between rows, with Shift ticking them; Enter goes to the actions; Escape unticks all. */
    onKeyDown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
      const box = e.currentTarget;
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const rows = boxes(box);
        const next = rows[rows.indexOf(box) + (e.key === "ArrowDown" ? 1 : -1)];
        if (!next) return;
        if (e.shiftKey) {
          set([box.dataset.page!, next.dataset.page!], true);
          anchor = next.dataset.page;
        }
        next.focus();
      } else if (e.key === "Enter") {
        e.preventDefault();
        box.closest("[data-pages]")!.querySelector<HTMLElement>("[data-batch]")?.focus();
      } else if (e.key === "Escape") {
        setTicked(new Set<string>());
      }
    },
  };
}
export type PageSelection = ReturnType<typeof createPageSelection>;

export function PageCheckbox(p: { selection: PageSelection; page: PageSummary }) {
  return (
    <input
      {...stylex.attrs(styles.box)}
      type="checkbox"
      data-page={p.page.id}
      aria-label={`Select ${p.page.slug}`}
      checked={p.selection.has(p.page.id)}
      onClick={(e) => p.selection.onClick(e)}
      onKeyDown={(e) => p.selection.onKeyDown(e)}
    />
  );
}

type Kind = BatchAction["action"];
const actions: Record<Kind, { button: string; verb: string; done: string; explain: string }> = {
  publish: {
    button: "Publish",
    verb: "Publish",
    done: "Published",
    explain: "Readers see the saved drafts at once. A page that was scheduled goes online now.",
  },
  submit: {
    button: "Send to review",
    verb: "Send",
    done: "Sent",
    explain: "A reviewer then approves each page, or asks for changes.",
  },
  move: {
    button: "Move",
    verb: "Move",
    done: "Moved",
    explain:
      "The pages below them go along. Readers find a published page at its old address until you publish it again, and the old address then redirects.",
  },
  unpublish: {
    button: "Unpublish",
    verb: "Unpublish",
    done: "Unpublished",
    explain: "Readers get “Page not found” at these addresses. The drafts stay.",
  },
  delete: {
    button: "Delete",
    verb: "Delete",
    done: "Deleted",
    explain:
      "They go to the trash with the pages below them, and offline at once. Administrators can restore them.",
  },
};

/** The ticked pages, and what can be done to all of them together. */
export function SelectionBar(p: {
  selection: PageSelection;
  /** How many pages the list shows. */
  shown: number;
  pages: PageSummary[];
  /** The paths that a page can move below. */
  paths: string[];
  reviews: ReviewSummary[];
  /** The pages whose live version is for members. */
  liveForMembers: string[];
  isAdmin: boolean;
  onRefresh: () => Promise<void>;
}) {
  let dialog!: HTMLDialogElement;
  let all!: HTMLInputElement;
  /** The action and the pages as they were when its dialog opened, so nothing else is changed. */
  const [asked, setAsked] = createSignal<{
    kind: Kind;
    /** The pages still to change. */
    pages: PageSummary[];
    skipped: number;
    /** How many pages earlier batches have changed. */
    finished: number;
  }>();
  let stopping = false;
  const [parent, setParent] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [done, setDone] = createSignal("");
  const kinds = (): Kind[] =>
    p.isAdmin
      ? ["publish", "submit", "move", "unpublish", "delete"]
      : ["submit", "move", "unpublish"];

  /** The ticked pages that the action would change. */
  function affected(kind: Kind, chosen: PageSummary[]) {
    if (kind === "publish") return chosen.filter((x) => x.published_revision !== x.revision);
    if (kind === "unpublish") return chosen.filter((x) => x.published_revision !== null);
    if (kind === "move" || kind === "delete")
      return chosen.filter(
        (x) => x.slug !== "/" && !chosen.some((other) => isBelow(x.slug, other.slug)),
      );
    const waiting = new Map(
      p.reviews.flatMap((r) =>
        r.status === "submitted" ? [[r.id, r.content.page.revision] as const] : [],
      ),
    );
    return chosen.filter(
      (x) => x.published_revision !== x.revision && waiting.get(x.id) !== x.revision,
    );
  }
  /** How publishing the page changes who can read it. */
  const opensOrCloses = (page: PageSummary) =>
    page.published_revision === null ||
    (page.audience === "members") === p.liveForMembers.includes(page.id)
      ? undefined
      : page.audience === "members"
        ? "Only members can read it from then on"
        : "Everyone can read it from then on";
  const skipReason: Record<Kind, string> = {
    publish: "already published in this version",
    unpublish: "not online",
    move: "the homepage, or already going along with a page above",
    delete: "the homepage, or already going along with a page above",
    submit: "already published or waiting for review in this version",
  };
  function ask(kind: Kind) {
    const chosen = p.selection.pages();
    const pages = affected(kind, chosen);
    setAsked({ kind, pages, skipped: chosen.length - pages.length, finished: 0 });
    setParent("");
    setError("");
    setDone("");
    // The dialog focuses what is in it when it opens, so draw its content first.
    flush();
    dialog.showModal();
  }
  const below = createMemo(() => {
    const now = asked();
    return now && (now.kind === "move" || now.kind === "delete")
      ? p.pages.filter((page) => now.pages.some((above) => isBelow(page.slug, above.slug))).length
      : 0;
  });
  const overLimit = () => (asked()?.pages.length ?? 0) > MAX_PAGES;
  const inSteps = () => overLimit() && splits(asked()!.kind);
  const tooMany = () => overLimit() && !inSteps();
  async function run() {
    let now = asked();
    if (!now || busy() || tooMany()) return;
    const { kind } = now;
    setBusy(true);
    setError("");
    stopping = false;
    let alongside = 0;
    try {
      while (now.pages.length && !stopping) {
        const batch = now.pages.slice(0, MAX_PAGES);
        const changed = await api.batch(
          kind === "move" ? { action: kind, parent: parent() } : { action: kind },
          batch,
        );
        alongside = changed.length - batch.length;
        // Trying again after an error goes on from here.
        now = {
          ...now,
          pages: now.pages.slice(MAX_PAGES),
          finished: now.finished + batch.length,
        };
        if (now.pages.length) setAsked(now);
      }
      await p.onRefresh();
      p.selection.setAll(false);
      setDone(
        `${actions[kind].done} ${count(now.finished)}${alongside > 0 ? ` and ${alongside} below` : ""}${kind === "submit" ? " to review" : kind === "move" ? ` to ${parent()}` : ""}${now.pages.length ? `, and stopped before the other ${now.pages.length}` : ""}.`,
      );
      dialog.close();
      all.focus();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <div
        {...stylex.attrs(styles.bar, p.selection.pages().length > 0 && styles.chosen)}
        role="group"
        aria-label="Change several pages"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            p.selection.setAll(false);
            all.focus();
          }
        }}
      >
        <label {...stylex.attrs(styles.all)}>
          <input
            {...stylex.attrs(styles.box)}
            type="checkbox"
            ref={(element) => {
              all = element;
            }}
            aria-label={`Select all ${count(p.shown)}`}
            checked={p.selection.all()}
            prop:indeterminate={p.selection.pages().length > 0 && !p.selection.all()}
            onChange={(e) => p.selection.setAll(e.currentTarget.checked)}
          />
          <span role="status">
            {p.selection.pages().length
              ? `${p.selection.pages().length} selected`
              : done() || `Select all ${p.shown}`}
          </span>
        </label>
        <Show
          when={p.selection.pages().length}
          fallback={
            <span {...stylex.attrs(styles.hint)}>
              Space selects, Shift+↓ selects more, Enter goes to the actions
            </span>
          }
        >
          <For each={kinds()}>
            {(kind) => (
              <button
                {...stylex.attrs(common.button, styles.action)}
                data-batch={kind}
                aria-haspopup="dialog"
                onClick={() => ask(kind)}
              >
                {actions[kind].button}…
              </button>
            )}
          </For>
        </Show>
      </div>
      <dialog
        {...stylex.attrs(common.dialog)}
        aria-labelledby="batch-heading"
        ref={(element) => {
          dialog = element;
        }}
        onCancel={(e) => {
          if (!busy()) return;
          e.preventDefault();
          stopping = true;
        }}
        onClose={() => {
          // This event comes a moment after closing, when the dialog may be open again.
          if (dialog.open) return;
          // Someone else may have changed a page since the list was read.
          if (error()) void p.onRefresh();
          setAsked(undefined);
        }}
      >
        <Show when={asked()}>
          {(now) => (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void run();
              }}
            >
              <h2 id="batch-heading" {...stylex.attrs(common.heading)}>
                {now().pages.length
                  ? `${actions[now().kind].verb} ${count(now().pages.length)}${now().kind === "submit" ? " to review" : ""}?`
                  : `Nothing to ${actions[now().kind].button.toLowerCase()}`}
              </h2>
              <Show when={now().pages.length}>
                <p {...stylex.attrs(common.muted)}>{actions[now().kind].explain}</p>
              </Show>
              <Show when={tooMany()}>
                <p {...stylex.attrs(common.notice, common.warning)} role="alert">
                  Choose at most {MAX_PAGES} pages at a time.
                </p>
              </Show>
              <Show when={now().finished || inSteps()}>
                <p {...stylex.attrs(common.notice)} role="status">
                  {now().finished
                    ? `${actions[now().kind].done} ${now().finished} of ${count(now().finished + now().pages.length)}.`
                    : `This goes ${MAX_PAGES} pages at a time. You can stop on the way, and the pages already done stay that way.`}
                </p>
              </Show>
              <Show when={now().kind === "move" && now().pages.length}>
                <ParentField
                  pages={p.pages}
                  paths={p.paths}
                  value={parent()}
                  moving={now().pages}
                  placeholder="Choose where they go"
                  onChange={setParent}
                />
              </Show>
              <Show when={now().pages.length}>
                <ul {...stylex.attrs(styles.list)} aria-label="Pages">
                  <For each={now().pages.slice(0, MAX_PAGES)}>
                    {(page) => (
                      <li>
                        {page.title} <code>{page.slug}</code>
                        <Show when={now().kind === "move" && parent()}>
                          {" → "}
                          <code>{joinPath(parent(), pathSegment(page.slug))}</code>
                        </Show>
                        <Show
                          when={
                            (now().kind === "publish" || now().kind === "submit") &&
                            opensOrCloses(page)
                          }
                        >
                          {(change) => (
                            <>
                              {" · "}
                              <strong>{change()}</strong>
                            </>
                          )}
                        </Show>
                      </li>
                    )}
                  </For>
                </ul>
                <Show when={overLimit()}>
                  <p {...stylex.attrs(common.muted)}>And {now().pages.length - MAX_PAGES} more.</p>
                </Show>
              </Show>
              <Show when={below()}>
                <p {...stylex.attrs(common.muted)}>And {count(below())} below them.</p>
              </Show>
              <Show when={now().skipped}>
                <p {...stylex.attrs(common.muted)}>
                  Leaves out {count(now().skipped)}: {skipReason[now().kind]}.
                </p>
              </Show>
              <Show when={error()}>
                <p {...stylex.attrs(common.muted)}>
                  {now().finished ? "The other pages were not changed." : "Nothing was changed."}
                </p>
                <ErrorAlert message={error()} screen="Pages: change several pages" />
              </Show>
              <footer {...stylex.attrs(styles.footer)}>
                {/* Focus starts here, so pressing Enter twice changes nothing. */}
                <button
                  {...stylex.attrs(common.button)}
                  type="button"
                  autofocus={now().kind !== "move" || !now().pages.length}
                  disabled={busy() && !inSteps()}
                  onClick={() => {
                    if (busy()) stopping = true;
                    else dialog.close();
                  }}
                >
                  {busy() && inSteps() ? "Stop" : "Cancel"}
                </button>
                <Show when={now().pages.length}>
                  <button
                    {...stylex.attrs(common.button, common.primary)}
                    disabled={busy() || tooMany()}
                  >
                    {busy()
                      ? "Working…"
                      : `${actions[now().kind].verb} ${count(now().pages.length)}`}
                  </button>
                </Show>
              </footer>
            </form>
          )}
        </Show>
      </dialog>
    </>
  );
}
