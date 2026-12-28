// oxlint-disable-next-line no-restricted-imports -- loads each saved revision in an iframe and tells the site in it what is selected
import { createEffect, createSignal, For, onSettled, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { errorMessage } from "../lib/resource";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { Link } from "./LinkForm";
import { itemPageFields, ownPageFields, pageFields, type PageField } from "../lib/fields";
import { hasTable } from "../lib/richtext";
import { componentsIn, hasRoom, placeKey, placesFor, without, type Place } from "../lib/components";
import { previewProblem, type PreviewProblem } from "../lib/previewProblem";
import type {
  ComponentType,
  Item,
  ItemType,
  Page,
  PreviewCheck,
  PreviewLink,
  Template,
} from "../types";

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
    backgroundColor: "var(--site-paper)",
    boxShadow: "var(--shadow-page)",
  },
  loading: { visibility: "hidden" },
  opening: { gridRow: 2, gridColumn: 1, padding: 24 },
  problem: { width: "min(760px, 100%)", padding: 24 },
  missing: { justifySelf: "stretch", margin: 0, fontSize: 13 },
  advice: { fontSize: 13, lineHeight: 1.6, overflowWrap: "anywhere", margin: "14px 0" },
  choices: { display: "flex", flexWrap: "wrap", gap: 8 },
  choice: { fontSize: 13, textDecoration: "none" },
});
/** How long a page may take to load, and then to connect, before the editor says what is wrong. */
const loadTime = 15_000;
const connectTime = 2000;

/** What an editor can do to a component or shared item with the tools on the page. */
export type PageAction = {
  component?: string;
  item?: string;
  /** Set for a field of the page itself. */
  page?: boolean;
  /** The key of the empty region to add to. */
  region?: string;
  field?: string;
  /** The link to change, for `link`. */
  link?: Link;
  /** The two parts of a rich-text value, for `split`. */
  halves?: [string, string];
} & {
  action:
    | "up"
    | "down"
    | "add"
    | "remove"
    | "settings"
    | "image"
    | "file"
    | "link"
    | "split"
    | "undo"
    | "redo";
};
const actions: string[] = [
  "up",
  "down",
  "add",
  "remove",
  "settings",
  "image",
  "file",
  "link",
  "split",
  "undo",
  "redo",
];
const isAction = (data: { action?: unknown }): data is PageAction =>
  typeof data.action === "string" && actions.includes(data.action);

/** A link as the app reports it, if it is one. */
function linkOf(data: unknown): Link | undefined {
  const { href, page, new_tab } = (data ?? {}) as Record<string, unknown>;
  if (typeof href !== "string") return;
  return { href, page: typeof page === "string" ? page : null, new_tab: new_tab === true };
}

const halvesOf = (data: unknown): [string, string] | undefined =>
  Array.isArray(data) && typeof data[0] === "string" && typeof data[1] === "string"
    ? [data[0], data[1]]
    : undefined;

