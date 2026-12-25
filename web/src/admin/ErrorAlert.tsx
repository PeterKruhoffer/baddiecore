import { createSignal } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { copyText } from "../lib/clipboard";
import { diagnosticsReport } from "../lib/diagnostics";

const styles = stylex.create({
  box: { display: "flex", alignItems: "flex-start", gap: 12 },
  // An error can name every page that is in the way. Half a line at the end shows that it goes on.
  message: { flex: 1, margin: 0, maxHeight: "8.5lh", overflowY: "auto", overflowWrap: "anywhere" },
  copy: { flexShrink: 0, padding: "3px 8px", fontSize: 12, backgroundColor: "transparent" },
});

/**
 * An error message with a button that copies a diagnostics report for a developer or agent.
 * `screen` names what the editor was doing, such as "Page editor: publish dialog".
 */
export function ErrorAlert(p: { message: string; screen: string; style?: stylex.StyleXStyles }) {
  const [state, setState] = createSignal<"idle" | "copied" | "failed">("idle");
  async function copy() {
    setState((await copyText(diagnosticsReport(p.message, p.screen))) ? "copied" : "failed");
    setTimeout(() => setState("idle"), 2500);
  }
  return (
    <div {...stylex.attrs(common.error, styles.box, p.style)}>
      <p {...stylex.attrs(styles.message)} role="alert">
        {p.message}
      </p>
      <button
        {...stylex.attrs(common.button, styles.copy)}
        type="button"
        title="Copy error details for a developer or agent. Contains no passwords or content."
        onClick={() => void copy()}
      >
        {state() === "copied"
          ? "Copied"
          : state() === "failed"
            ? "Copy failed"
            : "Copy diagnostics"}
      </button>
    </div>
  );
}
