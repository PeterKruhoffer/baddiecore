import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import type { Bootstrap, Item, PageSummary } from "../types";
import { api, mediaUrl } from "../lib/api";
import { createRequest, errorMessage } from "../lib/resource";
import { formatTime, timeZone } from "../lib/time";
import { type DraftTask, toDo, workQueue } from "../lib/queue";
import { type AnyReview, reviewKey, submitted } from "../lib/reviews";
import { Icon } from "./Icon";

const PHONE = "@media (max-width: 720px)";
/** Below this width the agenda and the recent edits go under the tasks. */
const NARROW = "@media (max-width: 1050px)";

const styles = stylex.create({
  head: {
    display: "flex",
    alignItems: "center",
    gap: { default: 10, [PHONE]: 5 },
    marginBottom: { default: 32, [PHONE]: 18 },
  },
  headText: { marginRight: "auto" },
  today: {
    color: "var(--muted)",
    fontSize: { default: 13, [PHONE]: 11 },
    margin: "0 0 5px",
    fontWeight: 500,
  },
  title: {
    fontSize: { default: 40, [PHONE]: 26 },
    fontWeight: 850,
    letterSpacing: "-0.055em",
    margin: 0,
  },
  headButton: {
    display: "flex",
    alignItems: "center",
    gap: { default: 8, [PHONE]: 4 },
    height: { default: 40, [PHONE]: 35 },
    padding: { default: "0 11px", [PHONE]: "0 8px" },
    fontSize: { default: 13, [PHONE]: 12 },
    fontWeight: 600,
    textAlign: "left",
  },
  newPage: {
    padding: { default: "0 17px", [PHONE]: "0 8px" },
    // Beats the cursor that styles.css gives every disabled button.
    cursor: { default: "pointer", ":disabled": "pointer !important" },
  },
  grid: {
    display: "grid",
    gridTemplateColumns: {
      default: "minmax(0, 1fr) minmax(304px, 32%)",
      [NARROW]: "minmax(0, 1fr)",
    },
    gap: "clamp(20px, 2.6vw, 44px)",
    overflowWrap: "anywhere",
  },
  aside: {
    display: { default: null, [NARROW]: "grid" },
    gridTemplateColumns: "repeat(auto-fit, minmax(min(280px, 100%), 1fr))",
    gap: 15,
    alignItems: "start",
  },
  heading: {
    display: "flex",
    alignItems: "center",
    gap: 10,
    fontSize: 13,
    fontWeight: 800,
    letterSpacing: "0.04em",
    textTransform: "uppercase",
    margin: "26px 0 13px",
  },
  asideHeading: { margin: "0 0 13px" },
  small: { fontSize: 12, color: "var(--muted)", fontWeight: 400, letterSpacing: 0 },
  headingSmall: { textTransform: "none" },
  zone: { marginLeft: "auto", fontSize: 11 },
  strong: {
    display: "block",
    fontSize: 14,
    fontWeight: 620,
    letterSpacing: "-0.15px",
    marginBottom: 4,
  },
  mark: { width: 9, height: 9, transform: "skew(-14deg)" },
  review: { backgroundColor: "var(--dot-review)" },
  draft: { backgroundColor: "var(--dot-draft)" },
  /** A button without a look of its own. */
  plain: {
    display: "flex",
    alignItems: "center",
    gap: 10,
    font: "inherit",
    color: "inherit",
    textAlign: "left",
    padding: 0,
    borderWidth: 0,
    backgroundColor: "transparent",
    cursor: "pointer",
  },
  tabs: {
    display: "flex",
    alignItems: "center",
    flexWrap: "wrap",
    gap: { default: "clamp(12px, 1.9vw, 30px)", [PHONE]: 10 },
    marginBottom: 20,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  tab: {
    gap: { default: 7, [PHONE]: 3 },
    fontSize: { default: 13, [PHONE]: 12 },
    fontWeight: 550,
    color: "var(--muted)",
    padding: "9px 0 14px",
    borderBottomWidth: 2,
    borderBottomStyle: "solid",
    borderBottomColor: "transparent",
    marginBottom: -1,
  },
  tabOn: {
    color: "var(--accent)",
    paddingBottom: 13,
    borderBottomWidth: 3,
    borderBottomColor: "var(--cut)",
  },
  count: {
    backgroundColor: "var(--count)",
    padding: { default: "2px 6px", [PHONE]: "2px 4px" },
    borderRadius: "var(--radius-sm)",
    fontSize: 11,
  },
  countOn: { backgroundColor: "var(--count-on)", color: "var(--on-fill)" },
  failures: {
    backgroundColor: "var(--error-wash)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--error-edge)",
    color: "var(--error-ink)",
    margin: "9px 0",
    fontSize: 13,
    padding: "13px 16px",
  },
  failuresSummary: { display: "flex", alignItems: "center", gap: 10 },
  details: {
    marginLeft: "auto",
    fontSize: 12,
    textDecorationLine: "underline",
    textUnderlineOffset: 3,
  },
  card: {
    overflow: "hidden",
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius-lg)",
    boxShadow: "var(--shadow-card)",
  },
  asideCard: { padding: "20px 21px" },
  row: { backgroundColor: { default: "transparent", ":hover": "var(--wash)" } },
  /** A row as wide as its card, which would cut off a focus ring around it. */
  fullRow: { width: "100%", "--focus-offset": "-3px" },
  task: {
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    padding: { default: "14px 17px", [PHONE]: 12 },
    gap: { default: 15, [PHONE]: 9 },
  },
  cover: {
    display: "grid",
    placeItems: "center",
    flex: "none",
    width: { default: 62, [PHONE]: 44 },
    height: { default: 49, [PHONE]: 44 },
    objectFit: "cover",
    borderRadius: "var(--radius)",
    backgroundColor: "var(--wash)",
    color: "var(--accent)",
  },
  action: {
    display: "flex",
    alignItems: "center",
    gap: 6,
    flexShrink: 0,
    marginLeft: "auto",
    fontSize: 12,
    fontWeight: 550,
    color: "var(--accent)",
  },
  actionArrow: { display: { default: null, [PHONE]: "none" }, width: 15 },
  text: { minWidth: 0 },
  feedback: {
    display: "block",
    marginTop: 4,
    fontSize: 12,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
  agenda: { backgroundColor: "var(--agenda)", borderColor: "var(--agenda-line)" },
  event: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 10,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--agenda-line)",
    paddingTop: 13,
    paddingBottom: { default: 13, ":last-child": 0 },
  },
  eventPage: { gap: 13, flex: 1 },
  date: {
    minWidth: 43,
    padding: 5,
    fontSize: 10,
    fontWeight: 650,
    letterSpacing: 0.5,
    textTransform: "uppercase",
    textAlign: "center",
    color: "var(--accent-strong)",
    backgroundColor: "var(--paper)",
    borderRadius: "var(--radius)",
  },
  day: { display: "block", fontSize: 18, letterSpacing: -0.5, color: "var(--ink)" },
  recent: { marginTop: { default: 22, [NARROW]: 0 } },
  edit: { justifyContent: "space-between", fontSize: 13, fontWeight: 500, padding: "12px 0" },
  edited: { whiteSpace: "nowrap", fontSize: 11 },
});

