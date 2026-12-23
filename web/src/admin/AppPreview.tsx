import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { ErrorAlert } from "./ErrorAlert";
import { itemPageFields, pageFields } from "../lib/fields";
import { componentsIn, placeKey, placesFor, without, type Place } from "../lib/components";
import type { ComponentType, Item, ItemType, Page, PreviewLink } from "../types";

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

/** What an editor can do to a component or shared item with the tools on the page. */
export type PageAction = {
  component?: string;
  item?: string;
  /** The key of the empty region to add to. */
  region?: string;
  field?: string;
} & {
  action: "up" | "down" | "add" | "remove" | "settings" | "image" | "file" | "undo" | "redo";
};
const actions: string[] = [
  "up",
  "down",
  "add",
  "remove",
  "settings",
  "image",
  "file",
  "undo",
  "redo",
];
const isAction = (data: { action?: unknown }): data is PageAction =>
  typeof data.action === "string" && actions.includes(data.action);

type Frame = { version: string; url: string };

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
  /** Shared items with their unsaved edits. */
  items: Item[];
  itemTypes: ItemType[];
  /** Goes up when a shared item is saved, so the page shows it. */
  itemSaves: number;
  dirty: boolean;
  componentTypes: ComponentType[];
  selected?: string;
  onSelect: (id?: string) => void;
  onEdit: (component: string, field: string, value: string) => void;
  onEditItem: (item: string, field: string, value: string) => void;
  onAction: (action: PageAction) => void;
  /** A component was dropped before or after another one, or in the empty region with a key. */
  onMove: (component: string, to: { target: string; after: boolean } | { region: string }) => void;
  /** Every region on the page. */
  places: Place[];
  onPreview: (p: Page) => Promise<PreviewLink>;
  visible: boolean;
}) {
  /** The shown frame, then the one that is loading, if any. */
  const [frames, setFrames] = createSignal<Frame[]>([]);
  const [working, setWorking] = createSignal(false);
  const [error, setError] = createSignal("");
  const elements = new Map<Frame, HTMLIFrameElement>();
  /** The shared items the shown page says it shows. An app can only change these. */
  let shownItems: string[] = [];
  /** The shared item clicked last, so it stays selected when the page loads again. */
  let selectedItem: string | undefined;
  let wanted = 0;
  let scroll = 0;
  /** The component order on the shown page. */
  let order: string | undefined;

  const post = (frame: Frame, message: object) =>
    elements
      .get(frame)
      ?.contentWindow?.postMessage({ source: "baddiecore", ...message }, new URL(frame.url).origin);
  const editableFields = (id: string) => {
    const component = p.page.components.find((b) => b.id === id);
    const definition = p.componentTypes.find((c) => c.id === component?.type_id);
    return component && definition ? pageFields(definition.fields, component.fields) : {};
  };
  const itemFields = (id: string) => {
    const item = p.items.find((item) => item.id === id);
    const type = p.itemTypes.find((type) => type.id === item?.type_id);
    return item && type ? itemPageFields(item, type) : {};
  };
  function describeItems(ids: string[]) {
    return p.items
      .filter((item) => ids.includes(item.id))
      .map((item) => ({
        id: item.id,
        name: item.name,
        type: p.itemTypes.find((type) => type.id === item.type_id)?.name ?? "Shared item",
        live: item.published_revision !== null,
        fields: itemFields(item.id),
      }));
  }
  function describePage(items: string[]) {
    const shown = without(p.page.components, (b) => b.hidden === true);
    const before = order;
    order = shown.map((b) => b.id).join();
    return {
      type: "page",
      selected: p.selected,
      item: selectedItem,
      scroll,
      // A component that was just added or moved may have landed outside the view.
      reveal: before !== undefined && before !== order,
      items: describeItems(items),
      regions: p.places.map(({ key, parent, region, label }) => ({
        key,
        parent,
        name: region.name,
        label,
        empty:
          region.allowed_component_types.length > 0 &&
          !componentsIn(shown, region.name, parent).length,
      })),
      components: shown.map((component) => {
        const region = componentsIn(shown, component.region, component.parent);
        return {
          id: component.id,
          name: p.componentTypes.find((c) => c.id === component.type_id)?.name ?? component.type_id,
          parent: component.parent,
          region: placeKey(component),
          regions: placesFor(component, p.page.components, p.places).map(({ key }) => key),
          up: region[0] !== component,
          down: region.at(-1) !== component,
          fields: editableFields(component.id),
        };
      }),
    };
  }
  /** Shows the frame that finished loading and drops the one before it. */
  const show = (frame: Frame) => {
    if (untrack(frames).at(-1) === frame) setFrames([frame]);
  };

  createEffect(
    () => ({ version: `${p.page.revision}/${p.itemSaves}`, ready: !p.dirty && !working() }),
    ({ version, ready }) => {
      const shown = untrack(frames)[0];
      if (!ready) {
        wanted++;
        if (shown) setFrames([shown]);
        return;
      }
      if (untrack(frames).at(-1)?.version === version) return;
      const request = ++wanted;
      setError("");
      untrack(() => p.onPreview(p.page)).then(
        (link) => {
          if (request !== wanted) return;
          if (!link.url) return setError("The CMS has no BADDIE_PREVIEW_URL anymore. Reload.");
          setFrames([...untrack(frames).slice(0, 1), { version, url: link.url }]);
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
          // An app with an older bridge names no items.
          const named: unknown[] = Array.isArray(data.items) ? data.items : [];
          shownItems = named.filter((id) => typeof id === "string");
          post(
            frame,
            untrack(() => describePage(shownItems)),
          );
          show(frame);
        }
        if (frame !== untrack(frames)[0]) return;
        const has = (id: unknown) => untrack(() => p.page.components.some((b) => b.id === id));
        const known = has(data.component);
        if (data.type === "scroll" && typeof data.y === "number") scroll = data.y;
        if (data.type === "editing") setWorking(data.on === true);
        if (data.type === "select" && (known || data.component === undefined)) {
          selectedItem = shownItems.includes(data.item) ? data.item : undefined;
          p.onSelect(data.component);
        }
        if (data.type === "edit" && known && typeof data.value === "string")
          // An app can only change the fields it was told about.
          if (untrack(() => Object.hasOwn(editableFields(data.component), data.field)))
            p.onEdit(data.component, data.field, data.value);
        const place = untrack(() => p.places.some(({ key }) => key === data.region));
        if (data.type === "move" && known && has(data.target))
          p.onMove(data.component, { target: data.target, after: data.after === true });
        else if (data.type === "move" && known && place)
          p.onMove(data.component, { region: data.region });
        const knownItem =
          shownItems.includes(data.item) && untrack(() => p.items.some((i) => i.id === data.item));
        if (data.type === "edit" && knownItem && typeof data.value === "string")
          if (untrack(() => Object.hasOwn(itemFields(data.item), data.field)))
            p.onEditItem(data.item, data.field, data.value);
        if (data.type === "act" && isAction(data))
          if (data.item === undefined ? known || data.component === undefined : knownItem)
            if (data.region === undefined || place) p.onAction(data);
      };
      window.addEventListener("message", listen);
      return () => window.removeEventListener("message", listen);
    },
  );
  createEffect(
    () => p.selected,
    (component) => {
      const shown = untrack(frames)[0];
      if (shown) post(shown, { type: "select", component });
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
