import { createMemo, createSignal, For, onSettled, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Bootstrap } from "../types";
import { api } from "../lib/api";
import { common } from "../common.stylex";
import { allReviews, type AnyReview, reviewNotices, type ReviewNotice } from "../lib/reviews";

const styles = stylex.create({
  // Clear of the sidebar, the page editor's status line and the decision in Reviews.
  region: {
    position: "fixed",
    zIndex: 20,
    bottom: 44,
    left: { default: 254, "@media (max-width: 1050px)": 14 },
    width: "min(360px, calc(100vw - 28px))",
    display: "grid",
    gap: 8,
  },
  notice: {
    backgroundColor: "var(--paper)",
    borderLeftWidth: 4,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--cut)",
    boxShadow: "var(--shadow-dialog)",
    padding: "12px 14px",
    fontSize: 13,
    lineHeight: 1.5,
    overflowWrap: "anywhere",
  },
  actions: { display: "flex", gap: 8, marginTop: 10 },
  button: { padding: "6px 10px" },
});

/** How often to ask whether anything happened. */
const EVERY = 15_000;
/** More than this would cover the work, on a phone most of it. The rest is one line. */
const SHOWN = 1;

/**
 * What is new for this member since the workspace loaded: submissions for a reviewer, decisions
 * for an editor. `reading` is the submission on screen in Reviews.
 */
export function createNotices(
  data: () => Bootstrap | undefined,
  reading: () => string | undefined,
) {
  type State = { data?: Bootstrap; reading?: string; notices: ReviewNotice[] };
  const [state, setState] = createSignal<State>((last) => {
    const [after, now] = [data(), reading()];
    if (!after) return { notices: [] };
    const { data: before, reading: left, notices } = last ?? { notices: [] };
    const news = before && before !== after ? reviewNotices(before, after) : [];
    const all = [...news, ...notices];
    return {
      data: after,
      reading: now,
      notices:
        now === left
          ? all
          : all.filter(
              (n) =>
                n.submission_id !== now &&
                n.submission_id !== left &&
                // Coming to Reviews shows the list of them all.
                !(now && !left && n.review.status === "submitted"),
            ),
    };
  });
  /** Without the submissions that someone has decided on, or replaced, since. */
  const open = createMemo(() => {
    const { data, reading, notices } = state();
    if (!data) return [];
    const status = new Map(allReviews(data).map((r) => [r.submission_id, r.status]));
    return notices.filter(
      (n) => n.submission_id !== reading && status.get(n.submission_id) === n.review.status,
    );
  });
  const dismiss = (gone: ReviewNotice[]) =>
    setState((now) => ({ ...now, notices: now.notices.filter((n) => !gone.includes(n)) }));
  return { open, dismiss };
}

/**
 * Shows the notices while the admin is open. `onChange` loads the reviews again when the server
 * says that something happened.
 */
export function Notices(p: {
  notices: ReturnType<typeof createNotices>;
  onChange: () => Promise<void>;
  /** Opens what the notice is about. Returns false when the editor chose to stay. */
  onOpen: (review: AnyReview) => boolean;
}) {
  const { open, dismiss } = untrack(() => p.notices);
  onSettled(() => {
    let seen: string | undefined;
    let asking = false;
    const ask = async () => {
      if (asking) return;
      asking = true;
      const now = await api.activity();
      const changed = now !== undefined && seen !== undefined && now !== seen;
      // A load that fails is tried again at the next round.
      const loaded =
        !changed ||
        (await p.onChange().then(
          () => true,
          () => false,
        ));
      if (now !== undefined && loaded) seen = now;
      asking = false;
    };
    const returned = () => {
      if (document.visibilityState === "visible") void ask();
    };
    void ask();
    const timer = setInterval(() => void ask(), EVERY);
    document.addEventListener("visibilitychange", returned);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", returned);
    };
  });
  return (
    <div {...stylex.attrs(styles.region)} role="status" aria-label="News about reviews">
      <For each={open().slice(0, SHOWN)}>
        {(notice) => (
          <div {...stylex.attrs(styles.notice)}>
            {notice.text}
            <div {...stylex.attrs(styles.actions)}>
              <button
                {...stylex.attrs(common.button, common.primary, styles.button)}
                onClick={() => {
                  if (untrack(() => p.onOpen(notice.review))) dismiss([notice]);
                }}
              >
                {notice.review.status === "submitted" ? "Review" : "Open"}
              </button>
              <button
                {...stylex.attrs(common.button, styles.button)}
                onClick={() => dismiss([notice])}
              >
                Dismiss
              </button>
            </div>
          </div>
        )}
      </For>
      <Show when={open().length > SHOWN}>
        <div {...stylex.attrs(styles.notice)}>
          {open().length - SHOWN} more about reviews.{" "}
          <button {...stylex.attrs(common.button, styles.button)} onClick={() => dismiss(open())}>
            Dismiss all
          </button>
        </div>
      </Show>
    </div>
  );
}