/** The page's social image. A shared item has none and shows its icon. */
function Cover(p: { page?: Pick<PageSummary, "seo"> }) {
  return (
    <Show
      when={p.page?.seo.image}
      fallback={
        <span {...stylex.attrs(styles.cover)}>
          <Icon name={p.page ? "pages" : "shared"} />
        </span>
      }
    >
      {(id) => <img {...stylex.attrs(styles.cover)} alt="" loading="lazy" src={mediaUrl(id())} />}
    </Show>
  );
}

/** One thing in the queue. It opens where the member can do what `action` says. */
function Task(p: {
  page?: Pick<PageSummary, "seo">;
  title: string;
  detail: string;
  feedback?: string;
  action: string;
  onOpen: () => void;
}) {
  return (
    <button
      {...stylex.attrs(styles.plain, styles.row, styles.fullRow, styles.task)}
      onClick={() => p.onOpen()}
    >
      <Cover page={p.page} />
      <span {...stylex.attrs(styles.text)}>
        <strong {...stylex.attrs(styles.strong)}>{p.title}</strong>
        <small {...stylex.attrs(styles.small)}>{p.detail}</small>
        <Show when={p.feedback}>
          <span {...stylex.attrs(styles.feedback)}>“{p.feedback}”</span>
        </Show>
      </span>
      <b {...stylex.attrs(styles.action)}>
        {p.action} <Icon name="arrow" style={styles.actionArrow} />
      </b>
    </button>
  );
}

