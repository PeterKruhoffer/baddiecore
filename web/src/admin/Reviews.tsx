import {
  // oxlint-disable-next-line no-restricted-imports -- scrolls to the change that the reviewer asked for, in whichever view is shown
  createEffect,
  createMemo,
  createSignal,
  flush,
  For,
  onSettled,
  Show,
  untrack,
} from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type {
  Audience,
  Bootstrap,
  Content,
  Field,
  ItemContent,
  ItemReview,
  ItemUses,
  Media,
  PreviewLink,
  Review,
} from "../types";
import { api } from "../lib/api";
import { itemChanges, type Names, pageChanges } from "../lib/changes";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { AudienceChange } from "./Audience";
import { type ChangeEntry, ChangeList } from "./ChangeList";
import { ErrorAlert } from "./ErrorAlert";
import { FieldList, Labelled } from "./FieldList";
import { Components, Value } from "../components/Renderer";
import {
  audienceLabel,
  componentsWith,
  draftLinks,
  type LiveAudiences,
  liveAudiences,
  pageItems,
  usedItems,
} from "../lib/fields";
import {
  isPersonalized,
  previewQuery,
  readerOf,
  seenBy,
  type Visitor,
  visitorWith,
} from "../lib/visitors";
import {
  allReviews,
  type AnyReview,
  type FullReview,
  isItemReview,
  publishAt,
  reviewKey,
  reviewLabel,
  reviewStatuses,
  submitted,
  unpublishAt,
} from "../lib/reviews";
import { outdated } from "../lib/queue";
import { createAction, createRequest, errorMessage } from "../lib/resource";
import { NotLiveNotice } from "./ItemField";
import { PlaceholderNotice } from "./PlaceholderNotice";
import { PreviewWidths } from "./PreviewWidths";
import { countPages, UsesList } from "./SharedContent";
import { type FrameCommand, type Marked, SiteFrame } from "./SiteFrame";
import { ForVisitor, VisitorChoice } from "./VisitorChoice";

