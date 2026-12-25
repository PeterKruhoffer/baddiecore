import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type { Bootstrap, Item, PageSummary } from "../types";
import { api, mediaUrl } from "../lib/api";
import { createRequest } from "../lib/resource";
import { formatTime, timeZone } from "../lib/time";
import { type DraftTask, toDo, workQueue } from "../lib/queue";
import { type AnyReview, reviewKey, submitted } from "../lib/reviews";
import { Icon } from "./Icon";

const styles = stylex.create({
  action: { flexShrink: 0 },
  text: { minWidth: 0 },
  feedback: {
    display: "block",
    marginTop: 4,
    fontSize: 12,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
});

/** The page's social image. A shared item has none and shows its icon. */
function Cover(p: { page?: Pick<PageSummary, "seo"> }) {
  return (
    <Show
      when={p.page?.seo.image}
      fallback={
        <span class="cover">
          <Icon name={p.page ? "pages" : "shared"} />
        </span>
      }
    >
      {(id) => <img class="cover" alt="" loading="lazy" src={mediaUrl(id())} />}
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
    <button class="task" onClick={() => p.onOpen()}>
      <Cover page={p.page} />
      <span {...stylex.attrs(styles.text)}>
        <strong>{p.title}</strong>
        <small>{p.detail}</small>
        <Show when={p.feedback}>
          <span {...stylex.attrs(styles.feedback)}>“{p.feedback}”</span>
        </Show>
      </span>
      <b {...stylex.attrs(styles.action)}>
        {p.action} <Icon name="arrow" />
      </b>
    </button>
  );
}

function Group<T>(p: {
  title: string;
  /** The color of its mark: `review` for submissions and `gold` for drafts. */
  mark: "review" | "gold";
  tasks: T[];
  children: (task: T) => JSX.Element;
}) {
  return (
    <Show when={p.tasks.length}>
      <h2>
        <i class={p.mark} />
        {p.title} <small>{p.tasks.length}</small>
      </h2>
      <div class="task-list">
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
      setError(e instanceof Error ? e.message : "Could not change the schedule");
    }
  }
  return (
    <div class="work">
      <header class="work-head">
        <div>
          <p>
            {new Date().toLocaleDateString(undefined, {
              weekday: "long",
              month: "long",
              day: "numeric",
            })}
          </p>
          <h1>Work queue</h1>
        </div>
        <button
          class="refresh"
          aria-label="Refresh queue"
          title="Refresh queue"
          onClick={() => {
            void log.refetch();
            void p.onRefresh();
          }}
        >
          <Icon name="refresh" />
        </button>
        <button class="new-page" disabled={!p.canCreate} onClick={p.onCreate}>
          <Icon name="plus" />
          New page
        </button>
      </header>
      <div class="work-grid">
        <main>
          <div class="task-tabs" role="group" aria-label="Filter tasks">
            <For each={shownTabs()}>
              {(tab) => (
                <button
                  aria-pressed={filter() === tab.name ? "true" : "false"}
                  onClick={() => setFilter(tab.name)}
                >
                  {tab.name}
                  <span>{tab.count()}</span>
                </button>
              )}
            </For>
          </div>
          <Show when={log.error()}>
            <p role="alert">Could not load webhook alerts. Refresh the queue to try again.</p>
          </Show>
          <Show when={empty()}>
            <p class="empty">{empty()}</p>
          </Show>
          <Show when={show("Alerts") && failures().length}>
            <details class="delivery">
              <summary>
                <Icon name="alert" />
                {failures().length === 1
                  ? "1 failed webhook delivery"
                  : `${failures().length} failed webhook deliveries`}
                <span>Details</span>
              </summary>
              <For each={failures()}>
                {(d) => (
                  <div>
                    <p>
                      <strong>{d.payload.paths.join(", ")}</strong> · {d.payload.event} · {d.error}{" "}
                      · Attempts: {d.attempts}
                    </p>
                    <p>
                      {d.next_attempt_at
                        ? `Retry scheduled ${formatTime(d.next_attempt_at)}`
                        : "No more retries scheduled."}
                    </p>
                  </div>
                )}
              </For>
              <button onClick={p.onWebhooks}>
                Open delivery log <Icon name="arrow" />
              </button>
            </details>
          </Show>
          <Show when={show("To do")}>
            <Group title="Waiting for your review" mark="review" tasks={queue().review}>
              {(review) => submission(review, "Review")}
            </Group>
            <Group title="Sent back to you" mark="gold" tasks={queue().sentBack}>
              {draftTask}
            </Group>
            <Group title="Your drafts" mark="gold" tasks={queue().drafts}>
              {draftTask}
            </Group>
          </Show>
          <Show when={show("Waiting")}>
            <Group title="Waiting for a reviewer" mark="review" tasks={queue().waiting}>
              {(review) => submission(review, "View")}
            </Group>
          </Show>
          <Show when={show("Other drafts")}>
            <Group title="Other drafts" mark="gold" tasks={queue().others}>
              {draftTask}
            </Group>
          </Show>
        </main>
        <aside>
          <section class="agenda">
            <h2>
              <Icon name="calendar" />
              Upcoming <small>{timeZone}</small>
            </h2>
            <Show when={error()}>
              <p role="alert">{error()}</p>
            </Show>
            <For each={upcoming()} fallback={<p>No scheduled publications or expiries.</p>}>
              {(s) => {
                const date = new Date(s.at * 1000);
                const cancelLabel = s.expiry ? "Remove expiry" : "Cancel publication";
                return (
                  <div class="event">
                    <button onClick={() => p.onChoose(s.page_id)} title={formatTime(s.at)}>
                      <time>
                        {date.toLocaleString(undefined, { month: "short" })}
                        <b>{date.getDate()}</b>
                      </time>
                      <span>
                        <strong>{page(s.page_id)?.title}</strong>
                        <small>{s.text}</small>
                      </span>
                    </button>
                    <Show when={p.data.access.role !== "editor"}>
                      <button
                        class="cancel"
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
          <section class="recent">
            <h2>
              <Icon name="clock" />
              Recent edits
            </h2>
            <For each={p.data.edits.slice(0, 5)} fallback={<p>Saved pages will appear here.</p>}>
              {({ page_id: id, edited_at: at }) => (
                <button title={formatTime(at)} onClick={() => p.onChoose(id)}>
                  <span>{page(id)?.title}</span>
                  <small>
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
