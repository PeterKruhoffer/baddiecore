import { createEffect, createMemo, createSignal, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { Page, PreviewLink } from "../types";

const styles = stylex.create({
  hidden: { display: "none" },
  wrap: {
    display: "flex",
    flexDirection: "column",
    backgroundColor: "var(--surface)",
    padding: "0 20px 30px",
    minHeight: { default: null, "@media (max-width: 1050px)": "80vh" },
  },
  tools: {
    height: 48,
    flexShrink: 0,
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 12,
    fontSize: 12,
  },
  unsaved: { color: "var(--muted)" },
  frame: {
    flexGrow: 1,
    width: "100%",
    maxWidth: 1280,
    margin: "0 auto",
    borderWidth: 0,
    backgroundColor: "#fff",
    boxShadow: "0 2px 10px #0f172a0d",
  },
  mobile: { maxWidth: 390 },
});

/** The editing canvas when BADDIE_PREVIEW_URL is set: the app's own preview of the saved
 * draft in a frame. The app's bridge (kit/bridge.js) reports clicked blocks and outlines
 * the selected one. */
export function AppPreview(p: {
  page: Page;
  dirty: boolean;
  selected?: string;
  onSelect: (id: string) => void;
  onPreview: (p: Page) => Promise<PreviewLink>;
  visible: boolean;
}) {
  const [mobile, setMobile] = createSignal(false);
  const [origin, setOrigin] = createSignal<string>();
  const [error, setError] = createSignal("");
  let frame!: HTMLIFrameElement;
  const select = (target: string, block?: string) =>
    frame.contentWindow?.postMessage({ source: "baddiecore", type: "select", block }, target);
  // Each saved revision gets a fresh token, which also reloads the frame with that draft.
  const revision = createMemo(() => p.page.revision);
  createEffect(revision, () => {
    setError("");
    untrack(() => p.onPreview(p.page)).then(
      (link) => {
        if (!link.url) return setError("The CMS has no BADDIE_PREVIEW_URL anymore. Reload.");
        setOrigin(new URL(link.url).origin);
        frame.src = link.url;
      },
      (e) => setError(e instanceof Error ? e.message : "Could not open your app's preview"),
    );
  });
  createEffect(
    () => origin(),
    (target) => {
      if (!target) return;
      const listen = (event: MessageEvent) => {
        const data = event.data;
        if (event.origin !== target || event.source !== frame.contentWindow) return;
        if (data?.source !== "baddiecore") return;
        if (data.type === "ready")
          select(
            target,
            untrack(() => p.selected),
          );
        const known = untrack(() => p.page.blocks.some((b) => b.id === data.block));
        if (data.type === "select" && known) p.onSelect(data.block);
      };
      window.addEventListener("message", listen);
      return () => window.removeEventListener("message", listen);
    },
  );
  createEffect(
    () => ({ target: origin(), block: p.selected }),
    ({ target, block }) => {
      if (target) select(target, block);
    },
  );
  return (
    <main {...stylex.attrs(styles.wrap, !p.visible && styles.hidden)}>
      <div {...stylex.attrs(styles.tools)}>
        <span>
          Your app{" "}
          <Show when={p.dirty}>
            <span {...stylex.attrs(styles.unsaved)}>· Save to see your changes here</span>
          </Show>
        </span>
        <div>
          <button
            {...stylex.attrs(common.button, !mobile() && common.selected)}
            aria-pressed={!mobile() ? "true" : "false"}
            onClick={() => setMobile(false)}
          >
            Desktop
          </button>
          <button
            {...stylex.attrs(common.button, mobile() && common.selected)}
            aria-pressed={mobile() ? "true" : "false"}
            onClick={() => setMobile(true)}
          >
            Mobile
          </button>
        </div>
      </div>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Page editor: app preview" />
      </Show>
      <iframe
        ref={(element) => {
          frame = element;
        }}
        {...stylex.attrs(styles.frame, mobile() && styles.mobile)}
        title="Your app's preview of this draft"
        sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
      />
    </main>
  );
}
