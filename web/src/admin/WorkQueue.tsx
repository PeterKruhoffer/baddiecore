import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import type { Bootstrap, Page } from "../types";
import { api, mediaUrl } from "../lib/api";
import { createRequest } from "../lib/resource";
import { formatTime, timeZone } from "../lib/time";
import { type AnyReview, ReviewOverview, submitted } from "./ReviewOverview";
import { Icon } from "./Icon";

/** The page's social image. A shared item has none and shows its icon. */
function Cover(p: { page?: Page }) {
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

export function WorkQueue(p: {
  data: Bootstrap;
  onChoose: (id: string) => void;
  onChooseItem: (id: string) => void;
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
  const pageReviews = createMemo(() => p.data.reviews.filter((r) => r.status === "submitted"));
  const itemReviews = createMemo(() => p.data.item_reviews.filter((r) => r.status === "submitted"));
  const waiting = createMemo((): AnyReview[] => [...pageReviews(), ...itemReviews()]);
  const scheduled = () => [...p.data.schedules].sort((a, b) => a.publish_at - b.publish_at);
  const page = (id: string) => p.data.pages.find((item) => item.id === id);
  const drafts = createMemo(() => {
    const submitted = new Map(pageReviews().map((r) => [r.id, r.content.page.revision]));
    const planned = new Map(p.data.schedules.map((s) => [s.page_id, s.revision]));
    return p.data.pages.filter(
      (item) =>
        item.revision !== item.published_revision &&
        submitted.get(item.id) !== item.revision &&
        planned.get(item.id) !== item.revision,
    );
  });
  const itemDrafts = createMemo(() => {
    const submitted = new Map(itemReviews().map((r) => [r.id, r.content.item.revision]));
    return p.data.items.filter(
      (item) =>
        item.revision !== item.published_revision && submitted.get(item.id) !== item.revision,
    );
  });
  const draftCount = () => drafts().length + itemDrafts().length;
  const [filter, setFilter] = createSignal("All tasks");
  const [review, setReview] = createSignal<AnyReview>();
  const [error, setError] = createSignal("");
  let dialog!: HTMLDialogElement;
  const total = () => draftCount() + waiting().length + failures().length;
  const tabs = [
    { name: "All tasks", count: total },
    { name: "Reviews", count: () => waiting().length },
    { name: "Drafts", count: draftCount },
    { name: "Alerts", count: () => failures().length },
  ];
  const show = (name: string) => filter() === "All tasks" || filter() === name;
  async function cancel(id: string) {
    if (!confirm(`Cancel scheduled publication of ${page(id)?.title}?`)) return;
    setError("");
    try {
      await api.cancelSchedule(id);
      await p.onRefresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not cancel publication");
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
            <For each={tabs.filter((t) => t.name !== "Alerts" || p.data.access.role === "admin")}>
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
          <Show
            when={
              tabs.find((t) => t.name === filter())?.count() === 0 && !log.loading() && !log.error()
            }
          >
            <p class="empty">No tasks here. Choose a page in the tree or start a new one.</p>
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
          <Show when={show("Reviews") && waiting().length}>
            <h2>
              <i class="review" />
              Waiting for review <small>{waiting().length}</small>
            </h2>
            <div class="task-list">
              <For each={waiting()}>
                {(r) => (
                  <button
                    class="task"
                    onClick={() => {
                      setReview(r);
                      dialog.showModal();
                    }}
                  >
                    <Cover page={"page" in r.content ? r.content.page : undefined} />
                    <span>
                      <strong>{submitted(r).title}</strong>
                      <small>
                        {submitted(r).detail} · {r.submitted_by}
                      </small>
                    </span>
                    <b>
                      Review <Icon name="arrow" />
                    </b>
                  </button>
                )}
              </For>
            </div>
          </Show>
          <Show when={show("Drafts") && draftCount()}>
            <h2>
              <i class="gold" />
              Drafts in progress <small>{draftCount()}</small>
            </h2>
            <div class="task-list">
              <For each={drafts()}>
                {(item) => (
                  <button class="task" onClick={() => p.onChoose(item.id)}>
                    <Cover page={item} />
                    <span>
                      <strong>{item.title}</strong>
                      <small>
                        {item.slug} ·{" "}
                        {p.data.reviews.some(
                          (r) => r.id === item.id && r.status === "changes_requested",
                        )
                          ? "Changes requested"
                          : `Rev. ${item.revision}`}
                      </small>
                    </span>
                    <b>
                      Edit <Icon name="arrow" />
                    </b>
                  </button>
                )}
              </For>
              <For each={itemDrafts()}>
                {(item) => (
                  <button class="task" onClick={() => p.onChooseItem(item.id)}>
                    <Cover />
                    <span>
                      <strong>{item.name}</strong>
                      <small>
                        Shared{" "}
                        {p.data.item_types.find((t) => t.id === item.type_id)?.name.toLowerCase()} ·{" "}
                        {p.data.item_reviews.some(
                          (r) => r.id === item.id && r.status === "changes_requested",
                        )
                          ? "Changes requested"
                          : `Rev. ${item.revision}`}
                      </small>
                    </span>
                    <b>
                      Edit <Icon name="arrow" />
                    </b>
                  </button>
                )}
              </For>
            </div>
          </Show>
        </main>
        <aside>
          <section class="agenda">
            <h2>
              <Icon name="calendar" />
              Upcoming publications <small>{timeZone}</small>
            </h2>
            <Show when={error()}>
              <p role="alert">{error()}</p>
            </Show>
            <For each={scheduled()} fallback={<p>No upcoming publications.</p>}>
              {(s) => {
                const date = new Date(s.publish_at * 1000);
                return (
                  <div class="event">
                    <button onClick={() => p.onChoose(s.page_id)} title={formatTime(s.publish_at)}>
                      <time>
                        {date.toLocaleString(undefined, { month: "short" })}
                        <b>{date.getDate()}</b>
                      </time>
                      <span>
                        <strong>{page(s.page_id)?.title}</strong>
                        <small>
                          {s.error ||
                            `${date.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })} · Rev. ${s.revision}`}
                        </small>
                      </span>
                    </button>
                    <Show when={p.data.access.role !== "editor"}>
                      <button
                        class="cancel"
                        title="Cancel publication"
                        aria-label={`Cancel publication of ${page(s.page_id)?.title}`}
                        onClick={() => void cancel(s.page_id)}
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
            <For each={p.data.recent_edits} fallback={<p>Saved pages will appear here.</p>}>
              {([id, at]) => (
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
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        class="inspect"
        aria-label="Review submission"
        onClose={() => setReview(undefined)}
      >
        <button class="close" onClick={() => dialog.close()}>
          Close ×
        </button>
        <Show when={review()}>
          {(r) => (
            <ReviewOverview
              single
              reviews={[r()]}
              pages={p.data.pages}
              items={p.data.items}
              role={p.data.access.role}
              onOpen={p.onChoose}
              onOpenItem={p.onChooseItem}
              onRefresh={async () => {
                dialog.close();
                await p.onRefresh();
              }}
            />
          )}
        </Show>
      </dialog>
    </div>
  );
}
