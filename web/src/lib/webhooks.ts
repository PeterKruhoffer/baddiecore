import type { WebhookDelivery } from "../types";

/** What became of a webhook. "Delivered" means that the site answered, not that it has rebuilt. */
export function outcome(d: WebhookDelivery) {
  if (d.delivered_at !== null) return "Delivered";
  // The first attempt counts from the moment it starts, before it has failed.
  if (d.error === null) return "Waiting";
  return d.next_attempt_at === null ? "Failed" : "Retrying";
}