function Group<T>(p: {
  title: string;
  /** Whether it holds submissions or drafts, which gives its mark a color. */
  mark: "review" | "draft";
  tasks: T[];
  children: (task: T) => JSX.Element;
}) {
  return (
    <Show when={p.tasks.length}>
      <h2 {...stylex.attrs(styles.heading)}>
        <i {...stylex.attrs(styles.mark, styles[p.mark])} />
        {p.title}{" "}
        <small {...stylex.attrs(styles.small, styles.headingSmall)}>{p.tasks.length}</small>
      </h2>
      <div {...stylex.attrs(styles.card)}>
        <For each={p.tasks}>{(task) => p.children(task)}</For>
      </div>
    </Show>
  );
}

const clock = (seconds: number) =>
  new Date(seconds * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

export function WorkQueue(p: {
  data: Bootstrap;
  onChoose: (id: string) => void;
  onChooseItem: (id: string) => void;
  /** Opens the submission with this `reviewKey`. */
  onReview: (key: string) => void;
  onWebhooks: () => void;
  onRefresh: () => Promise<void>;
  onCreate: () => void;
  canCreate: boolean;
}) {
  const log = createRequest(async () =>
    untrack(() => p.data.access.role) === "admin" ? api.webhooks() : undefined,
  );
  const failures = createMemo(
    () => log.value()?.deliveries.filter((d) => d.error && !d.delivered_at) ?? [],
  );
  const queue = createMemo(() => workQueue(p.data));
  const upcoming = () =>
    [
      ...p.data.schedules.map((s) => ({
        page_id: s.page_id,
        at: s.publish_at,
        expiry: false,
        text: s.error || `Publishes ${clock(s.publish_at)} · Rev. ${s.revision}`,
      })),
      ...p.data.expiries.map((e) => ({
        page_id: e.page_id,
        at: e.unpublish_at,
        expiry: true,
        text: `Expires ${clock(e.unpublish_at)}`,
      })),
    ].sort((a, b) => a.at - b.at);
  const page = (id: string) => p.data.pages.find((item) => item.id === id);
  const [filter, setFilter] = createSignal("All");
  const [error, setError] = createSignal("");
  const nothing = () =>
    p.data.access.role === "editor" && !p.data.access.paths.length
      ? "You have no pages yet. Ask an administrator to give you access to some."
      : "Nothing needs you now. Choose a page in the tree or start a new one.";
  const tabs = [
    {
      name: "All",
      count: () =>
        toDo(queue()) + queue().waiting.length + queue().others.length + failures().length,
      empty: nothing,
    },
    { name: "To do", count: () => toDo(queue()), empty: nothing },
    {
      name: "Waiting",
      count: () => queue().waiting.length,
      empty: () => "Nothing is waiting for a reviewer.",
    },
    {
      name: "Other drafts",
      count: () => queue().others.length,
      empty: () => "No drafts by others.",
    },
    {
      name: "Alerts",
      count: () => failures().length,
      empty: () => "No failed webhook deliveries.",
    },
  ];
  /** Reviewers decide on every submission themselves, and only administrators see webhooks. */
  const shownTabs = () =>
    tabs.filter(
      ({ name }) =>
        (name !== "Waiting" || p.data.access.role === "editor") &&
        (name !== "Alerts" || p.data.access.role === "admin"),
    );
  const show = (name: string) => filter() === "All" || filter() === name;
  /** What to say above the list, also when all of it waits for somebody else. */
  const empty = () => {
    if (log.loading() || log.error()) return "";
    const tab = tabs.find((t) => t.name === filter());
    const count = filter() === "All" ? toDo(queue()) + failures().length : tab?.count();
    return count ? "" : tab?.empty();
  };
  const by = (id: string) => (id === p.data.access.id ? "you" : id);
  const submission = (r: AnyReview, action: string) => (
    <Task
      page={"page" in r.content ? r.content.page : undefined}
      title={submitted(r).title}
      detail={`${submitted(r).detail} · Submitted by ${by(r.submitted_by)}`}
      action={action}
      onOpen={() => p.onReview(reviewKey(r))}
    />
  );
  const itemType = (item: Item) =>
    `Shared ${p.data.item_types.find((t) => t.id === item.type_id)?.name.toLowerCase()}`;
  function progress({ draft, review, editedBy }: DraftTask) {
    if (review?.status === "changes_requested")
      return `${by(review.reviewed_by ?? "")} asked for changes`;
    if (review?.status === "submitted")
      return `Changed since ${by(review.submitted_by)} submitted it, so it has to be submitted again`;
    return editedBy && editedBy !== p.data.access.id
      ? `Last edited by ${editedBy}`
      : `Rev. ${draft.revision}`;
  }
  const draftTask = (task: DraftTask) => {
    const { draft, review } = task;
    const about = () => ("slug" in draft ? draft.slug : itemType(draft));
    return (
      <Task
        page={"slug" in draft ? draft : undefined}
        title={"slug" in draft ? draft.title : draft.name}
        detail={`${about()} · ${progress(task)}`}
        feedback={review?.status === "changes_requested" ? review.feedback : undefined}
        action="Edit"
        onOpen={() => ("slug" in draft ? p.onChoose : p.onChooseItem)(draft.id)}
      />
    );
  };
  async function cancel(id: string, expiry: boolean) {
    const title = page(id)?.title;
    if (
      !confirm(
        expiry
          ? `Remove the expiry of ${title}? The page then stays online.`
          : `Cancel scheduled publication of ${title}?`,
      )
    )
      return;
    setError("");
    try {
      await (expiry ? api.removeExpiry(id) : api.cancelSchedule(id));
      await p.onRefresh();
    } catch (e) {
      setError(errorMessage(e));
    }
  }
  return (
    <div>
      {/* A div, because desk.css gives the buttons in a header another size and weight. */}
      <div {...stylex.attrs(styles.head)}>
        <div {...stylex.attrs(styles.headText)}>
          <p {...stylex.attrs(styles.today)}>
            {new Date().toLocaleDateString(undefined, {
              weekday: "long",
              month: "long",
              day: "numeric",
            })}
          </p>
          <h1 {...stylex.attrs(styles.title)}>Work queue</h1>
        </div>
        <button
          {...stylex.attrs(common.button, styles.headButton)}
          aria-label="Refresh queue"
          title="Refresh queue"
          onClick={() => {
            void log.refetch();
            void p.onRefresh();
          }}
        >
          <Icon name="refresh" />
        </button>
        <button
          {...stylex.attrs(common.button, common.primary, styles.headButton, styles.newPage)}
          disabled={!p.canCreate}
          onClick={p.onCreate}
        >
          <Icon name="plus" />
          New page
        </button>
      </div>
      <div {...stylex.attrs(styles.grid)}>
        <main>
          <div {...stylex.attrs(styles.tabs)} role="group" aria-label="Filter tasks">
            <For each={shownTabs()}>
              {(tab) => (
                <button
                  {...stylex.attrs(styles.plain, styles.tab, filter() === tab.name && styles.tabOn)}
                  aria-pressed={filter() === tab.name ? "true" : "false"}
                  onClick={() => setFilter(tab.name)}
                >
                  {tab.name}
                  <span {...stylex.attrs(styles.count, filter() === tab.name && styles.countOn)}>
                    {tab.count()}
                  </span>
                </button>
              )}
            </For>
          </div>
          <Show when={log.error()}>
            <p role="alert">Could not load webhook alerts. Refresh the queue to try again.</p>
          </Show>
          <Show when={empty()}>
            <p {...stylex.attrs(styles.small)}>{empty()}</p>
          </Show>
          <Show when={show("Alerts") && failures().length}>
            <details {...stylex.attrs(styles.failures)}>
              <summary {...stylex.attrs(styles.failuresSummary)}>
                <Icon name="alert" />
                {failures().length === 1
                  ? "1 failed webhook delivery"
                  : `${failures().length} failed webhook deliveries`}
                <span {...stylex.attrs(styles.details)}>Details</span>
              </summary>
              <For each={failures()}>
                {(d) => (
                  <div>
                    <p>
                      <strong {...stylex.attrs(styles.strong)}>{d.payload.paths.join(", ")}</strong>{" "}
                      · {d.payload.event} · {d.error} · Attempts: {d.attempts}
                    </p>
                    <p>
                      {d.next_attempt_at
                        ? `Retry scheduled ${formatTime(d.next_attempt_at)}`
                        : "No more retries scheduled."}
                    </p>
                  </div>
                )}
              </For>
              <button {...stylex.attrs(styles.plain)} onClick={p.onWebhooks}>
                Open delivery log <Icon name="arrow" />
              </button>
            </details>
          </Show>
          <Show when={show("To do")}>
            <Group title="Waiting for your review" mark="review" tasks={queue().review}>
              {(review) => submission(review, "Review")}
            </Group>
            <Group title="Sent back to you" mark="draft" tasks={queue().sentBack}>
              {draftTask}
            </Group>
            <Group title="Your drafts" mark="draft" tasks={queue().drafts}>
              {draftTask}
            </Group>
          </Show>
          <Show when={show("Waiting")}>
            <Group title="Waiting for a reviewer" mark="review" tasks={queue().waiting}>
              {(review) => submission(review, "View")}
            </Group>
          </Show>
          <Show when={show("Other drafts")}>
            <Group title="Other drafts" mark="draft" tasks={queue().others}>
              {draftTask}
            </Group>
          </Show>
        </main>
        <aside {...stylex.attrs(styles.aside)}>
          <section {...stylex.attrs(styles.card, styles.asideCard, styles.agenda)}>
            <h2 {...stylex.attrs(styles.heading, styles.asideHeading)}>
              <Icon name="calendar" />
              Upcoming{" "}
              <small {...stylex.attrs(styles.small, styles.headingSmall, styles.zone)}>
                {timeZone}
              </small>
            </h2>
            <Show when={error()}>
              <p role="alert">{error()}</p>
            </Show>
            <For each={upcoming()} fallback={<p>No scheduled publications or expiries.</p>}>
              {(s) => {
                const date = new Date(s.at * 1000);
                const cancelLabel = s.expiry ? "Remove expiry" : "Cancel publication";
                return (
                  <div {...stylex.attrs(styles.event)}>
                    <button
                      {...stylex.attrs(styles.plain, styles.row, styles.eventPage)}
                      onClick={() => p.onChoose(s.page_id)}
                      title={formatTime(s.at)}
                    >
                      <time {...stylex.attrs(styles.date)}>
                        {date.toLocaleString(undefined, { month: "short" })}
                        <b {...stylex.attrs(styles.day)}>{date.getDate()}</b>
                      </time>
                      <span>
                        <strong {...stylex.attrs(styles.strong)}>{page(s.page_id)?.title}</strong>
                        <small {...stylex.attrs(styles.small)}>{s.text}</small>
                      </span>
                    </button>
                    <Show when={p.data.access.role !== "editor"}>
                      <button
                        {...stylex.attrs(styles.plain, styles.row)}
                        title={cancelLabel}
                        aria-label={`${cancelLabel} of ${page(s.page_id)?.title}`}
                        onClick={() => void cancel(s.page_id, s.expiry)}
                      >
                        ×
                      </button>
                    </Show>
                  </div>
                );
              }}
            </For>
          </section>
          <section {...stylex.attrs(styles.card, styles.asideCard, styles.recent)}>
            <h2 {...stylex.attrs(styles.heading, styles.asideHeading)}>
              <Icon name="clock" />
              Recent edits
            </h2>
            <For each={p.data.edits.slice(0, 5)} fallback={<p>Saved pages will appear here.</p>}>
              {({ page_id: id, edited_at: at }) => (
                <button
                  {...stylex.attrs(styles.plain, styles.row, styles.fullRow, styles.edit)}
                  title={formatTime(at)}
                  onClick={() => p.onChoose(id)}
                >
                  <span>{page(id)?.title}</span>
                  <small {...stylex.attrs(styles.small, styles.edited)}>
                    {new Date(at * 1000).toLocaleString(undefined, {
                      month: "short",
                      day: "numeric",
                      hour: "2-digit",
                      minute: "2-digit",
                    })}
                  </small>
                </button>
              )}
            </For>
          </section>
        </aside>
      </div>
    </div>
  );
}