type Frame = { version: string; url: string };
type Problem = Pick<PreviewProblem, "what" | "advice"> & {
  url?: string;
  /** Whether the canvas still shows the page as it was before. */
  stale?: boolean;
};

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
  template?: Template;
  selected?: string;
  onSelect: (id?: string) => void;
  onEdit: (component: string, field: string, value: string) => void;
  onEditPage: (field: string, value: string) => void;
  onEditItem: (item: string, field: string, value: string) => void;
  onAction: (action: PageAction) => void;
  /** A component was dropped before or after another one, or in the empty region with a key. */
  onMove: (component: string, to: { target: string; after: boolean } | { region: string }) => void;
  /** Every region on the page. */
  places: Place[];
  onPreview: (p: Page) => Promise<PreviewLink>;
  /** Finds out why the preview does not show. */
  onCheck: (p: Page) => Promise<PreviewCheck>;
  /** Edits the page as a form instead. */
  onForm: () => void;
  /** Gives a function that answers the app's question about a link. */
  onLinkAnswer: (answer: (link?: Link | null) => void) => void;
  visible: boolean;
}) {
  /** The frame on the canvas, if any, then the one that is loading, if any. */
  const [frames, setFrames] = createSignal<Frame[]>([]);
  const [shown, setShown] = createSignal<Frame>();
  const [working, setWorking] = createSignal(false);
  const [problem, setProblem] = createSignal<Problem>();
  /** Goes up when the editor asks to load the page again. */
  const [attempt, setAttempt] = createSignal(0);
  const elements = new Map<Frame, HTMLIFrameElement>();
  /** The frames whose bridge has reported that it runs. */
  const connected = new WeakSet<Frame>();
  /** The shared items the shown page says it shows. An app can only change these. */
  let shownItems: string[] = [];
  /** Whether the shown page's kit knows tables. An older one leaves them out. */
  let knowsTables = false;
  /** Whether the shown page has a text with a table that its kit leaves out. */
  const [missingTable, setMissingTable] = createSignal(false);
  /** The shared item clicked last, so it stays selected when the page loads again. */
  let selectedItem: string | undefined;
  /** The page's own field clicked last, for the same reason. */
  let selectedField: string | undefined;
  let wanted = 0;
  let scroll = 0;
  /** The component order on the shown page. */
  let order: string | undefined;

  const post = (frame: Frame, message: object) =>
    elements
      .get(frame)
      ?.contentWindow?.postMessage({ source: "baddiecore", ...message }, new URL(frame.url).origin);
  const giveKeyboard = (frame: Frame) => {
    elements.get(frame)?.focus();
    post(frame, { type: "focus" });
  };
  untrack(() => p.onLinkAnswer)((link) => {
    for (const frame of onCanvas()) {
      elements.get(frame)?.focus();
      post(frame, { type: "link", link });
    }
  });
  /** `fields` without texts that the page's kit would empty when someone edits them there. */
  const editable = (fields: Record<string, PageField>) =>
    knowsTables
      ? fields
      : Object.fromEntries(Object.entries(fields).filter(([, field]) => !losesTable(field)));
  const losesTable = (field: PageField) => field.kind === "richtext" && hasTable(field.value);
  const editableFields = (id: string) => editable(allFields(id));
  const allFields = (id: string) => {
    const component = p.page.components.find((b) => b.id === id);
    const definition = p.componentTypes.find((c) => c.id === component?.type_id);
    return component && definition ? pageFields(definition.fields, component.fields) : {};
  };
  const itemFields = (id: string) => {
    const item = p.items.find((item) => item.id === id);
    const type = p.itemTypes.find((type) => type.id === item?.type_id);
    return item && type ? itemPageFields(item, type) : {};
  };
  const ownFields = () => ownPageFields(p.page, p.template);
  function describeItems(ids: string[]) {
    return p.items
      .filter((item) => ids.includes(item.id))
      .map((item) => ({
        id: item.id,
        name: item.name,
        type: p.itemTypes.find((type) => type.id === item.type_id)?.name ?? "Shared item",
        live: item.published_revision !== null,
        fields: editable(itemFields(item.id)),
      }));
  }
  function describePage(items: string[]) {
    const shown = without(p.page.components, (b) => b.hidden === true);
    const before = order;
    order = shown.map((b) => b.id).join();
    const texts = [ownFields(), ...shown.map((b) => allFields(b.id)), ...items.map(itemFields)];
    setMissingTable(!knowsTables && texts.some((fields) => Object.values(fields).some(losesTable)));
    return {
      type: "page",
      selected: p.selected,
      item: selectedItem,
      scroll,
      // A component that was just added or moved may have landed outside the view.
      asksLinks: true,
      reveal: before !== undefined && before !== order,
      items: describeItems(items),
      page: { fields: editable(ownFields()), selected: selectedField },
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
          split: hasRoom(component, p.page.components, p.places),
          fields: editableFields(component.id),
        };
      }),
    };
  }
  const onCanvas = () => {
    const frame = untrack(shown);
    return frame ? [frame] : [];
  };
  /** Shows the frame that finished loading and drops the one before it. */
  const show = (frame: Frame) => {
    if (untrack(frames).at(-1) !== frame) return;
    setShown(frame);
    setFrames([frame]);
  };
  /** Finds out why a frame did not connect. The last page that did stays on the canvas. */
  async function diagnose(frame: Frame) {
    const waiting = () =>
      !connected.has(frame) &&
      untrack(frames).at(-1) === frame &&
      elements.get(frame)?.isConnected === true;
    if (!waiting()) return;
    const url = new URL(frame.url);
    let found: PreviewProblem;
    try {
      const check = await untrack(() => p.onCheck(p.page));
      // An answer the browser may not read still shows that the site is there.
      const reachable =
        check.error !== null &&
        (await fetch(url, { mode: "no-cors", signal: AbortSignal.timeout(5000) }).then(
          () => true,
          () => false,
        ));
      found = previewProblem(check, url, new URL(location.origin), reachable);
    } catch (e) {
      const advice = `The CMS could not check why: ${errorMessage(e)}`;
      found = { what: "Your site's page did not open.", advice, visible: false };
    }
    if (!waiting()) return;
    if (found.visible) show(frame);
    else setFrames(onCanvas());
    const stale = !found.visible && onCanvas().length > 0;
    setProblem({ what: found.what, advice: found.advice, url: frame.url, stale });
  }

  createEffect(
    () => ({
      version: `${p.page.revision}/${p.itemSaves}/${attempt()}`,
      ready: !p.dirty && !working(),
    }),
    ({ version, ready }) => {
      if (!ready) {
        wanted++;
        setFrames(onCanvas());
        return;
      }
      if (untrack(frames).at(-1)?.version === version) return;
      const request = ++wanted;
      untrack(() => p.onPreview(p.page)).then(
        (link) => {
          if (request !== wanted) return;
          if (!link.url)
            return setProblem({
              what: "The CMS is no longer connected to a site.",
              advice:
                "BADDIE_PREVIEW_URL is not set on the CMS. Reload to use the built-in preview.",
            });
          const frame = { version, url: link.url };
          setFrames([...onCanvas(), frame]);
          setTimeout(() => void diagnose(frame), loadTime);
        },
        (e) =>
          setProblem({
            what: "The CMS could not open a preview of this page.",
            advice: errorMessage(e),
          }),
      );
    },
  );
  onSettled(() => {
    const listen = (event: MessageEvent) => {
      const data = event.data;
      const frame = untrack(frames).find((f) => elements.get(f)?.contentWindow === event.source);
      if (!frame || event.origin !== new URL(frame.url).origin) return;
      if (data?.source !== "baddiecore") return;
      if (data.type === "ready") {
        connected.add(frame);
        setProblem();
        // An app with an older bridge names no items.
        const named: unknown[] = Array.isArray(data.items) ? data.items : [];
        shownItems = named.filter((id) => typeof id === "string");
        knowsTables = data.tables === true;
        const before = untrack(shown);
        const focus = !!before && document.activeElement === elements.get(before);
        post(
          frame,
          untrack(() => describePage(shownItems)),
        );
        show(frame);
        // The page before had the keyboard. This one can take it when it is no longer inert.
        if (focus) requestAnimationFrame(() => giveKeyboard(frame));
      }
      if (frame !== untrack(shown)) return;
      const has = (id: unknown) => untrack(() => p.page.components.some((b) => b.id === id));
      const known = has(data.component);
      if (data.type === "scroll" && typeof data.y === "number") scroll = data.y;
      if (data.type === "editing") setWorking(data.on === true);
      if (data.type === "select" && (known || data.component === undefined)) {
        selectedItem = shownItems.includes(data.item) ? data.item : undefined;
        selectedField =
          data.page === true && typeof data.field === "string" ? data.field : undefined;
        p.onSelect(data.component);
      }
      if (data.type === "edit" && known && typeof data.value === "string")
        // An app can only change the fields it was told about.
        if (untrack(() => Object.hasOwn(editableFields(data.component), data.field)))
          p.onEdit(data.component, data.field, data.value);
      if (data.type === "edit" && data.page === true && typeof data.value === "string")
        if (untrack(() => Object.hasOwn(editable(ownFields()), data.field)))
          p.onEditPage(data.field, data.value);
      const place = untrack(() => p.places.some(({ key }) => key === data.region));
      if (data.type === "move" && known && has(data.target))
        p.onMove(data.component, { target: data.target, after: data.after === true });
      else if (data.type === "move" && known && place)
        p.onMove(data.component, { region: data.region });
      const knownItem =
        shownItems.includes(data.item) && untrack(() => p.items.some((i) => i.id === data.item));
      if (data.type === "edit" && knownItem && typeof data.value === "string")
        if (untrack(() => Object.hasOwn(editable(itemFields(data.item)), data.field)))
          p.onEditItem(data.item, data.field, data.value);
      if (data.type === "act" && isAction(data))
        if (data.item === undefined ? known || data.component === undefined : knownItem)
          if (data.region === undefined || place)
            p.onAction({ ...data, link: linkOf(data.link), halves: halvesOf(data.halves) });
    };
    // A dialog gives the focus back to what had it when it closes. For a page of another site,
    // the browser forgets which component that was, or gives it to nothing at all.
    const closed = () => {
      const frame = untrack(shown);
      const active = document.activeElement;
      if (!frame || !untrack(() => p.visible)) return;
      if (active === document.body || active === elements.get(frame)) giveKeyboard(frame);
    };
    window.addEventListener("message", listen);
    document.addEventListener("close", closed, true);
    return () => {
      window.removeEventListener("message", listen);
      document.removeEventListener("close", closed, true);
    };
  });
  createEffect(
    () => p.selected,
    (component) => {
      if (component) selectedField = undefined;
      for (const frame of onCanvas()) post(frame, { type: "select", component });
    },
  );
  return (
    <main aria-label="Page" {...stylex.attrs(styles.wrap, !p.visible && styles.hidden)}>
      <Show when={problem()}>
        {(found) => (
          <section {...stylex.attrs(styles.problem)} aria-label="Preview problem">
            <ErrorAlert message={found().what} screen="Page editor: app preview" />
            <p {...stylex.attrs(styles.advice)}>
              {found().advice}
              <Show when={found().stale}>
                {" "}
                Below is the page from before your last change, which is saved.
              </Show>
            </p>
            <div {...stylex.attrs(styles.choices)}>
              <button
                {...stylex.attrs(common.button, common.primary, styles.choice)}
                onClick={() => setAttempt(attempt() + 1)}
              >
                Try again
              </button>
              <Show when={found().url}>
                {(url) => (
                  <a
                    {...stylex.attrs(common.button, styles.choice)}
                    href={url()}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Open in a new tab ↗
                  </a>
                )}
              </Show>
              <button {...stylex.attrs(common.button, styles.choice)} onClick={() => p.onForm()}>
                Edit as a form
              </button>
            </div>
          </section>
        )}
      </Show>
      <Show when={missingTable() && !problem()}>
        <p {...stylex.attrs(common.notice, common.warning, styles.missing)} role="status">
          <b>Your site leaves out the table on this page.</b> It runs an older version of the kit.
          Until a developer updates it, visitors do not see the table, and you change the text
          around it under <b>Form</b>.
        </p>
      </Show>
      <Show when={!shown() && !problem()}>
        <p {...stylex.attrs(common.muted, styles.opening)} role="status">
          Opening your site…
        </p>
      </Show>
      <For each={frames()}>
        {(frame) => {
          const loading = () => shown() !== frame;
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
              allow="focus-without-user-activation"
              sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
              onLoad={() => setTimeout(() => void diagnose(frame), connectTime)}
            />
          );
        }}
      </For>
    </main>
  );
}
