import { Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Expiry, Page, ReviewSummary, Schedule } from "../types";
import { common } from "../common.stylex";
import { reviewLabel } from "../lib/reviews";
import { formatTime, timeZone } from "../lib/time";

/** What is under way for a page: its review, its scheduled publication and its expiry. */
export function PageStrips(p: {
  page: Page;
  dirty: boolean;
  busy: boolean;
  review?: ReviewSummary;
  schedule?: Schedule;
  expiry?: Expiry;
  isAdmin: boolean;
  /** Whether the member may cancel a schedule and remove an expiry. */
  canCancel: boolean;
  onChangeTime: () => void;
  onCancelSchedule: () => void;
  onChangeExpiry: () => void;
  onRemoveExpiry: () => void;
}) {
  const changedSince = (schedule: Schedule) => p.dirty || schedule.revision !== p.page.revision;
  return (
    <>
      <Show when={p.review}>
        {(review) => (
          <div class="review-strip" data-status={review().status} role="status">
            <strong>{reviewLabel(review())}</strong>
            <span>Submitted revision {review().content.page.revision}</span>
            <Show when={review().publish_at}>
              {(at) => <span>Requested publish time: {formatTime(at())}</span>}
            </Show>
            <Show when={p.dirty || review().content.page.revision !== p.page.revision}>
              <span>Draft changed. Save your changes, then submit again for review.</span>
            </Show>
            <Show when={review().feedback}>
              <p>{review().feedback}</p>
            </Show>
          </div>
        )}
      </Show>
      <Show when={p.schedule}>
        {(schedule) => (
          <div
            class="review-strip"
            data-status={schedule().error || changedSince(schedule()) ? "failed" : undefined}
            role="status"
          >
            <strong>
              {schedule().error ? "Scheduled publication failed" : "Scheduled to publish"}
            </strong>
            <span>
              Revision {schedule().revision} goes live {formatTime(schedule().publish_at)}
              {schedule().unpublish_at
                ? ` and expires ${formatTime(schedule().unpublish_at!)}`
                : ""}
              .
            </span>
            {/* One of the two always shows, so the page does not move down with the first edit. */}
            <span>
              {schedule().error
                ? `${schedule().error} Schedule again or publish when it is resolved.`
                : changedSince(schedule())
                  ? "Later changes are not included until you schedule again."
                  : "Changes from now on are not included."}
            </span>
            <Show when={p.isAdmin}>
              <button {...stylex.attrs(common.button)} disabled={p.busy} onClick={p.onChangeTime}>
                Change time
              </button>
            </Show>
            <Show when={p.canCancel}>
              <button
                {...stylex.attrs(common.button)}
                disabled={p.busy}
                onClick={p.onCancelSchedule}
              >
                {schedule().error ? "Dismiss" : "Cancel schedule"}
              </button>
            </Show>
          </div>
        )}
      </Show>
      <Show when={p.expiry}>
        {(expiry) => (
          <div class="review-strip" role="status">
            <strong>Expires {formatTime(expiry().unpublish_at)}</strong>
            <span>The page goes offline by itself then. Time zone: {timeZone}.</span>
            <button {...stylex.attrs(common.button)} disabled={p.busy} onClick={p.onChangeExpiry}>
              Change expiry
            </button>
            <Show when={p.canCancel}>
              <button {...stylex.attrs(common.button)} disabled={p.busy} onClick={p.onRemoveExpiry}>
                Remove expiry
              </button>
            </Show>
          </div>
        )}
      </Show>
    </>
  );
}
