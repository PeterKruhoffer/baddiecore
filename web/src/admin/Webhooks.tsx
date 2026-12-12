import { For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { createRequest } from "../lib/resource";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { WebhookDelivery } from "../types";

const styles = stylex.create({
  page: {
    padding: { default: "28px 32px", "@media (max-width: 720px)": "25px 16px" },
    maxWidth: 1200,
    margin: "auto",
  },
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
    borderColor: "#dce2ea",
    borderRadius: 4,
    backgroundColor: "#fff",
  },
  row: {
    display: "grid",
    gridTemplateColumns: {
      default: "170px minmax(0, 1fr) minmax(0, 1.3fr)",
      "@media (max-width: 720px)": "1fr",
    },
    gap: 12,
    padding: "12px 18px",
    fontSize: 13,
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "#dce2ea",
  },
  event: { fontWeight: 600 },
  paths: { fontFamily: "monospace", fontSize: 12, overflowWrap: "anywhere" },
  failed: { color: "#92352f" },
});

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
  return (
    <section {...stylex.attrs(styles.page)}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>System</p>
          <h1 {...stylex.attrs(common.heading)}>Webhooks</h1>
          <p {...stylex.attrs(common.muted)}>
            Publishing, unpublishing and scheduled publication notify your app so it can refresh the
            changed pages.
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
            when={value().url}
            fallback={
              <p {...stylex.attrs(common.notice)}>
                Webhooks are off. Set BADDIE_WEBHOOK_URL and BADDIE_WEBHOOK_SECRET on the server to
                turn them on.
              </p>
            }
          >
            {(url) => (
              <>
                <p>
                  Sending to <code {...stylex.attrs(styles.url)}>{url()}</code>
                </p>
                <Show
                  when={value().deliveries.length}
                  fallback={<p {...stylex.attrs(common.muted)}>Nothing has been sent yet.</p>}
                >
                  <ul {...stylex.attrs(styles.list)} aria-label="Recent deliveries">
                    <For each={value().deliveries}>
                      {(d) => (
                        <li {...stylex.attrs(styles.row)}>
                          <span {...stylex.attrs(common.muted)}>
                            {formatTime(d.payload.occurred_at)}
                          </span>
                          <span>
                            <span {...stylex.attrs(styles.event)}>{d.payload.event}</span>{" "}
                            <span {...stylex.attrs(styles.paths)}>
                              {d.payload.paths.join(", ")}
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
            )}
          </Show>
        )}
      </Show>
    </section>
  );
}
