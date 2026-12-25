import { createEffect, createSignal, onCleanup, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { formatClock, formatTime } from "../lib/time";
import { outcome } from "../lib/webhooks";
import type { PageDelivery } from "../types";

const styles = stylex.create({
  line: {
    fontSize: 12,
    color: "var(--muted)",
    flex: "0 1 auto",
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
});

/**
 * Follows the webhook about a page's latest live change until the site has answered it.
 * `load` runs at once when the page was live before, and again after each `changed`.
 */
export function createSiteDelivery(load: () => Promise<PageDelivery>, wasLive: boolean) {
  const [latest, setLatest] = createSignal<PageDelivery>();
  /** Whether this editor changed the live page. Older good news is not worth a line. */
  const [fresh, setFresh] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let run = 0;
  async function follow() {
    clearTimeout(timer);
    const current = ++run;
    // Only a status is lost when this fails; publishing itself reports its own errors.
    const value = await load().catch(() => undefined);
    if (current !== run || !value) return;
    setLatest(value);
    if (value.delivery && value.delivery.next_attempt_at !== null)
      timer = setTimeout(
        () => void follow(),
        outcome(value.delivery) === "Waiting" ? 1000 : 10_000,
      );
  }
  createEffect(
    () => true,
    () => {
      if (wasLive) untrack(() => void follow());
    },
  );
  onCleanup(() => {
    run++;
    clearTimeout(timer);
  });
  return {
    latest,
    fresh,
    changed() {
      setFresh(true);
      setLatest();
      void follow();
    },
  };
}
type SiteDelivery = ReturnType<typeof createSiteDelivery>;

/** One line about a change on its way to the connected site. The CMS cannot see the site rebuild. */
export function SiteDeliveryLine(p: { site: SiteDelivery; connected: boolean }) {
  const text = () => {
    const latest = p.site.latest();
    if (!latest) return;
    const { enabled, delivery } = latest;
    if (!enabled)
      return p.connected && p.site.fresh()
        ? "Your site shows the change when it next reads the CMS."
        : undefined;
    if (!delivery) return;
    if (outcome(delivery) === "Waiting") return "On its way: telling your site…";
    if (delivery.delivered_at !== null && p.site.fresh())
      return `On its way: your site was told at ${formatClock(delivery.delivered_at)} and may still be rebuilding.`;
  };
  return (
    <Show when={text()}>
      {(line) => (
        <span
          {...stylex.attrs(styles.line)}
          role="status"
          title={`${line()} The CMS tells your site what changed. It cannot see when the site has rebuilt.`}
        >
          {line()}
        </span>
      )}
    </Show>
  );
}

/** Says that the site has not heard about a change, for as long as that is so. */
export function SiteDeliveryProblem(p: { site: SiteDelivery; onWebhooks?: () => void }) {
  const failing = () => {
    const delivery = p.site.latest()?.delivery;
    return delivery && ["Retrying", "Failed"].includes(outcome(delivery)) ? delivery : undefined;
  };
  return (
    <Show when={failing()}>
      {(delivery) => (
        <div class="review-strip" data-status="failed" role="status">
          <strong>Your site does not know about the latest change yet.</strong>
          <span>
            The webhook failed: {delivery().error}.{" "}
            {delivery().next_attempt_at === null
              ? "The CMS has stopped trying. Publish again to send a new one."
              : `The CMS tries again ${formatTime(delivery().next_attempt_at!)}.`}
          </span>
          <Show when={p.onWebhooks}>
            <button {...stylex.attrs(common.button)} onClick={() => p.onWebhooks!()}>
              Open webhooks
            </button>
          </Show>
        </div>
      )}
    </Show>
  );
}
