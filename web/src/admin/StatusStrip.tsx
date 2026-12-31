import { Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";

const styles = stylex.create({
  strip: {
    display: "flex",
    alignItems: "center",
    flexWrap: "wrap",
    gap: "6px 14px",
    flexShrink: 0,
    maxHeight: "24vh",
    overflow: "auto",
    padding: "12px 22px",
    fontSize: 13,
    overflowWrap: "anywhere",
    backgroundColor: "var(--wash)",
  },
  warning: { backgroundColor: "var(--warn-wash)", color: "var(--warn-ink)" },
  feedback: { margin: 0, width: "100%", whiteSpace: "pre-wrap" },
});

/** A bar above an editor or a setting that says what is under way, such as a review or a schedule. */
export function StatusStrip(p: {
  /** Whether someone has to do something about it. */
  warning?: boolean;
  /** What a reviewer wrote. It gets lines of its own. */
  feedback?: string;
  children: JSX.Element;
}) {
  return (
    <div {...stylex.attrs(styles.strip, p.warning && styles.warning)} role="status">
      {p.children}
      <Show when={p.feedback}>
        <p {...stylex.attrs(styles.feedback)}>{p.feedback}</p>
      </Show>
    </div>
  );
}
