import { createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { joinPath, pageParentPaths, parentPath, pathSegment } from "./pageTree";
import type { MovePlan, Page, PageSummary } from "../types";

const styles = stylex.create({
  choices: {
    display: "grid",
    gridTemplateColumns: { default: "1fr 1fr", "@media (max-width: 720px)": "1fr" },
    columnGap: 12,
  },
  path: { fontFamily: "monospace", fontSize: 12, overflowWrap: "anywhere" },
  heading: { fontSize: 14, fontWeight: 650, margin: "18px 0 6px" },
  list: {
    listStyle: "none",
    margin: 0,
    padding: 0,
    maxHeight: 190,
    overflow: "auto",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
  },
  row: {
    padding: "8px 10px",
    fontSize: 13,
    borderBottomWidth: { default: 1, ":last-child": 0 },
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  detail: { display: "block", color: "var(--muted)", fontSize: 12, overflowWrap: "anywhere" },
  check: { display: "flex", gap: 8, alignItems: "start", fontSize: 13, marginTop: 16 },
  actions: { display: "flex", flexWrap: "wrap", justifyContent: "flex-end", gap: 8, marginTop: 22 },
});

const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** What a plan says about one page, besides its paths. */
function remarks(page: MovePlan["pages"][number]) {
  return [
    !page.live_path && "not live",
    page.other_edits && "has other unpublished changes",
    page.live_path && !page.live_to && `visitors keep finding it at ${page.live_path}`,
    page.scheduled && "scheduled",
    page.in_review && "waiting for review",
  ]
    .filter(Boolean)
    .join(", ");
}

/** Moves a page and everything below it, after showing what that changes. */
export function MovePage(p: {
  page: Page;
  pages: PageSummary[];
  /** The paths the member may edit under. */
  paths: string[];
  /** Only administrators may change what visitors see. */
  isAdmin: boolean;
  /** Why the page cannot move now. */
  blocked?: string;
  onMoved: (page: Page) => Promise<void>;
}) {
  let dialog!: HTMLDialogElement;
  const [parent, setParent] = createSignal("/");
  const [segment, setSegment] = createSignal("");
  const [plan, setPlan] = createSignal<MovePlan>();
  const [live, setLive] = createSignal(true);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const to = () => joinPath(parent(), segment());
  const valid = () => /^[A-Za-z0-9_-]+$/.test(segment());
  const parents = createMemo(() =>
    [...new Set([...pageParentPaths(p.pages), ...p.paths, parentPath(p.page.slug)])]
      .sort()
      .filter((path) => path !== p.page.slug && !path.startsWith(`${p.page.slug}/`)),
  );
  /** What a finished move changed, so that it can be undone. */
  const [undo, setUndo] = createSignal<string>();
  /** The drafts are here already, and only their live versions still have to follow. */
  const inPlace = () => to() === p.page.slug;
  const livePages = createMemo(() => plan()?.pages.filter((page) => page.live_to) ?? []);
  /** The pages to show, those that need a decision first. */
  const listed = createMemo(() => {
    const all = inPlace() ? livePages() : (plan()?.pages ?? []);
    return [...all].sort((a, b) => Number(!!remarks(b)) - Number(!!remarks(a)));
  });
  const edited = createMemo(() => livePages().filter((page) => page.other_edits).length);
  const inReview = createMemo(() => plan()?.pages.filter((page) => page.in_review).length ?? 0);

  let timer: ReturnType<typeof setTimeout> | undefined;
  let latest = 0;
  onCleanup(() => clearTimeout(timer));
  /** Loads the plan for the chosen path once typing pauses. Only the last answer counts. */
  function preview(path: string, ready: boolean) {
    clearTimeout(timer);
    const mine = ++latest;
    const id = untrack(() => p.page.id);
    const from = untrack(() => p.page.slug);
    setPlan(undefined);
    setError("");
    // At its own path there is only something to do when an earlier move never went live.
    if (!ready || (path === from && !p.isAdmin)) return;
    timer = setTimeout(async () => {
      try {
        const found = await api.planMove(id, path);
        if (mine === latest && (path !== from || found.pages.some((page) => page.live_to)))
          setPlan(found);
      } catch (e) {
        if (mine === latest) setError(e instanceof Error ? e.message : "Could not check the move");
      }
    }, 300);
  }
  function open(path: string) {
    setParent(parentPath(path));
    setSegment(pathSegment(path));
    setLive(true);
    preview(path, true);
    dialog.showModal();
  }
  async function move() {
    const chosen = plan();
    if (!chosen || busy()) return;
    setBusy(true);
    setError("");
    try {
      const moved = await api.movePage(p.page.id, chosen, p.isAdmin && (live() || inPlace()));
      dialog.close();
      setUndo(inPlace() ? undefined : chosen.from);
      await p.onMoved(moved);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not move the page");
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        disabled={!!p.blocked}
        title={p.blocked}
        onClick={() => open(p.page.slug)}
      >
        Move or rename…
      </button>
      <Show when={undo()}>
        {(path) => (
          <p {...stylex.attrs(common.notice)} role="status">
            Moved from <code>{path()}</code>.{" "}
            <button
              {...stylex.attrs(common.button)}
              type="button"
              disabled={!!p.blocked}
              onClick={() => open(path())}
            >
              Move back…
            </button>
          </p>
        )}
      </Show>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="move-heading"
        onCancel={(e) => {
          if (busy()) e.preventDefault();
        }}
      >
        <h2 id="move-heading" {...stylex.attrs(common.heading)}>
          Move {p.page.title}
        </h2>
        <div {...stylex.attrs(styles.choices)}>
          <label {...stylex.attrs(common.label)}>
            Parent
            <select
              {...stylex.attrs(common.control)}
              value={parent()}
              disabled={busy()}
              onChange={(e) => {
                setParent(e.currentTarget.value);
                preview(joinPath(e.currentTarget.value, segment()), valid());
              }}
            >
              <For each={parents()}>{(path) => <option value={path}>{path}</option>}</For>
            </select>
          </label>
          <label {...stylex.attrs(common.label)}>
            URL segment
            <input
              {...stylex.attrs(common.control)}
              value={segment()}
              disabled={busy()}
              aria-invalid={segment() && !valid() ? "true" : "false"}
              onInput={(e) => {
                const value = e.currentTarget.value;
                setSegment(value);
                preview(joinPath(parent(), value), /^[A-Za-z0-9_-]+$/.test(value));
              }}
            />
          </label>
        </div>
        <p {...stylex.attrs(common.muted, styles.path)}>
          {inPlace() ? p.page.slug : `${p.page.slug} → ${to()}`}
        </p>
        <Show when={segment() && !valid()}>
          <p {...stylex.attrs(common.error)}>Use letters, numbers, hyphens or underscores.</p>
        </Show>
        <div role="status">
          <Show when={plan()}>
            {(found) => (
              <>
                <h3 {...stylex.attrs(styles.heading)}>
                  {inPlace()
                    ? `${count(livePages().length, "live page is", "live pages are")} still at the old address`
                    : `${count(found().pages.length, "page moves", "pages move")}, ${livePages().length} of them live`}
                </h3>
                <ul {...stylex.attrs(styles.list)} aria-label="Pages that move">
                  <For each={listed()}>
                    {(page) => (
                      <li {...stylex.attrs(styles.row)}>
                        {page.title}
                        <Show when={remarks(page)}>
                          <span {...stylex.attrs(common.muted)}> · {remarks(page)}</span>
                        </Show>
                        <span {...stylex.attrs(styles.detail)}>
                          {inPlace() ? page.live_path : page.from} → {page.to}
                        </span>
                      </li>
                    )}
                  </For>
                </ul>
                <Show when={found().dependents.length || found().hidden_dependents}>
                  <h3 {...stylex.attrs(styles.heading)}>
                    {count(
                      found().dependents.length + found().hidden_dependents,
                      "place points",
                      "places point",
                    )}{" "}
                    at these pages
                  </h3>
                  <ul {...stylex.attrs(styles.list)} aria-label="Lists and links">
                    <For each={found().dependents}>
                      {(source) => (
                        <li {...stylex.attrs(styles.row)}>
                          {source.name}
                          <span {...stylex.attrs(styles.detail)}>
                            {source.path ?? "Shared item"} ·{" "}
                            {[
                              source.picks_page && "a list or page link, which follows the move",
                              source.names_path && "a typed address, which redirects",
                            ]
                              .filter(Boolean)
                              .join("; ")}
                          </span>
                        </li>
                      )}
                    </For>
                    <Show when={found().hidden_dependents}>
                      <li {...stylex.attrs(styles.row, common.muted)}>
                        {count(found().hidden_dependents, "page")} you don't have access to
                      </li>
                    </Show>
                  </ul>
                </Show>
                <Show when={!inPlace() && inReview()}>
                  <p {...stylex.attrs(common.notice, common.warning)}>
                    {count(inReview(), "page waits", "pages wait")} for review and must be submitted
                    again after the move.
                  </p>
                </Show>
                <Show when={livePages().length}>
                  <Show
                    when={p.isAdmin && !inPlace()}
                    fallback={
                      <p {...stylex.attrs(common.notice)}>
                        {inPlace()
                          ? "They get their new addresses at once, and the old ones redirect. Other unpublished changes stay in the drafts."
                          : "Visitors keep seeing the pages at the old addresses until an administrator puts the move live."}
                      </p>
                    }
                  >
                    <label {...stylex.attrs(styles.check)}>
                      <input
                        type="checkbox"
                        checked={live()}
                        disabled={busy()}
                        onChange={(e) => setLive(e.currentTarget.checked)}
                      />
                      <span>
                        Move the live pages now, all at once
                        <span {...stylex.attrs(styles.detail)}>
                          The old addresses redirect to the new ones.
                          <Show when={edited()}>
                            {" "}
                            {count(edited(), "page keeps its", "pages keep their")} other
                            unpublished changes as a draft.
                          </Show>
                        </span>
                      </span>
                    </label>
                  </Show>
                </Show>
              </>
            )}
          </Show>
        </div>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Page editor: move dialog" />
        </Show>
        <div {...stylex.attrs(styles.actions)}>
          <button
            {...stylex.attrs(common.button)}
            type="button"
            disabled={busy()}
            onClick={() => dialog.close()}
          >
            Cancel
          </button>
          <button
            {...stylex.attrs(common.button, common.primary)}
            type="button"
            disabled={!plan() || busy()}
            onClick={() => void move()}
          >
            {busy()
              ? "Moving…"
              : inPlace() && plan()
                ? "Put the move live"
                : `Move ${count(plan()?.pages.length ?? 1, "page")}`}
          </button>
        </div>
      </dialog>
    </>
  );
}
