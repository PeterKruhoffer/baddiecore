import { Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Bootstrap } from "../types";
import { common } from "../common.stylex";
import { type AnyReview, publishAt } from "../lib/reviews";
import { Key } from "./Key";
import { Consequence } from "./ReviewAbout";

const styles = stylex.create({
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

/** The form that approves a submission or asks for changes, or why this member cannot decide. */
export function Decision(p: {
  review: AnyReview;
  data: Bootstrap;
  /** Why this member cannot decide, if there is something to tell. */
  undecided: string;
  canDecide: boolean;
  feedback: string;
  busy: boolean;
  onFeedback: (text: string) => void;
  onDecide: (approve: boolean) => void;
  feedbackRef: (element: HTMLTextAreaElement) => void;
  approveRef: (element: HTMLButtonElement) => void;
}) {
  return (
    <>
      <Show when={p.undecided}>
        <p {...stylex.attrs(styles.decision, styles.undecided)}>{p.undecided}</p>
      </Show>
      <Show when={p.canDecide}>
        <form
          {...stylex.attrs(styles.decision)}
          onSubmit={(e) => {
            e.preventDefault();
            const approve = (e.submitter as HTMLButtonElement)?.value !== "changes";
            p.onDecide(approve);
          }}
        >
          <Consequence review={p.review} data={p.data} />
          <textarea
            ref={(element) => p.feedbackRef(element)}
            aria-label="Feedback"
            placeholder="Feedback. Needed when you ask for changes."
            {...stylex.attrs(common.control, common.textarea, styles.feedback)}
            value={p.feedback}
            disabled={p.busy}
            onInput={(e) => p.onFeedback(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") e.currentTarget.blur();
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) p.onDecide(false);
            }}
          />
          <div {...stylex.attrs(styles.actions)}>
            <button
              {...stylex.attrs(common.button)}
              value="changes"
              disabled={p.busy || !p.feedback.trim()}
              title="Ctrl+Enter or ⌘+Enter in the feedback"
            >
              Request changes
              <Key name="R" />
            </button>
            <button
              ref={(element) => p.approveRef(element)}
              {...stylex.attrs(common.button, common.primary, styles.grow)}
              value="approve"
              disabled={p.busy}
              title="A, then Enter"
            >
              {(publishAt(p.review) ?? 0) > Date.now() / 1000
                ? "Approve and schedule"
                : "Approve and publish"}
              <Key name="A" />
            </button>
          </div>
        </form>
      </Show>
    </>
  );
}
