import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { ErrorAlert } from "./ErrorAlert";
import { pageFields } from "../lib/fields";
import type { Block, ComponentDef, Page, PreviewLink } from "../types";

const styles = stylex.create({
  hidden: { display: "none" },
  wrap: {
    display: "grid",
    gridTemplateRows: "auto minmax(0, 1fr)",
    justifyItems: "center",
    backgroundColor: "var(--surface)",
    overflow: "hidden",
    minHeight: { default: null, "@media (max-width: 1050px)": "80vh" },
  },
  frame: {
    gridRow: 2,
    gridColumn: 1,
    maxWidth: "100%",
    height: "100%",
    borderWidth: 0,
    backgroundColor: "#fff",
    boxShadow: "0 2px 10px #0f172a0d",
  },
  loading: { visibility: "hidden" },
});

/** What an editor can do to a block with the tools on the page. */
export type PageAction = { block?: string; field?: string } & {
  action: "up" | "down" | "add" | "remove" | "settings" | "image" | "undo" | "redo";
};
const actions: string[] = ["up", "down", "add", "remove", "settings", "image", "undo", "redo"];
const isAction = (data: { action?: unknown }): data is PageAction =>
  typeof data.action === "string" && actions.includes(data.action);

type Frame = { revision: number; url: string };

/**
 * The page itself as the editing canvas, when BADDIE_PREVIEW_URL is set: the app's own
 * preview of the saved draft in a frame. The app's bridge (kit/bridge.js) lets editors
 * type and use tools on the page and reports what they did.
 *
 * Each saved revision renders in a second, hidden frame that takes over once it is ready,
 * so the page changes without a flash. It waits while someone types or drags on the page.
 */
export function AppPreview(p: {
  page: Page;
  dirty: boolean;
  components: ComponentDef[];
  selected?: string;
  onSelect: (id?: string) => void;
  onEdit: (block: string, field: string, value: string) => void;
  onAction: (action: PageAction) => void;
  /** A block was dropped before or after another one. */
  onMove: (block: string, target: string, after: boolean) => void;
  /** The regions a block may be dropped in. */
  regionsFor: (block: Block) => string[];
  onPreview: (p: Page) => Promise<PreviewLink>;
  visible: boolean;
}) {
  /** The shown frame, then the one that is loading, if any. */
  const [frames, setFrames] = createSignal<Frame[]>([]);
  const [working, setWorking] = createSignal(false);
  const [error, setError] = createSignal("");
  const elements = new Map<Frame, HTMLIFrameElement>();
  let wanted = 0;
  let scroll = 0;
  /** The block order on the shown page. */
  let order: string | undefined;

  const post = (frame: Frame, message: object) =>
    elements
      .get(frame)
      ?.contentWindow?.postMessage({ source: "baddiecore", ...message }, new URL(frame.url).origin);
  const editableFields = (id: string) => {
    const block = p.page.blocks.find((b) => b.id === id);
    const definition = p.components.find((c) => c.id === block?.component_id);
    return block && definition ? pageFields(definition.fields, block.fields) : {};
  };
  function describePage() {
    const shown = p.page.blocks.filter((b) => !b.hidden);
    const before = order;
    order = shown.map((b) => b.id).join();
    return {
      type: "page",
      selected: p.selected,
      scroll,
      // A block that was just added or moved may have landed outside the view.
      reveal: before !== undefined && before !== order,
      blocks: shown.map((block) => {
        const region = shown.filter((b) => b.region === block.region);
        return {
          id: block.id,
          name: p.components.find((c) => c.id === block.component_id)?.name ?? block.component_id,
          region: block.region,
          regions: p.regionsFor(block),
          up: region[0] !== block,
          down: region.at(-1) !== block,
          fields: editableFields(block.id),
        };
      }),
    };
  }
  /** Shows the frame that finished loading and drops the one before it. */
  const show = (frame: Frame) => {
    if (untrack(frames).at(-1) === frame) setFrames([frame]);
  };

  createEffect(
    () => ({ revision: p.page.revision, ready: !p.dirty && !working() }),
    ({ revision, ready }) => {
      const shown = untrack(frames)[0];
      if (!ready) {
        wanted++;
        if (shown) setFrames([shown]);
        return;
      }
      if (untrack(frames).at(-1)?.revision === revision) return;
      const request = ++wanted;
      setError("");
      untrack(() => p.onPreview(p.page)).then(
        (link) => {
          if (request !== wanted) return;
          if (!link.url) return setError("The CMS has no BADDIE_PREVIEW_URL anymore. Reload.");
          setFrames([...untrack(frames).slice(0, 1), { revision, url: link.url }]);
        },
        (e) => setError(e instanceof Error ? e.message : "Could not open your app's preview"),
      );
    },
  );
  createEffect(
    () => true,
    () => {
      const listen = (event: MessageEvent) => {
        const data = event.data;
        const frame = untrack(frames).find((f) => elements.get(f)?.contentWindow === event.source);
        if (!frame || event.origin !== new URL(frame.url).origin) return;
        if (data?.source !== "baddiecore") return;
        if (data.type === "ready") {
          post(frame, untrack(describePage));
          show(frame);
        }
        if (frame !== untrack(frames)[0]) return;
        const has = (id: unknown) => untrack(() => p.page.blocks.some((b) => b.id === id));
        const known = has(data.block);
        if (data.type === "scroll" && typeof data.y === "number") scroll = data.y;
        if (data.type === "editing") setWorking(data.on === true);
        if (data.type === "select" && (known || data.block === undefined)) p.onSelect(data.block);
        if (data.type === "edit" && known && typeof data.value === "string")
          // An app can only change the fields it was told about.
          if (untrack(() => Object.hasOwn(editableFields(data.block), data.field)))
            p.onEdit(data.block, data.field, data.value);
        if (data.type === "move" && known && has(data.target))
          p.onMove(data.block, data.target, data.after === true);
        if (data.type === "act" && isAction(data) && (known || data.block === undefined))
          p.onAction(data);
      };
      window.addEventListener("message", listen);
      return () => window.removeEventListener("message", listen);
    },
  );
  createEffect(
    () => p.selected,
    (block) => {
      const shown = untrack(frames)[0];
      if (shown) post(shown, { type: "select", block });
    },
  );
  return (
    <main aria-label="Page" {...stylex.attrs(styles.wrap, !p.visible && styles.hidden)}>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Page editor: app preview" />
      </Show>
      <For each={frames()}>
        {(frame) => {
          const loading = () => frames()[0] !== frame;
          return (
            <iframe
              ref={(element) => {
                elements.set(frame, element);
              }}
              {...stylex.attrs(styles.frame, loading() && styles.loading)}
              style={{ width: "var(--preview-width)" }}
              title={loading() ? "Loading the changed page" : "Your app's preview of this draft"}
              inert={loading()}
              src={frame.url}
              sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
              // A page without a working bridge never reports that it is ready.
              onLoad={() => setTimeout(() => show(frame), 2000)}
            />
          );
        }}
      </For>
    </main>
  );
}
