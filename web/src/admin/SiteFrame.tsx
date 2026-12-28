// oxlint-disable-next-line no-restricted-imports -- tells the site in the iframe what to mark and where to scroll
import { createEffect, createSignal, flush, onCleanup, onSettled, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { errorMessage } from "../lib/resource";
import type { PreviewLink } from "../types";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";

const styles = stylex.create({
  wrap: {
    gridArea: "1 / 1",
    display: "grid",
    gridTemplateRows: "auto minmax(0, 1fr)",
    justifyItems: "center",
    minWidth: 0,
    minHeight: 0,
  },
  behind: { visibility: "hidden" },
  frame: {
    gridArea: "2 / 1",
    maxWidth: "100%",
    height: "100%",
    borderWidth: 0,
    backgroundColor: "var(--site-paper)",
  },
  loading: { gridArea: "2 / 1", placeSelf: "center", color: "var(--muted)" },
  note: { gridArea: "1 / 1", margin: 12 },
});

/** How long a loaded page may take to start the bridge before it shows as it is. */
const PATIENCE = 4000;

/** What the reviewer does that the page has to follow. */
export type FrameCommand = { show: Marked } | { turn: number };
/** A component or shared item on the page. */
export type Marked = { component: string } | { item: string };

/**
 * One version of a page as the connected site renders it, to read and not to edit. The
 * site's bridge (kit/bridge.js) marks what changed and passes the keys pressed on it on.
 * It keeps loading while `shown` is false, so the next submission is ready before it is opened.
 */
export function SiteFrame(p: {
  load: () => Promise<PreviewLink>;
  title: string;
  shown: boolean;
  /** What to mark on the page. */
  changed: Marked[];
  /** What to scroll to once the page is there. */
  start?: Marked;
  /** Each new object is carried out once, if this frame is shown. */
  command?: FrameCommand;
  onKey: (key: string) => void;
  /** Where else to read the content, for when the site does not connect. */
  hint?: string;
}) {
  const [url, setUrl] = createSignal<string>();
  const [error, setError] = createSignal("");
  const [state, setState] = createSignal<"loading" | "ready" | "unconnected">("loading");
  /** The site's kit is from before reviews: it marks nothing, but can still scroll to a component. */
  const [oldKit, setOldKit] = createSignal(false);
  let frame: HTMLIFrameElement | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(timer));

  function post(message: object) {
    const to = untrack(url);
    if (to)
      frame?.contentWindow?.postMessage({ source: "baddiecore", ...message }, new URL(to).origin);
  }
  const mark = (changed: Marked[]) =>
    post({
      type: "review",
      changed: changed.flatMap((at) => ("component" in at ? [at.component] : [])),
      items: changed.flatMap((at) => ("item" in at ? [at.item] : [])),
    });
  function show(at: Marked) {
    if (!untrack(oldKit)) post({ type: "show", ...at });
    else if ("component" in at) post({ type: "select", component: at.component });
  }
  untrack(() => p.load()).then(
    (link) => (link.url ? setUrl(link.url) : setError("The CMS has no BADDIE_PREVIEW_URL.")),
    (e) => setError(errorMessage(e)),
  );
  onSettled(() => {
    const listen = ({ data, origin, source }: MessageEvent) => {
      const from = untrack(url);
      if (!from || source !== frame?.contentWindow || origin !== new URL(from).origin) return;
      if (data?.source !== "baddiecore") return;
      if (data.type === "ready") {
        clearTimeout(timer);
        setState("ready");
        setOldKit(data.reviews !== true);
        flush();
        mark(untrack(() => p.changed));
        // What the reviewer asked for while the page loaded comes first.
        const asked = untrack(() => (p.shown ? p.command : undefined));
        const start = asked && "show" in asked ? asked.show : untrack(() => p.start);
        if (start) show(start);
      }
      if (data.type === "key" && typeof data.key === "string") p.onKey(data.key);
    };
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  });
  createEffect(
    () => ({ changed: p.changed, ready: state() === "ready" }),
    ({ changed, ready }) => {
      if (ready) mark(changed);
    },
  );
  createEffect(
    () => p.command,
    (command) => {
      if (!command || !untrack(() => p.shown)) return;
      if ("show" in command) show(command.show);
      else post({ type: "turn", pages: command.turn });
    },
  );
  return (
    <div {...stylex.attrs(styles.wrap, !p.shown && styles.behind)} inert={!p.shown}>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Site preview" />
      </Show>
      <Show when={state() === "unconnected"}>
        <p {...stylex.attrs(common.notice, styles.note)} role="status">
          Your site did not connect to the CMS, so it may be missing below. {p.hint}
        </p>
      </Show>
      <Show when={oldKit() && p.changed.length}>
        <p {...stylex.attrs(common.notice, styles.note)} role="status">
          Changes are listed beside the page but not marked on it, because the site runs an older
          Baddiecore kit.
        </p>
      </Show>
      <Show when={url()}>
        {(src) => (
          <iframe
            ref={(element) => {
              frame = element;
            }}
            {...stylex.attrs(styles.frame, state() === "loading" && styles.behind)}
            style={{ width: "var(--preview-width)" }}
            title={p.title}
            src={src()}
            sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
            onLoad={() => {
              clearTimeout(timer);
              timer = setTimeout(() => {
                if (state() === "loading") setState("unconnected");
              }, PATIENCE);
            }}
          />
        )}
      </Show>
      <Show when={state() === "loading" && !error()}>
        <p {...stylex.attrs(styles.loading)} role="status">
          Loading the page…
        </p>
      </Show>
    </div>
  );
}
