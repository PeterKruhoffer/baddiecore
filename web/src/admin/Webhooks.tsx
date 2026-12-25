import { createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { createRequest } from "../lib/resource";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { WebhookDelivery } from "../types";

const styles = stylex.create({
  header: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
    marginBottom: 24,
  },
  url: { fontFamily: "monospace", overflowWrap: "anywhere" },
  list: {
    margin: 0,
    padding: 0,
    listStyleType: "none",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius-lg)",
    backgroundColor: "var(--paper)",
  },
  row: {
    display: "grid",
    gridTemplateColumns: {
      default: "170px minmax(0, 1fr) minmax(0, 1.3fr)",
      "@media (max-width: 720px)": "1fr",
    },
    gap: 12,
    padding: "18px 20px",
    lineHeight: 1.5,
    alignItems: "center",
    overflowWrap: "anywhere",
    fontSize: 13,
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  event: { fontWeight: 600 },
  paths: {
    display: "block",
    color: "var(--muted)",
    fontFamily: "monospace",
    fontSize: 12,
    overflowWrap: "anywhere",
  },
  failed: {
    color: "var(--error-ink)",
    backgroundColor: "var(--error-wash)",
    borderRadius: "var(--radius)",
    padding: "8px 12px",
  },
});

function outcome(d: WebhookDelivery) {
  if (d.delivered_at !== null) return "Delivered";
  if (!d.attempts) return "Waiting";
  return d.next_attempt_at === null ? "Failed" : "Retrying";
}

function status(d: WebhookDelivery) {
  if (d.delivered_at !== null) return `Delivered ${formatTime(d.delivered_at)}`;
  if (d.attempts === 0) return "Waiting to send";
  const tries = `${d.attempts} attempt${d.attempts === 1 ? "" : "s"}`;
  if (d.next_attempt_at === null) return `Failed after ${tries}: ${d.error}. Not retried.`;
  return `${d.error} after ${tries}. Retrying ${formatTime(d.next_attempt_at)}.`;
}

/** The latest publication webhooks the server sent, for administrators. */
export function Webhooks() {
  const log = createRequest(api.webhooks);
  const [result, setResult] = createSignal("");
  const [event, setEvent] = createSignal("");
  return (
    <section {...stylex.attrs(common.screen)}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>System</p>
          <h1 {...stylex.attrs(common.heading)}>Webhooks</h1>
          <p {...stylex.attrs(common.muted)}>
            Your site hears what goes live and offline, so it can refresh those pages. A chat such
            as Microsoft Teams can hear about submissions and decisions.
          </p>
        </div>
        <button
          {...stylex.attrs(common.button)}
          disabled={log.loading()}
          onClick={() => void log.refetch()}
        >
          Refresh
        </button>
      </header>
      <Show when={log.error()}>
        {(error) => (
          <ErrorAlert
            message={error() instanceof Error ? (error() as Error).message : "Request failed"}
            screen="Webhooks"
          />
        )}
      </Show>
      <Show when={log.value()}>
        {(value) => (
          <Show
            when={value().url || value().review_url}
            fallback={
              <p {...stylex.attrs(common.notice)}>
                Webhooks are off. To turn them on, set BADDIE_WEBHOOK_URL and BADDIE_WEBHOOK_SECRET
                on the server for your site, and BADDIE_REVIEW_WEBHOOK_URL for reviews.
              </p>
            }
          >
            <>
              <Show when={value().url}>
                {(url) => (
                  <p {...stylex.attrs(common.notice)}>
                    Sending what goes live to <code {...stylex.attrs(styles.url)}>{url()}</code>
                  </p>
                )}
              </Show>
              <Show when={value().review_url}>
                {(url) => (
                  <p {...stylex.attrs(common.notice)}>
                    Sending reviews to <code {...stylex.attrs(styles.url)}>{url()}</code>
                  </p>
                )}
              </Show>
              <h2>Recent deliveries</h2>
              <Show
                when={value().deliveries.length}
                fallback={<p {...stylex.attrs(common.muted)}>Nothing has been sent yet.</p>}
              >
                <div class="collection-tools">
                  <select
                    aria-label="Outcome"
                    {...stylex.attrs(common.control)}
                    onChange={(e) => setResult(e.currentTarget.value)}
                  >
                    <option value="">All outcomes</option>
                    <For each={["Delivered", "Waiting", "Retrying", "Failed"]}>
                      {(s) => <option>{s}</option>}
                    </For>
                  </select>
                  <select
                    aria-label="Event type"
                    {...stylex.attrs(common.control)}
                    onChange={(e) => setEvent(e.currentTarget.value)}
                  >
                    <option value="">All events</option>
                    <For
                      each={[
                        ...new Set([...value().deliveries.map((d) => d.payload.event), event()]),
                      ]
                        .filter(Boolean)
                        .sort()}
                    >
                      {(s) => <option>{s}</option>}
                    </For>
                  </select>
                </div>
                <ul {...stylex.attrs(styles.list)} aria-label="Recent deliveries">
                  <For
                    each={value().deliveries.filter(
                      (d) =>
                        (!result() || outcome(d) === result()) &&
                        (!event() || d.payload.event === event()),
                    )}
                    fallback={<li {...stylex.attrs(styles.row)}>No matching deliveries.</li>}
                  >
                    {(d) => (
                      <li {...stylex.attrs(styles.row)}>
                        <span {...stylex.attrs(common.muted)}>
                          {formatTime(d.payload.occurred_at)}
                        </span>
                        <span>
                          <span {...stylex.attrs(styles.event)}>{d.payload.event}</span>{" "}
                          <span {...stylex.attrs(styles.paths)}>
                            {(d.payload.text ?? d.payload.paths.join(", ")) || d.payload.item_id}
                          </span>
                        </span>
                        <span {...stylex.attrs(d.error !== null && styles.failed)}>
                          {status(d)}
                        </span>
                      </li>
                    )}
                  </For>
                </ul>
              </Show>
            </>
          </Show>
        )}
      </Show>
    </section>
  );
}