const narrow = "@media (max-width: 1050px)";
const styles = stylex.create({
  screen: {
    display: "grid",
    gridTemplateRows: "auto auto minmax(0, 1fr)",
    height: { default: "100%", [narrow]: "auto" },
  },
  header: {
    display: "flex",
    alignItems: "center",
    flexWrap: "wrap",
    gap: "10px 20px",
    padding: "16px 22px",
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  heading: { fontSize: 24, fontWeight: 650, margin: 0 },
  filters: { display: "flex", gap: 6, flexWrap: "wrap" },
  end: { marginLeft: "auto" },
  filter: { padding: "6px 10px", fontSize: 13 },
  workspace: {
    display: "grid",
    gridTemplateColumns: {
      default: "230px minmax(0, 1fr) 350px",
      [narrow]: "minmax(0, 1fr)",
    },
    gridTemplateRows: { default: "minmax(0, 1fr)", [narrow]: "auto" },
    minHeight: 0,
  },
  empty: { padding: 22 },
  queue: {
    overflow: "auto",
    maxHeight: { default: null, [narrow]: "30vh" },
    backgroundColor: "var(--surface)",
    borderRightWidth: 1,
    borderRightStyle: "solid",
    borderRightColor: "var(--line)",
  },
  item: {
    display: "grid",
    gap: 4,
    width: "100%",
    textAlign: "left",
    padding: "12px 14px",
    borderWidth: 0,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
    backgroundColor: "transparent",
    overflowWrap: "anywhere",
  },
  current: {
    color: "var(--accent-strong)",
    backgroundColor: "var(--wash)",
    borderBottomColor: "var(--accent)",
    boxShadow: "inset 4px 0 0 var(--cut)",
    "--hover-shadow": "inset 4px 0 0 var(--cut)",
  },
  meta: { fontSize: 12, color: "var(--muted)", overflowWrap: "anywhere" },
  page: {
    display: "grid",
    gridTemplateRows: "auto minmax(0, 1fr)",
    minWidth: 0,
    minHeight: { default: 0, [narrow]: "80vh" },
  },
  views: {
    display: "flex",
    flexWrap: "wrap",
    gap: 6,
    alignItems: "center",
    padding: "8px 14px",
    backgroundColor: "var(--paper)",
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  frames: {
    display: "grid",
    gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
    minHeight: 0,
    backgroundColor: "var(--surface-editor)",
    overflow: "hidden",
  },
  behind: { visibility: "hidden" },
  visitor: {
    gridArea: "1 / 1",
    display: "grid",
    gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
    minHeight: 0,
  },
  builtIn: {
    gridArea: "1 / 1",
    overflow: "auto",
    marginInline: "auto",
    maxWidth: "100%",
    minWidth: 0,
  },
  marked: { outlineWidth: 2, outlineStyle: "solid", outlineColor: "var(--cut)", outlineOffset: -2 },
  fields: {
    gridArea: "1 / 1",
    overflow: "auto",
    padding: 22,
    backgroundColor: "var(--paper)",
  },
  component: {
    maxWidth: 760,
    marginInline: "auto",
    paddingBlock: 18,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  componentName: { fontSize: 15, fontWeight: 650, margin: "0 0 12px" },
  panel: {
    display: "flex",
    flexDirection: "column",
    minHeight: 0,
    backgroundColor: "var(--paper)",
    borderLeftWidth: { default: 1, [narrow]: 0 },
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
  },
  about: {
    flex: 1,
    overflow: { default: "auto", [narrow]: "visible" },
    padding: 18,
    minWidth: 0,
  },
  decided: {
    padding: 18,
    fontWeight: 600,
    overflowWrap: "anywhere",
    backgroundColor: "var(--surface)",
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  goOn: { marginTop: 12, width: "100%", textAlign: "left" },
  last: { margin: "6px 0 0", fontWeight: 400, color: "var(--muted)", outlineStyle: "none" },
  title: { fontSize: 18, fontWeight: 650, margin: "0 0 6px", outlineStyle: "none" },
  section: {
    marginTop: 18,
    paddingTop: 16,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  sectionHeading: { fontSize: 14, fontWeight: 650, margin: "0 0 12px" },
  changesHeading: { display: "flex", alignItems: "baseline" },
  notice: { marginTop: 14 },
  message: {
    margin: "0 0 14px",
    padding: "2px 0 2px 12px",
    whiteSpace: "pre-line",
    lineHeight: 1.5,
    overflowWrap: "anywhere",
    borderLeftWidth: 3,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--ink)",
  },
  none: { margin: 0, color: "var(--muted)", lineHeight: 1.5 },
  decision: {
    padding: 18,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  undecided: { margin: 0, lineHeight: 1.5 },
  consequence: { fontSize: 12, lineHeight: 1.5, color: "var(--muted)", margin: "0 0 10px" },
  uses: { borderWidth: 1, borderStyle: "solid", borderColor: "var(--line)" },
  feedback: { minHeight: 64, marginBottom: 10 },
  actions: { display: "flex", gap: 8, flexWrap: "wrap" },
  grow: { flex: 1 },
  key: {
    display: "inline-block",
    minWidth: 16,
    marginLeft: 7,
    padding: "0 4px",
    textAlign: "center",
    fontFamily: "inherit",
    fontSize: 11,
    fontWeight: 600,
    lineHeight: "16px",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "currentColor",
    opacity: 0.65,
  },
  keys: { display: { default: null, "@media (hover: none)": "none" } },
});

/** The key that does the same as the button it is in. */
const Key = (p: { name: string }) => (
  <kbd {...stylex.attrs(styles.key, styles.keys)} aria-hidden="true">
    {p.name}
  </kbd>
);

const filters = [
  { value: "submitted", label: reviewStatuses.submitted },
  { value: "changes_requested", label: reviewStatuses.changes_requested },
  { value: "approved", label: reviewStatuses.approved },
  { value: "all", label: "All" },
] as const;

const isTyping = (target: EventTarget | null) =>
  target instanceof Element && !!target.closest("input, textarea, select, [contenteditable]");

/** Submissions beside the submitted page and the decision, with a key for every step. */
export function Reviews(p: {
  data: Bootstrap;
  /** The `reviewKey` of the submission to open first. */
  initial?: string;
  onRefresh: () => Promise<void>;
  /** Tells which submission is on screen, or none after the last one or when leaving. */
  onRead: (review: AnyReview | undefined) => void;
  onOpen: (id: string) => void;
  onOpenItem: (id: string) => void;
}) {
  const [filter, setFilter] = createSignal<Review["status"] | "all">("submitted");
  const [view, setView] = createSignal<View>("page");
  /** All that each opened submission holds, by submission. Lists have only its heading. */
  const [contents, setContents] = createSignal<Record<string, Opened>>({});
  /** What each opened submission changes, by submission. */
  const [compared, setCompared] = createSignal<Record<string, Comparison>>({});
  /** The change that the reviewer is at, from the top. */
  const [at, setAt] = createSignal<number>();
  const [width, setWidth] = createSignal(0);
  /** Whom to see pages as. Until the reviewer chooses, that is someone who can read the page. */
  const [chosen, setChosen] = createSignal<Visitor>();
  const live = createMemo(() => liveAudiences(p.data));
  /** Whom a submission shows its page as, or nobody when all visitors get the same. */
  function visitorOf(review: FullReview): Visitor | undefined {
    const on = itemPage(review.submission_id);
    if (isItemReview(review) && !on) return;
    const pages = isItemReview(review)
      ? [on?.live?.page]
      : [review.content.page, liveContent(compared()[review.submission_id])?.page];
    const audience = pages[0]?.audience ?? live()[on?.id ?? ""] ?? "public";
    const differs =
      p.data.member_groups.groups.length > 0 ||
      audience !== "public" ||
      pages.some((page) => page && (page.audience !== "public" || isPersonalized(page.components)));
    if (!differs) return;
    const reader = readerOf(audience);
    const withItem =
      on?.live && visitorWith(on.components, on.live.page.components, audience, reader);
    return chosen() ?? withItem ?? reader;
  }
  const visitor = () => {
    const review = content(current()?.submission_id ?? "");
    return review && visitorOf(review);
  };
  const { busy, setBusy, error, setError, run } = createAction();
  /**
   * The last decision, which stays open until the reviewer goes on. If the next submission
   * took its place, a second click on Approve would publish a page that nobody has read.
   */
  const [decided, setDecided] = createSignal("");
  const [command, setCommand] = createSignal<FrameCommand>();
  /** Feedback not sent yet, by submission, so looking at another one loses nothing. */
  const [feedback, setFeedback] = createSignal<Record<string, string>>({});
  let heading: HTMLHeadingElement | undefined;
  let confirmation: HTMLElement | undefined;
  let feedbackInput: HTMLTextAreaElement | undefined;
  let approveButton: HTMLButtonElement | undefined;
  let panel: HTMLElement | undefined;

  const all = createMemo(() => allReviews(p.data));
  const matches = (review: AnyReview, status: ReturnType<typeof filter>) =>
    status === "all" || review.status === status;
  const visible = createMemo(() => all().filter((r) => matches(r, filter())));
  const initial = untrack(() => all().find((r) => reviewKey(r) === p.initial));
  /**
   * The submission that the reviewer opened, or else the first in the list. It stays when others
   * submit or decide meanwhile. It is null when the chosen status has none.
   */
  const [opened, setOpened] = createSignal<AnyReview | null | undefined>((last) => {
    const first = visible()[0];
    return last ?? (last === undefined ? initial : undefined) ?? first;
  });
  const current = createMemo(() => {
    const review = opened() ?? undefined;
    // The list says the old status until it loads again after a decision.
    if (decided()) return review;
    return all().find((r) => r.submission_id === review?.submission_id) ?? review;
  });
  /** Where the open submission is in the list, or -1 when it is not there, as after a decision. */
  const listed = createMemo(() =>
    visible().findIndex((r) => r.submission_id === current()?.submission_id),
  );
  /** The same, or the place it had, which the next one has now. */
  const index = createMemo((last?: number): number =>
    listed() >= 0 ? listed() : Math.min(last ?? 0, Math.max(0, visible().length - 1)),
  );
  const next = () => visible()[listed() < 0 ? index() : index() + 1];
  /** Where to go on after a decision: the next one, or back to one that was skipped. */
  const following = () => next() ?? (listed() < 0 ? undefined : visible()[index() - 1]);
  /** The open submission and the next one, whose page loads in advance. */
  const loaded = createMemo(() =>
    [current(), following()].flatMap((review) => (review ? [review.submission_id] : [])),
  );
  /** A submission that has replaced the open one since. */
  const newer = () => {
    const open = current();
    return open && !all().some((r) => r.submission_id === open.submission_id)
      ? all().find((r) => reviewKey(r) === reviewKey(open))
      : undefined;
  };
  async function load(review: AnyReview) {
    const id = review.submission_id;
    const open = (opened: Opened) => setContents((others) => ({ ...others, [id]: opened }));
    const settle = (comparison: Comparison) =>
      setCompared((others) => ({ ...others, [id]: comparison }));
    open({ state: "loading" });
    settle({ state: "loading" });
    let full: FullReview;
    try {
      full = isItemReview(review) ? review : await api.submission(review.id);
      if (full.submission_id !== id) throw new Error("someone submitted a newer version of this");
    } catch (e) {
      return open({ state: "failed", message: errorMessage(e) });
    }
    // The page decides whom to show it as, so it comes first.
    const on = isItemReview(full) && p.data.app_preview ? await firstPage(full.id) : undefined;
    open({ state: "open", review: full, on });
    try {
      settle(await compare(full, p.data));
    } catch (e) {
      settle({ state: "failed", message: errorMessage(e) });
    }
  }
  /** Loads a submission, unless that is under way or done. */
  function prepare(id: string) {
    const review = all().find((r) => r.submission_id === id);
    const failed = [contents()[id], compared()[id]].some(
      (known) => !known || known.state === "failed",
    );
    if (review && failed) void load(review);
  }
  const content = (id: string) => {
    const opened = contents()[id];
    return opened?.state === "open" ? opened.review : undefined;
  };
  /** The page that a submitted shared item shows on, if there is one. */
  const itemPage = (id: string) => {
    const opened = contents()[id];
    return opened?.state === "open" ? opened.on : undefined;
  };
  let asked = "";
  /** Shows a submitted shared item on another page. */
  async function changePage(review: FullReview, page: string) {
    const { pages } = itemPage(review.submission_id)!;
    asked = page;
    const on = await showOn(review.id, pages, page);
    if (asked !== page) return;
    setContents((all) => ({ ...all, [review.submission_id]: { state: "open", review, on } }));
  }
  const comparison = () => compared()[current()?.submission_id ?? ""];
  const changes = () => {
    const found = comparison();
    return found?.state === "compared" ? found.entries : [];
  };
  /** Scrolls the page to a change. One that readers no longer get shows on the live page. */
  function showChange(index: number) {
    const entry = changes()[index];
    if (!entry) return;
    setAt(index);
    flush();
    panel?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
    const id = current()!.submission_id;
    const review = content(id);
    const on = itemPage(id);
    // A change can be in a version for others, which the page shows only to them.
    const inside = entry.component ? [entry.component] : (on?.components ?? []);
    const page =
      on?.live?.page ??
      (entry.kind === "removed" || !review || isItemReview(review)
        ? liveContent(comparison())?.page
        : review.content.page);
    const now = visitor();
    if (page && now && inside.length) {
      const other = visitorWith(inside, page.components, page.audience, now);
      if (other && other !== now) setChosen(other);
    }
    if (!entry.component) return;
    setView(entry.kind === "removed" ? "live" : "page");
    setCommand({ show: { component: entry.component } });
  }
  function toggleLive() {
    if (comparison()?.state !== "compared") return;
    setView(view() === "live" ? "page" : "live");
    const component = changes()[at() ?? -1]?.component;
    if (component) setCommand({ show: { component } });
  }
  /** Why this member cannot decide about a submission that is still in review. */
  const undecided = () => {
    const review = current();
    if (review?.status !== "submitted" || newer()) return "";
    if (outdated(p.data, review))
      return "The draft changed after it was submitted, so nobody can approve this version. Submit the draft again.";
    return p.data.access.role === "editor"
      ? "Waiting for a reviewer or administrator to decide. If you change the draft, submit it again."
      : "";
  };
  /** Nobody decides about a submission that is not on screen yet. */
  const canDecide = () =>
    p.data.access.role !== "editor" &&
    !newer() &&
    !undecided() &&
    current()?.status === "submitted" &&
    !!content(current()!.submission_id);

  function open(review: AnyReview | undefined) {
    if (!review || busy()) return;
    prepare(review.submission_id);
    setOpened(review);
    setAt(undefined);
    setCommand(undefined);
    if (view() === "live") setView("page");
    setError("");
    setDecided("");
  }
  /** Opens a submission without the mouse, so a screen reader reads its title next. */
  function step(review: AnyReview | undefined) {
    if (!review || busy()) return;
    open(review);
    flush();
    heading?.focus();
  }
  async function decide(review: AnyReview, approve: boolean) {
    const text = feedback()[review.submission_id] ?? "";
    if (busy() || (!approve && !text.trim())) return;
    const { title } = submitted(review);
    const later = publishAt(review) ?? 0;
    const message = !approve
      ? `Asked for changes to “${title}”.`
      : later > Date.now() / 1000
        ? `Approved “${title}”. It goes live ${formatTime(later)}.`
        : `Published “${title}”.`;
    await run(async () => {
      const saved = isItemReview(review)
        ? await api.reviewItem(review, approve, text)
        : await api.review(review, approve, text);
      setOpened(saved);
      setDecided(message);
      setBusy(false);
      flush();
      confirmation?.focus();
      await p.onRefresh();
    });
  }
  const shortcuts: Record<string, () => void> = {
    j: () => step(decided() ? following() : next()),
    k: () => step(visible()[index() - 1]),
    n: () => showChange((at() ?? -1) + 1),
    p: () => showChange((at() ?? changes().length) - 1),
    l: toggleLive,
    f: () => setView(view() === "fields" ? "page" : "fields"),
    a: () => approveButton?.focus(),
    r: () => feedbackInput?.focus(),
    e: () => {
      const review = current();
      if (review) (isItemReview(review) ? p.onOpenItem : p.onOpen)(review.id);
    },
    PageDown: () => setCommand({ turn: 0.85 }),
    PageUp: () => setCommand({ turn: -0.85 }),
  };
  const press = (key: string) => {
    const action = shortcuts[key.length === 1 ? key.toLowerCase() : key];
    action?.();
    return !!action;
  };
  onSettled(() => {
    const listen = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
      if (isTyping(event.target) || document.querySelector("dialog[open]")) return;
      if (press(event.key)) event.preventDefault();
    };
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  });
  return (
    <section {...stylex.attrs(styles.screen)} aria-label="Reviews">
      <div {...stylex.attrs(styles.header)}>
        <h1 {...stylex.attrs(styles.heading)}>Reviews</h1>
        <div {...stylex.attrs(styles.filters)} role="group" aria-label="Review status">
          <For each={filters}>
            {(item) => (
              <button
                {...stylex.attrs(
                  common.button,
                  styles.filter,
                  filter() === item.value && common.primary,
                )}
                aria-pressed={filter() === item.value ? "true" : "false"}
                disabled={busy()}
                onClick={() => {
                  setFilter(item.value);
                  setOpened(all().find((r) => matches(r, item.value)) ?? null);
                  setError("");
                  setDecided("");
                }}
              >
                {item.label} ({all().filter((r) => matches(r, item.value)).length})
              </button>
            )}
          </For>
        </div>
        <Show when={!decided() && visible().length > 1}>
          <span {...stylex.attrs(styles.meta, styles.end)}>
            {index() + 1} of {visible().length}
            <Key name="J" /> next
            <Key name="K" /> previous
          </span>
        </Show>
      </div>
      <div>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Reviews" />
        </Show>
      </div>
      <Show
        when={current()}
        fallback={
          <p {...stylex.attrs(styles.empty)}>
            {all().length
              ? "No submissions in this status. Choose another status to see earlier decisions."
              : "No submissions yet. Open a page or shared item and choose Submit for review."}
          </p>
        }
      >
        <div {...stylex.attrs(styles.workspace)}>
          <nav {...stylex.attrs(styles.queue)} aria-label="Submissions">
            <For each={visible()}>
              {(review) => (
                <button
                  {...stylex.attrs(
                    common.button,
                    styles.item,
                    current()?.submission_id === review.submission_id && styles.current,
                  )}
                  aria-pressed={
                    current()?.submission_id === review.submission_id ? "true" : "false"
                  }
                  disabled={busy()}
                  onClick={() => open(review)}
                >
                  <strong>{submitted(review).title}</strong>
                  <span {...stylex.attrs(styles.meta)}>{submitted(review).detail}</span>
                  <span {...stylex.attrs(styles.meta)}>
                    {review.submitted_by}
                    {publishAt(review) ? ` · Publish ${formatTime(publishAt(review)!)}` : ""}
                  </span>
                </button>
              )}
            </For>
          </nav>
          <section {...stylex.attrs(styles.page)} aria-label="Submitted preview">
            <div {...stylex.attrs(styles.views)}>
              <button
                {...stylex.attrs(
                  common.button,
                  styles.filter,
                  view() === "page" && common.selected,
                )}
                aria-pressed={view() === "page" ? "true" : "false"}
                onClick={() => setView("page")}
              >
                Page
              </button>
              <button
                {...stylex.attrs(
                  common.button,
                  styles.filter,
                  view() === "fields" && common.selected,
                )}
                aria-pressed={view() === "fields" ? "true" : "false"}
                onClick={() => setView("fields")}
              >
                All fields
                <Key name="F" />
              </button>
              <Show when={comparison()?.state === "compared"}>
                <button
                  {...stylex.attrs(
                    common.button,
                    styles.filter,
                    view() === "live" && common.selected,
                  )}
                  aria-pressed={view() === "live" ? "true" : "false"}
                  title="What readers see now"
                  onClick={toggleLive}
                >
                  Live now
                  <Key name="L" />
                </button>
              </Show>
              <Show when={view() !== "fields" && visitor()}>
                {(visitor) => (
                  <VisitorChoice
                    visitor={visitor()}
                    groups={p.data.member_groups.groups}
                    onChange={setChosen}
                  />
                )}
              </Show>
              <Show when={view() !== "fields"}>
                <PreviewWidths width={width()} onChange={setWidth} />
              </Show>
            </div>
            <div
              {...stylex.attrs(styles.frames)}
              style={{ "--preview-width": width() ? `${width()}px` : "100%" }}
            >
              <For each={loaded()}>
                {(id) => {
                  onSettled(() => prepare(id));
                  return (
                    <Show
                      when={content(id)}
                      fallback={
                        <Show when={current()?.submission_id === id}>
                          <Unopened opened={contents()[id]} onRetry={() => void load(current()!)} />
                        </Show>
                      }
                    >
                      {(review) => (
                        <Submission
                          data={p.data}
                          review={review()}
                          shown={current()?.submission_id === id}
                          view={view()}
                          comparison={compared()[id]}
                          visitor={visitorOf(review())}
                          on={itemPage(id)}
                          onPage={(page) => void changePage(review(), page)}
                          live={live()}
                          command={command()}
                          onKey={press}
                        />
                      )}
                    </Show>
                  );
                }}
              </For>
            </div>
          </section>
          <For each={loaded().slice(0, 1)}>
            {(id) => {
              // A reload brings a new object for the same submission.
              const review = createMemo(
                (last?: AnyReview) =>
                  [current(), ...all()].find((r) => r?.submission_id === id) ?? last!,
              );
              onSettled(() => {
                p.onRead(review());
                return () => p.onRead(undefined);
              });
              return (
                <aside
                  ref={(element) => {
                    panel = element;
                  }}
                  {...stylex.attrs(styles.panel)}
                  aria-label="Review decision"
                >
                  <Show when={newer()}>
                    {(review) => (
                      <div {...stylex.attrs(styles.decided)}>
                        {review().submitted_by} submitted a newer version of this.
                        <button
                          {...stylex.attrs(common.button, common.primary, styles.goOn)}
                          onClick={() => step(review())}
                        >
                          Open the newer version
                        </button>
                      </div>
                    )}
                  </Show>
                  <div {...stylex.attrs(!!decided() && styles.decided)}>
                    <div role="status">{decided()}</div>
                    <Show when={decided()}>
                      <Show
                        when={following()}
                        fallback={
                          <p
                            ref={(element) => {
                              confirmation = element;
                            }}
                            tabindex="-1"
                            {...stylex.attrs(styles.last)}
                          >
                            Nothing else is waiting for you here.
                          </p>
                        }
                      >
                        {(review) => (
                          <button
                            ref={(element) => {
                              confirmation = element;
                            }}
                            {...stylex.attrs(common.button, common.primary, styles.goOn)}
                            onClick={() => step(review())}
                          >
                            Next: {submitted(review()).title}
                            <Key name="J" />
                          </button>
                        )}
                      </Show>
                    </Show>
                  </div>
                  <About
                    review={review()}
                    submission={content(id)}
                    data={p.data}
                    comparison={compared()[id]}
                    at={at()}
                    onShow={showChange}
                    headingRef={(element) => {
                      heading = element;
                    }}
                  >
                    <button
                      {...stylex.attrs(common.button, styles.filter)}
                      disabled={busy()}
                      onClick={() =>
                        (isItemReview(review()) ? p.onOpenItem : p.onOpen)(review().id)
                      }
                    >
                      Open current draft
                      <Key name="E" />
                    </button>
                  </About>
                  <Show when={undecided()}>
                    <p {...stylex.attrs(styles.decision, styles.undecided)}>{undecided()}</p>
                  </Show>
                  <Show when={canDecide()}>
                    <form
                      {...stylex.attrs(styles.decision)}
                      onSubmit={(e) => {
                        e.preventDefault();
                        const approve = (e.submitter as HTMLButtonElement)?.value !== "changes";
                        void decide(review(), approve);
                      }}
                    >
                      <Consequence review={review()} data={p.data} />
                      <textarea
                        ref={(element) => {
                          feedbackInput = element;
                        }}
                        aria-label="Feedback"
                        placeholder="Feedback. Needed when you ask for changes."
                        {...stylex.attrs(common.control, common.textarea, styles.feedback)}
                        value={feedback()[id] ?? ""}
                        disabled={busy()}
                        onInput={(e) => setFeedback({ ...feedback(), [id]: e.currentTarget.value })}
                        onKeyDown={(e) => {
                          if (e.key === "Escape") e.currentTarget.blur();
                          if (e.key === "Enter" && (e.metaKey || e.ctrlKey))
                            void decide(review(), false);
                        }}
                      />
                      <div {...stylex.attrs(styles.actions)}>
                        <button
                          {...stylex.attrs(common.button)}
                          value="changes"
                          disabled={busy() || !(feedback()[id] ?? "").trim()}
                          title="Ctrl+Enter or ⌘+Enter in the feedback"
                        >
                          Request changes
                          <Key name="R" />
                        </button>
                        <button
                          ref={(element) => {
                            approveButton = element;
                          }}
                          {...stylex.attrs(common.button, common.primary, styles.grow)}
                          value="approve"
                          disabled={busy()}
                          title="A, then Enter"
                        >
                          {(publishAt(review()) ?? 0) > Date.now() / 1000
                            ? "Approve and schedule"
                            : "Approve and publish"}
                          <Key name="A" />
                        </button>
                      </div>
                    </form>
                  </Show>
                </aside>
              );
            }}
          </For>
        </div>
      </Show>
    </section>
  );
}

/** The submitted page, what readers see now, or every field of the submission. */
type View = "page" | "live" | "fields";
type Comparison =
  | { state: "loading" }
  /** Readers have never seen it, or it is offline. */
  | { state: "new" }
  | { state: "failed"; message: string }
  | { state: "compared"; entries: ChangeEntry[]; names: Names; live: Content | ItemContent };

/** What is known of a submission once someone opens it. */
type Opened =
  | { state: "loading" }
  | { state: "failed"; message: string }
  | { state: "open"; review: FullReview; on?: ItemPage };

/** The live page that shows a submitted shared item, and the others that could. */
type ItemPage = {
  pages: ItemUses["pages"];
  id: string;
  /** Missing when it did not load. The site can still show the page. */
  live?: Content;
  /** The components that show the item, or none when every reader of the page gets it. */
  components: string[];
};

async function showOn(item: string, pages: ItemUses["pages"], id: string): Promise<ItemPage> {
  const live = await api.livePage(id).catch(() => undefined);
  return { pages, id, live, components: live ? componentsWith(item, live) : [] };
}

/** The first page that shows the item. Without one, the reviewer reads its fields. */
async function firstPage(item: string) {
  const uses = await api.itemUses(item).catch(() => undefined);
  const first = uses?.pages[0];
  return first && showOn(item, uses.pages, first.id);
}

const isLive = (review: FullReview, data: Bootstrap) =>
  (isItemReview(review) ? data.items : data.pages).find((draft) => draft.id === review.id)
    ?.published_revision !== null;

async function compare(review: FullReview, data: Bootstrap): Promise<Comparison> {
  if (!isLive(review, data)) return { state: "new" };
  const links = draftLinks(data.pages);
  const media = (more: Media[]) => [...data.media, ...more];
  if (isItemReview(review)) {
    const live = await api.liveItem(review.id);
    const names = {
      media: media(live.media),
      links,
      items: data.items,
      groups: data.member_groups.groups,
    };
    const { fields } = itemChanges(live, review.content, names);
    const name = review.content.item_type.name;
    return {
      state: "compared",
      entries: fields.length ? [{ name, kind: "changed", fields }] : [],
      names,
      live,
    };
  }
  const live = await api.livePage(review.id);
  const names = {
    media: media(live.media),
    links: [...links, ...live.links],
    items: [...data.items, ...live.items],
    groups: data.member_groups.groups,
  };
  const { fields, components } = pageChanges(live, review.content, names);
  return {
    state: "compared",
    entries: [
      ...(fields.length ? [{ name: "Page fields", kind: "changed" as const, fields }] : []),
      ...components.map(({ id, ...change }) => ({ ...change, component: id })),
    ],
    names,
    live,
  };
}

/** Stands where the submission will be. */
function Unopened(p: { opened?: Opened; onRetry: () => void }) {
  return (
    <Show
      when={p.opened?.state === "failed" && p.opened}
      fallback={
        <p {...stylex.attrs(styles.empty)} role="status">
          Opening submission…
        </p>
      }
    >
      {(failed) => (
        <div {...stylex.attrs(styles.empty)}>
          <ErrorAlert
            message={`Could not open this submission: ${failed().message}`}
            screen="Reviews"
          />
          <button {...stylex.attrs(common.button)} onClick={() => p.onRetry()}>
            Retry
          </button>
        </div>
      )}
    </Show>
  );
}

type ShownProps = {
  data: Bootstrap;
  shown: boolean;
  view: View;
  comparison?: Comparison;
  /** Whom to show the page as. Undefined when all visitors get the same. */
  visitor?: Visitor;
  live: LiveAudiences;
  /** The page that a submitted shared item shows on. */
  on?: ItemPage;
  onPage: (id: string) => void;
  command?: FrameCommand;
  onKey: (key: string) => void;
};

/** One submission as its page looks, as that page is now, or as all its fields. */
function Submission(p: ShownProps & { review: FullReview }) {
  const review = untrack(() => p.review);
  const links = () => draftLinks(p.data.pages);
  const live = () => liveContent(p.comparison);
  return isItemReview(review) ? (
    <ItemSubmission {...p} review={review} />
  ) : (
    <>
      <Show
        when={p.data.app_preview}
        fallback={
          <>
            <BuiltIn {...p} content={review.content} shown={p.shown && p.view === "page"} />
            <Show when={p.shown && p.view === "live" && live()}>
              {(content) => <BuiltIn {...p} content={content()} shown />}
            </Show>
          </>
        }
      >
        <VisitorFrame
          {...p}
          audience={review.content.page.audience}
          load={(visitor) => api.previewReview(review, visitor)}
          title={`${review.content.page.title} as submitted`}
          shown={p.shown && p.view === "page"}
          changed={marked(p.comparison)}
        />
        <LiveFrame {...p} page={review.id} changed={marked(p.comparison)} />
      </Show>
      <Show when={p.shown && p.view === "fields"}>
        <Pane {...p}>
          <For each={review.content.page.components}>
            {(component) => {
              const type = review.content.component_types.find((t) => t.id === component.type_id);
              return (
                <section {...stylex.attrs(styles.component)} data-reviewed={component.id}>
                  <h3 {...stylex.attrs(styles.componentName)}>{type?.name ?? component.type_id}</h3>
                  <FieldList
                    fields={type?.fields ?? []}
                    values={component.fields}
                    media={review.content.media}
                    links={links()}
                    items={p.data.items}
                  />
                </section>
              );
            }}
          </For>
        </Pane>
      </Show>
    </>
  );
}

const marked = (comparison: Comparison | undefined): Marked[] =>
  comparison?.state === "compared"
    ? comparison.entries.flatMap(({ component }) => (component ? [{ component }] : []))
    : [];

const liveContent = (comparison?: Comparison) =>
  comparison?.state === "compared" && "page" in comparison.live ? comparison.live : undefined;

/** The page on the site as the chosen visitor gets it, in a new frame for each visitor. */
function VisitorFrame(
  p: Pick<ShownProps, "data" | "visitor" | "shown" | "command" | "onKey"> & {
    audience: Audience;
    load: (visitor?: Visitor) => Promise<PreviewLink>;
    title: string;
    changed: Marked[];
    start?: Marked;
  },
) {
  return (
    <For each={[previewQuery(p.visitor)]}>
      {() => (
        <div {...stylex.attrs(styles.visitor, !p.shown && styles.behind)}>
          <ForVisitor
            visitor={p.visitor}
            audience={p.audience}
            groups={p.data.member_groups.groups}
          >
            <SiteFrame
              load={() => p.load(p.visitor)}
              title={p.title}
              shown={p.shown}
              changed={p.changed}
              start={p.start}
              command={p.command}
              onKey={p.onKey}
              hint={hint}
            />
          </ForVisitor>
        </div>
      )}
    </For>
  );
}

const hint = "All fields shows the same content without it.";

/** The live version of a page, which loads when the reviewer first looks at it. */
function LiveFrame(p: ShownProps & { page: string; changed: Marked[]; start?: Marked }) {
  const opened = createMemo((before?: boolean) => before || (p.shown && p.view === "live"));
  return (
    <Show when={opened()}>
      <VisitorFrame
        {...p}
        audience={p.live[p.page] ?? "public"}
        load={(visitor) => api.previewLive(p.page, visitor)}
        title="What readers see now"
        shown={p.shown && p.view === "live"}
      />
    </Show>
  );
}

/** Carries out the reviewer's commands in an element that the admin scrolls itself. */
function follow(p: { shown: boolean; command?: FrameCommand }, element: () => HTMLElement) {
  createEffect(
    () => p.command,
    (command) => {
      if (!command || !untrack(() => p.shown)) return;
      if ("turn" in command)
        return element().scrollBy({ top: element().clientHeight * command.turn });
      if ("component" in command.show)
        element()
          .querySelector(`[data-reviewed="${CSS.escape(command.show.component)}"]`)
          ?.scrollIntoView({ block: "center" });
    },
  );
}

function Pane(p: { shown: boolean; command?: FrameCommand; children: JSX.Element }) {
  let element!: HTMLDivElement;
  follow(p, () => element);
  return (
    <div
      ref={(node) => {
        element = node;
      }}
      {...stylex.attrs(styles.fields)}
    >
      {p.children}
    </div>
  );
}

/** A version of a page in the built-in site's design, for a CMS without a connected site. */
function BuiltIn(p: ShownProps & { content: Content }) {
  let element!: HTMLDivElement;
  follow(p, () => element);
  const changed = createMemo(
    () => new Set(marked(p.comparison).flatMap((at) => ("component" in at ? [at.component] : []))),
  );
  return (
    <div
      ref={(node) => {
        element = node;
      }}
      {...stylex.attrs(styles.builtIn, !p.shown && styles.behind)}
      style={{ width: "var(--preview-width)", "container-type": "inline-size" }}
      data-site=""
      onClick={(e) => {
        if ((e.target as HTMLElement).closest("a")) e.preventDefault();
      }}
    >
      <ForVisitor
        visitor={p.visitor}
        audience={p.content.page.audience}
        groups={p.data.member_groups.groups}
      >
        <Components
          components={
            p.visitor ? seenBy(p.visitor, p.content.page.components) : p.content.page.components
          }
          componentTypes={p.content.component_types}
          regions={p.content.template.regions}
          media={p.content.media}
          links={draftLinks(p.data.pages)}
          items={p.data.items}
          wrap={(component, shown) => (
            <div
              {...stylex.attrs(changed().has(component.id) && styles.marked)}
              data-reviewed={component.id}
            >
              {shown}
            </div>
          )}
        />
      </ForVisitor>
    </div>
  );
}

/** A submitted shared item on one of the live pages that show it, or its fields alone. */
function ItemSubmission(p: ShownProps & { review: ItemReview }) {
  const review = untrack(() => p.review);
  const item = { item: review.id };
  /** The version whose fields to list. */
  const content = () => {
    const live = p.view === "live" && p.comparison?.state === "compared" && p.comparison.live;
    return live && "item" in live ? live : review.content;
  };
  return (
    <>
      <Show when={p.on}>
        <For each={[p.on!.id]}>
          {(id) => (
            <>
              <VisitorFrame
                {...p}
                audience={p.live[id] ?? "public"}
                load={(visitor) => api.previewItemReview(review, id, visitor)}
                title={`${review.content.item.name} as submitted, on a page that shows it`}
                shown={p.shown && p.view === "page"}
                changed={[item]}
                start={item}
              />
              <LiveFrame {...p} page={id} changed={[item]} start={item} />
            </>
          )}
        </For>
      </Show>
      <Show when={p.shown && (p.view === "fields" || !p.on)}>
        <Pane {...p}>
          <div {...stylex.attrs(styles.component)}>
            <h3 {...stylex.attrs(styles.componentName)}>{content().item.name}</h3>
            <FieldList
              fields={content().item_type.fields}
              values={content().item.fields}
              media={content().media}
              links={draftLinks(p.data.pages)}
              items={p.data.items}
            />
          </div>
        </Pane>
      </Show>
      <Show when={p.shown && p.view !== "fields" && p.on && p.on.pages.length > 1}>
        <PageChoice pages={p.on!.pages} value={p.on!.id} onChange={(id) => p.onPage(id)} />
      </Show>
    </>
  );
}

const choiceStyles = stylex.create({
  box: {
    gridArea: "1 / 1",
    placeSelf: "end center",
    display: "flex",
    alignItems: "center",
    gap: 8,
    margin: 12,
    padding: "6px 10px",
    fontSize: 12,
    backgroundColor: "var(--paper)",
    boxShadow: "var(--shadow-dialog)",
    zIndex: 1,
  },
  select: { width: "auto", maxWidth: 320, padding: "5px 8px" },
});

/** Which of the live pages that show a shared item to look at. */
function PageChoice(p: {
  pages: { id: string; title: string; slug: string }[];
  value: string;
  onChange: (id: string) => void;
}) {
  return (
    <label {...stylex.attrs(choiceStyles.box)}>
      Shown on
      <select
        {...stylex.attrs(common.control, choiceStyles.select)}
        value={p.value}
        onChange={(e) => p.onChange(e.currentTarget.value)}
      >
        <For each={p.pages}>{(page) => <option value={page.id}>{page.title}</option>}</For>
      </select>
    </label>
  );
}

/** What was submitted, by whom, and the fields that the page itself may not show. */
function About(p: {
  review: AnyReview;
  /** The same with its content, once that has loaded. */
  submission?: FullReview;
  data: Bootstrap;
  comparison?: Comparison;
  /** The change that the reviewer is at. */
  at?: number;
  onShow: (index: number) => void;
  headingRef: (element: HTMLHeadingElement) => void;
  children: JSX.Element;
}) {
  return (
    <div {...stylex.attrs(styles.about)}>
      <h2 ref={(element) => p.headingRef(element)} tabindex="-1" {...stylex.attrs(styles.title)}>
        {submitted(p.review).title}
      </h2>
      <p {...stylex.attrs(styles.meta)}>{submitted(p.review).detail}</p>
      <p>
        <span
          {...stylex.attrs(common.badge, p.review.status === "approved" && common.live)}
          data-status={p.review.status}
        >
          {reviewLabel(p.review)}
        </span>
      </p>
      <p {...stylex.attrs(styles.meta)}>
        Submitted by {p.review.submitted_by} · Revision {submitted(p.review).revision}
        {p.review.reviewed_by ? ` · Reviewed by ${p.review.reviewed_by}` : ""}
      </p>
      <Show when={publishAt(p.review)}>
        {(at) => <p {...stylex.attrs(styles.meta)}>Requested publish time: {formatTime(at())}</p>}
      </Show>
      <Show when={unpublishAt(p.review)}>
        {(at) => <p {...stylex.attrs(styles.meta)}>Requested expiry: {formatTime(at())}</p>}
      </Show>
      <Show when={p.review.message}>
        <blockquote {...stylex.attrs(styles.message)}>
          <span {...stylex.attrs(styles.meta)}>Message from {p.review.submitted_by}</span>
          <br />
          {p.review.message}
        </blockquote>
      </Show>
      {p.children}
      <Show when={p.review.feedback}>
        <p {...stylex.attrs(common.notice, common.warning)}>
          <strong>Feedback</strong>
          <br />
          {p.review.feedback}
        </p>
      </Show>
      <Show when={p.submission}>
        {(submission) => (
          <AboutContent
            review={submission()}
            data={p.data}
            comparison={p.comparison}
            at={p.at}
            onShow={p.onShow}
          />
        )}
      </Show>
    </div>
  );
}

/** What the submission holds beside the page itself: warnings, changes and page fields. */
function AboutContent(p: {
  review: FullReview;
  data: Bootstrap;
  comparison?: Comparison;
  at?: number;
  onShow: (index: number) => void;
}) {
  const used = () =>
    isItemReview(p.review)
      ? usedItems(p.review.content.item_type.fields, p.review.content.item.fields)
      : pageItems(
          p.review.content.page,
          [p.review.content.template],
          p.review.content.component_types,
        );
  const seo = () => (isItemReview(p.review) ? undefined : p.review.content.page.seo);
  const hasFields = () => {
    if (isItemReview(p.review)) return true;
    const { page, template } = p.review.content;
    return (
      !!template.fields?.length ||
      !!(page.seo.title || page.seo.description || page.seo.image || page.aliases.length)
    );
  };
  return (
    <>
      <div {...stylex.attrs(styles.notice)}>
        <Show when={!isItemReview(p.review) && p.review}>
          {(review) => (
            <>
              <p {...stylex.attrs(styles.meta)}>
                Who can read it:{" "}
                {audienceLabel(review().content.page.audience, p.data.member_groups.groups)}
              </p>
              <AudienceChange
                audience={review().content.page.audience}
                isLive={review().status === "submitted" && isLive(review(), p.data)}
                live={liveAudiences(p.data)[review().id]}
                groups={p.data.member_groups.groups}
              />
              <PlaceholderNotice
                components={review().content.page.components}
                componentTypes={review().content.component_types}
              />
            </>
          )}
        </Show>
        <NotLiveNotice ids={used()} items={p.data.items} />
      </div>
      <section {...stylex.attrs(styles.section)} aria-label="Changes">
        <Compared
          comparison={p.comparison}
          live={isLive(p.review, p.data)}
          at={p.at}
          onShow={p.onShow}
        />
      </section>
      <Show when={hasFields()}>
        <section
          {...stylex.attrs(styles.section)}
          aria-label={isItemReview(p.review) ? "Fields" : "Page fields"}
        >
          <h3 {...stylex.attrs(styles.sectionHeading)}>
            {isItemReview(p.review) ? "Fields" : "Page fields"}
          </h3>
          <FieldList
            fields={
              (isItemReview(p.review)
                ? p.review.content.item_type.fields
                : p.review.content.template.fields) ?? []
            }
            values={
              isItemReview(p.review) ? p.review.content.item.fields : p.review.content.page.fields
            }
            media={p.review.content.media}
            links={draftLinks(p.data.pages)}
            items={p.data.items}
          >
            <Show when={seo()?.title}>
              {(title) => <Labelled label="Title in search results">{title()}</Labelled>}
            </Show>
            <Show when={seo()?.description}>
              {(text) => <Labelled label="Description in search results">{text()}</Labelled>}
            </Show>
            <Show when={seo()?.image}>
              {(id) => (
                <Labelled label="Picture when shared">
                  <Value field={imageField} value={id()} media={p.review.content.media} />
                </Labelled>
              )}
            </Show>
            <Show when={!isItemReview(p.review) && p.review.content.page.aliases.join("\n")}>
              {(aliases) => <Labelled label="Route aliases">{aliases()}</Labelled>}
            </Show>
          </FieldList>
        </section>
      </Show>
    </>
  );
}
const imageField: Field = { name: "image", label: "Image", kind: "media", required: false };

/** What differs from the live version, or why there is nothing to compare. */
function Compared(p: {
  comparison?: Comparison;
  /** Whether readers see the page or item now, which approving can have changed since the comparison. */
  live: boolean;
  at?: number;
  onShow: (index: number) => void;
}) {
  const found = () => (p.comparison?.state === "compared" ? p.comparison : undefined);
  const message = () => {
    if (p.comparison?.state === "new")
      return p.live
        ? "Nothing of it was live before. Now it is."
        : "All of it is new. Readers see nothing of it today.";
    if (p.comparison?.state === "failed")
      return `Could not compare with the live version: ${p.comparison.message}`;
    return found() ? "The same as the live version." : "Comparing with the live version…";
  };
  return (
    <Show
      when={found()?.entries.length}
      fallback={<p {...stylex.attrs(styles.none)}>{message()}</p>}
    >
      {(count) => (
        <>
          <h3 {...stylex.attrs(styles.sectionHeading, styles.changesHeading)}>
            {count()} {count() === 1 ? "change" : "changes"}
            <span {...stylex.attrs(styles.meta, styles.end)}>
              <Key name="N" /> next
              <Key name="P" /> previous
            </span>
          </h3>
          <ChangeList
            entries={found()!.entries}
            names={found()!.names}
            current={p.at}
            onShow={p.onShow}
          />
        </>
      )}
    </Show>
  );
}

/** What approving does, next to the button that does it. */
function Consequence(p: { review: AnyReview; data: Bootstrap }) {
  const text = () => {
    if (isItemReview(p.review)) return "";
    const at = publishAt(p.review) ?? 0;
    const start =
      at > Date.now() / 1000
        ? `Approving schedules this revision to publish ${formatTime(at)}.`
        : "Approving publishes this revision immediately.";
    const now = p.data.expiries.find((e) => e.page_id === p.review.id)?.unpublish_at;
    const next = unpublishAt(p.review);
    if (next)
      return `${start} The page then expires ${formatTime(next)}${now && now !== next ? ` instead of ${formatTime(now)}` : ""}.`;
    // An expiry before the publication is only about the version live until then.
    return now && now > at ? `${start} It still expires ${formatTime(now)}.` : start;
  };
  return (
    <Show
      when={isItemReview(p.review)}
      fallback={<p {...stylex.attrs(styles.consequence)}>{text()}</p>}
    >
      <AffectedPages id={p.review.id} />
    </Show>
  );
}

/** The live pages that approving a shared item changes. */
function AffectedPages(p: { id: string }) {
  const uses = createRequest(() => api.itemUses(untrack(() => p.id)));
  return (
    <Show
      when={uses.value()}
      fallback={
        <p {...stylex.attrs(styles.consequence)}>
          {uses.error() ? "Could not check which pages use it." : "Checking which pages use it…"}
        </p>
      }
    >
      {(found) => (
        <details {...stylex.attrs(styles.consequence, styles.uses)}>
          <summary>Approving changes {countPages(found())} at once.</summary>
          <UsesList uses={found()} />
        </details>
      )}
    </Show>
  );
}
