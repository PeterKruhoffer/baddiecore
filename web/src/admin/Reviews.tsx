import { createMemo, createSignal, flush, For, onSettled, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Bootstrap, Review } from "../types";
import { api } from "../lib/api";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { Key } from "./Key";
import { About, Consequence } from "./ReviewAbout";
import {
  compare,
  type Comparison,
  firstPage,
  liveContent,
  type Opened,
  showOn,
} from "./reviewComparison";
import { reviews } from "./reviews.stylex";
import { Submission, Unopened, type View } from "./ReviewSubmission";
import { ErrorAlert } from "./ErrorAlert";
import { liveAudiences } from "../lib/fields";
import { isPersonalized, readerOf, type Visitor, visitorWith } from "../lib/visitors";
import {
  allReviews,
  type AnyReview,
  type FullReview,
  isItemReview,
  publishAt,
  reviewKey,
  reviewStatuses,
  submitted,
} from "../lib/reviews";
import { outdated } from "../lib/queue";
import { createAction, errorMessage } from "../lib/resource";
import { PreviewWidths } from "./PreviewWidths";
import type { FrameCommand } from "./SiteFrame";
import { VisitorChoice } from "./VisitorChoice";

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
  panel: {
    display: "flex",
    flexDirection: "column",
    minHeight: 0,
    backgroundColor: "var(--paper)",
    borderLeftWidth: { default: 1, [narrow]: 0 },
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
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
  decision: {
    padding: 18,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  undecided: { margin: 0, lineHeight: 1.5 },
  feedback: { minHeight: 64, marginBottom: 10 },
  actions: { display: "flex", gap: 8, flexWrap: "wrap" },
  grow: { flex: 1 },
});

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
          <span {...stylex.attrs(reviews.meta, reviews.end)}>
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
          <p {...stylex.attrs(reviews.empty)}>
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
                  <span {...stylex.attrs(reviews.meta)}>{submitted(review).detail}</span>
                  <span {...stylex.attrs(reviews.meta)}>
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
