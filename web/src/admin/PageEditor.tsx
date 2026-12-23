import { createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type {
  Component,
  ComponentType,
  FieldKind,
  FieldValue,
  Item,
  Media,
  MediaId,
  Page,
  Region,
  Review,
  PreviewLink,
  Schedule,
  Expiry,
  Template,
} from "../types";
import { formatTime, localInputSeconds, localInputValue, timeZone } from "../lib/time";
import { chosenSeconds, daysAhead, WhenField } from "./WhenField";
import { PagePreview } from "./PagePreview";
import { PreviewWidths } from "./PreviewWidths";
import { AppPreview, type PageAction } from "./AppPreview";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { joinPath, pageParentPaths, parentPath, pathSegment } from "./pageTree";
import { FieldInput } from "./FieldInput";
import { NotLiveNotice, type SharedContent } from "./ItemField";
import { fieldIssues, itemIssues, type FieldIssue } from "./fieldIssues";
import { ApiError } from "../lib/api";
import { MediaField, MediaPicker } from "./MediaLibrary";
import {
  emptyFields,
  itemPageFields,
  pageFields,
  pageItems,
  setField,
  setItemField,
  starterFields,
} from "../lib/fields";
import { PageHistory } from "./PageHistory";
const styles = stylex.create({
  editor: {
    height: { default: "100%", "@media (max-width: 1050px)": "auto" },
    minHeight: "100%",
    display: "flex",
    flexDirection: "column",
  },
  head: {
    minHeight: 83,
    backgroundColor: "var(--paper)",
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
    display: "flex",
    justifyContent: "space-between",
    alignItems: "center",
    padding: "12px 20px",
    flexWrap: { default: null, "@media (max-width: 1050px)": "wrap" },
    gap: { default: null, "@media (max-width: 720px)": 10 },
  },
  bareInput: {
    borderWidth: 0,
    backgroundColor: "transparent",
    padding: 0,
    boxShadow: { default: "none", ":focus": "none" },
  },
  title: { fontSize: 24, fontWeight: 650, width: "min(320px, 100%)" },
  slug: { fontSize: 12, color: "var(--muted)", display: "block", overflowWrap: "anywhere" },
  previewNotice: {
    margin: "12px 20px 0",
    display: "flex",
    gap: 12,
    alignItems: "center",
    flexWrap: "wrap",
  },
  previewToken: { flex: "1 1 260px", fontFamily: "monospace", fontSize: 12 },
  actions: {
    display: "flex",
    gap: { default: 8, "@media (max-width: 720px)": 10 },
    alignItems: "center",
    flexWrap: { default: null, "@media (max-width: 1050px)": "wrap" },
  },
  grid: {
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr)",
    minHeight: 0,
    flex: 1,
  },
  side: {
    backgroundColor: "var(--surface)",
    padding: 20,
    borderRightWidth: 1,
    borderRightStyle: "solid",
    borderRightColor: "var(--line)",
    overflow: { default: "auto", "@media (max-width: 1050px)": "visible" },
  },
  sideHeading: { fontSize: 16, fontWeight: 650, margin: "0 0 12px" },
  region: {
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    padding: "15px 0",
  },
  between: { display: "flex", justifyContent: "space-between" },
  small: { color: "var(--muted)" },
  componentRow: { display: "flex", backgroundColor: "var(--surface)", gap: 4 },
  componentMain: { flex: 1, textAlign: "left" },
  component: {
    margin: "10px 0",
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    overflow: "hidden",
  },
  selectedComponent: { borderColor: "var(--accent)" },
  fields: { padding: "4px 16px 14px" },
  settings: {
    backgroundColor: "var(--paper)",
    padding: 14,
    borderRadius: "var(--radius)",
    marginBottom: 20,
  },
  summary: { cursor: "pointer", fontWeight: 600 },
  tabs: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    gap: 6,
    backgroundColor: "var(--paper)",
    padding: "8px 20px",
  },
  footer: {
    display: "flex",
    justifyContent: "space-between",
    flexWrap: "wrap",
    gap: 12,
    padding: "12px 20px",
    backgroundColor: "var(--paper)",
    fontSize: 12,
    color: "var(--muted)",
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  metadata: { display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14, margin: "24px 0" },
  metadataValue: { margin: 0, overflowWrap: "anywhere" },
  review: { marginTop: 16 },
  componentStatus: { display: "flex", alignItems: "center", gap: 6, padding: "6px 8px" },
  pathHelp: { fontSize: 12, lineHeight: 1.45, color: "var(--muted)" },
  pathPreview: { overflowWrap: "anywhere", color: "var(--accent)" },
  scheduleNotice: { marginBottom: 16 },
  besidePanel: { gridTemplateColumns: "minmax(0, 1fr) min(380px, 45%)" },
  // As wide as the text it replaces, so the page below stays put while someone types.
  notSaved: { padding: "9px 6px", color: "var(--danger)", borderColor: "var(--danger)" },
  saveState: { fontSize: 12, color: "var(--muted)", minWidth: 84, textAlign: "right" },
  tools: { display: "flex", gap: 6, marginLeft: 12 },
  panel: {
    overflow: "auto",
    padding: "16px 20px",
    backgroundColor: "var(--paper)",
    borderLeftWidth: 1,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
  },
  panelHead: { display: "flex", justifyContent: "space-between", alignItems: "center" },
  componentChoice: { display: "grid", gap: 4, width: "100%", textAlign: "left", marginTop: 8 },
});
type Props = {
  page: Page;
  previouslyPublished: boolean;
  initialComponentId?: string;
  pages: Page[];
  templates: Template[];
  componentTypes: ComponentType[];
  media: Media[];
  shared: SharedContent;
  onMediaUploaded: () => Promise<void>;
  isAdmin: boolean;
  paths: string[];
  review?: Review;
  schedule?: Schedule;
  canCancelSchedule: boolean;
  expiry?: Expiry;
  /** Sets the live page's expiry, or removes it without a time. */
  onChangeExpiry: (p: Page, unpublishAt?: number) => Promise<void>;
  onSave: (p: Page) => Promise<Page>;
  /** Saves an edit made on the page, without reloading the workspace. */
  onAutosave: (p: Page) => Promise<Page>;
  /** Saves the draft of a shared item that was edited on the page. */
  onSaveItem: (item: Item) => Promise<Item>;
  onPublish: (p: Page, unpublishAt?: number) => Promise<Page>;
  onUnpublish: (p: Page) => Promise<Page>;
  onUnpublishComponent: (p: Page, componentId: string) => Promise<Page>;
  onSchedule: (p: Page, publishAt: number, unpublishAt?: number) => Promise<Page>;
  onCancelSchedule: (p: Page) => Promise<void>;
  onSubmit: (p: Page, publishAt?: number, unpublishAt?: number) => Promise<Page>;
  /** With `edit`, the link shows drafts of shared items too, for the canvas only. */
  onPreview: (p: Page, edit?: boolean) => Promise<PreviewLink>;
  /** Edit on the app's own page in a frame instead of the built-in renderer's preview. */
  appPreview: boolean;
  onDelete: (p: Page) => Promise<void>;
  onDirty: (dirty: boolean) => void;
};
/** The content before an edit, so it can be undone: this page's, or that of a shared item on it. */
type Step = { page: Page } | { item: Item };
export function PageEditor(p: Props) {
  // The editor is remounted per page, so it seeds its draft from props once.
  const page = untrack(() => structuredClone(p.page));
  const [draft, setDraft] = createSignal(page);
  const [parent, setParent] = createSignal(parentPath(page.slug));
  const [segment, setSegment] = createSignal(pathSegment(page.slug));
  const [aliasesText, setAliasesText] = createSignal((page.aliases ?? []).join("\n"));
  const [selected, setSelected] = createSignal<string | undefined>(
    untrack(() => p.initialComponentId ?? (p.appPreview ? undefined : page.components[0]?.id)),
  );
  const [experience, setExperience] = createSignal(untrack(() => p.appPreview));
  const [width, setWidth] = createSignal(0);
  const [busy, setBusy] = createSignal("");
  const [error, setError] = createSignal("");
  const [dirty, setDirty] = createSignal(false);
  const [preview, setPreview] = createSignal<PreviewLink>();
  const [mode, setMode] = createSignal<"publish" | "submit">("publish");
  /** Times chosen in the publish and unpublish dialogs; undefined while none is. */
  const [publishAt, setPublishAt] = createSignal<string>();
  const [unpublishAt, setUnpublishAt] = createSignal<string>();
  /** The current expiry, if a version going live at the chosen time keeps it. */
  const keptExpiry = () => {
    const expiry = p.expiry?.unpublish_at;
    const from = localInputSeconds(publishAt() ?? "") ?? 0;
    return expiry !== undefined && expiry > from ? expiry : undefined;
  };
  /** The settings panel beside the page: the selected component's fields, or the page's. */
  const [panel, setPanel] = createSignal(false);
  const [adding, setAdding] = createSignal<{ region?: string; after?: string }>();
  /** The media or file field on the page that the picker is choosing for. */
  const [choosing, setChoosing] = createSignal<{
    component?: string;
    item?: string;
    field: string;
    value: string;
    kind: FieldKind;
  }>();
  const [saving, setSaving] = createSignal(false);
  const [past, setPast] = createSignal<Step[]>([]);
  const [future, setFuture] = createSignal<Step[]>([]);
  /** Shared items edited on the page and not saved yet, by ID. */
  const [itemEdits, setItemEdits] = createSignal<Record<string, Item>>({});
  const [itemSaves, setItemSaves] = createSignal(0);
  const items = createMemo(() => p.shared.items.map((item) => itemEdits()[item.id] ?? item));
  const typeOf = (item: Item) => p.shared.types.find((type) => type.id === item.type_id);
  const unsaved = () => dirty() || Object.keys(itemEdits()).length > 0;
  let publishDialog!: HTMLDialogElement;
  let addDialog!: HTMLDialogElement;
  let unpublishDialog!: HTMLDialogElement;
  function openDialog(value: "publish" | "submit") {
    setMode(value);
    setPublishAt(undefined);
    setUnpublishAt(undefined);
    setError("");
    publishDialog.showModal();
  }
  function openUnpublish() {
    const expiry = p.expiry?.unpublish_at;
    setUnpublishAt(expiry === undefined ? undefined : localInputValue(new Date(expiry * 1000)));
    setError("");
    unpublishDialog.showModal();
  }
  let dragged: string | undefined;
  const template = () => p.templates.find((t) => t.id === draft().template_id);
  const [rejected, setRejected] = createSignal(false);
  const issues = createMemo(() =>
    rejected() ? fieldIssues(draft(), template(), p.componentTypes) : [],
  );
  const message = (path: string) => issues().find((i) => i.path === path)?.message;
  function showField(issue: FieldIssue) {
    // The page itself shows the shared item; the message below names the field.
    if (issue.path.startsWith("item/")) return;
    if (onPage() && (issue.component || issue.path.startsWith("page/"))) setPanel(true);
    else setExperience(false);
    setSelected(issue.component);
    requestAnimationFrame(() => {
      const target = document.querySelector<HTMLElement>(
        `[data-field-path="${CSS.escape(issue.path)}"]:not([hidden] *)`,
      );
      if (!target) return;
      const details = target.closest("details");
      if (details) details.open = true;
      target.scrollIntoView({ block: "center" });
      const control = "input,textarea,select,[contenteditable=true],button";
      (target.matches(control) ? target : target.querySelector<HTMLElement>(control))?.focus();
    });
  }
  async function saveDraft() {
    setRejected(false);
    try {
      return await p.onSave(draft());
    } catch (e) {
      if (e instanceof ApiError && e.status === 400) {
        setRejected(true);
        // Signal writes are batched, so issues() is still empty here.
        if (fieldIssues(draft(), template(), p.componentTypes).length) {
          publishDialog.close();
          setExperience(false);
        }
      }
      throw e;
    }
  }
  const isRoot = () => p.page.slug === "/";
  const availableParents = () =>
    [...new Set([...pageParentPaths(p.pages), ...p.paths, parentPath(p.page.slug)])]
      .sort()
      .filter((path) => path !== p.page.slug && !path.startsWith(`${p.page.slug}/`));
  const validPath = () => isRoot() || /^[A-Za-z0-9_-]+$/.test(segment());
  const onPage = () => p.appPreview && experience();
  const panelOpen = () => onPage() && panel();
  function apply(value: Page) {
    if (rejected()) setError("");
    setDraft(value);
    setDirty(true);
    p.onDirty(true);
    if (onPage()) autosaveSoon();
  }
  let lastEdit = 0;
  let lastTarget: string | undefined;
  /** Remembers the content before an edit. Typing in one place without a pause is one step. */
  function remember(before: Step) {
    const target = "item" in before ? before.item.id : undefined;
    if (Date.now() - lastEdit > 1000 || target !== lastTarget)
      setPast([...past().slice(-99), before]);
    lastEdit = Date.now();
    lastTarget = target;
    setFuture([]);
  }
  const update = (value: Page) => {
    remember({ page: draft() });
    apply(value);
  };
  function applyItem(value: Item) {
    setItemEdits({ ...itemEdits(), [value.id]: value });
    p.onDirty(true);
    autosaveSoon();
  }
  function changeItem(id: string, field: string, value: string) {
    const item = items().find((item) => item.id === id);
    const type = item && typeOf(item);
    if (!item || !type) return;
    remember({ item });
    applyItem(setItemField(item, type, field, value));
  }
  /** Swaps content with the last step of `from`; paths and revisions stay. */
  function step(
    from: Step[],
    setFrom: (v: Step[]) => void,
    to: Step[],
    setTo: (v: Step[]) => void,
  ) {
    const before = from.at(-1);
    if (!before) return;
    setFrom(from.slice(0, -1));
    lastEdit = 0;
    if ("item" in before) {
      const current = items().find((item) => item.id === before.item.id);
      if (!current) return;
      setTo([...to, { item: current }]);
      return applyItem({ ...current, name: before.item.name, fields: before.item.fields });
    }
    const { title, template_id, components, seo, fields } = before.page;
    setTo([...to, { page: draft() }]);
    apply({ ...draft(), title, template_id, components, seo, fields });
  }
  const undo = () => step(past(), setPast, future(), setFuture);
  const redo = () => step(future(), setFuture, past(), setPast);

  // Edits on the page save themselves. A draft is private until someone publishes it, and
  // the app can only show what the server has.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let autosaving: Promise<void> | undefined;
  onCleanup(() => clearTimeout(timer));
  function autosaveSoon() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      autosaving ??= saveItems()
        .then(autosave)
        .finally(() => (autosaving = undefined));
    }, 500);
  }
  /** Why the draft cannot be saved yet, such as a required field that is still empty. */
  const blocked = createMemo(() =>
    onPage()
      ? (dirty() ? fieldIssues(draft(), template(), p.componentTypes) : []).concat(
          Object.values(itemEdits()).flatMap((item) => itemIssues(item, typeOf(item))),
        )[0]
      : undefined,
  );
  /** Saves the shared items edited on the page, each to its own draft. */
  async function saveItems() {
    for (const sent of Object.values(itemEdits())) {
      if (itemIssues(sent, typeOf(sent)).length) continue;
      setSaving(true);
      try {
        const saved = await p.onSaveItem(sent);
        const { [sent.id]: current, ...rest } = itemEdits();
        // Keep what was typed while the request ran, and save that next.
        if (current === sent) {
          setItemEdits(rest);
          if (!dirty() && !Object.keys(rest).length) p.onDirty(false);
        } else {
          const { revision, published_revision } = saved;
          setItemEdits({ ...rest, [sent.id]: { ...current, revision, published_revision } });
          autosaveSoon();
        }
        setItemSaves(itemSaves() + 1);
        setError("");
      } catch (e) {
        setError(`${sent.name}: ${e instanceof Error ? e.message : "could not save the draft"}`);
      } finally {
        setSaving(false);
      }
    }
  }
  async function autosave() {
    if (!dirty()) return;
    const sent = draft();
    if (busy() || fieldIssues(sent, template(), p.componentTypes).length) return;
    setSaving(true);
    try {
      const saved = await p.onAutosave(sent);
      const current = draft();
      // Keep what was typed while the request ran, and save that next.
      setDraft({
        ...current,
        revision: saved.revision,
        published_revision: saved.published_revision,
      });
      if (current === sent) {
        setDirty(false);
        p.onDirty(Object.keys(itemEdits()).length > 0);
      } else autosaveSoon();
      setError("");
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not save the draft");
    } finally {
      setSaving(false);
    }
  }
  /** Finishes saving shared items and waits for a running autosave, so revisions are current. */
  async function settle() {
    clearTimeout(timer);
    await autosaving;
    clearTimeout(timer);
    await saveItems();
    clearTimeout(timer);
  }
  const seo = () => draft().seo ?? { title: "", description: "", image: null };
  const components = (r: string) => draft().components.filter((b) => b.region === r);
  function add(region: Region, id: string, after?: string) {
    if (components(region.name).length >= region.max_components)
      return setError(`${region.name} allows up to ${region.max_components} components.`);
    const def = p.componentTypes.find((c) => c.id === id);
    if (!def || !region.allowed_component_types.includes(id))
      return setError("That component is not allowed in this region.");
    const component: Component = {
      id: crypto.randomUUID(),
      type_id: id,
      region: region.name,
      fields: onPage() ? starterFields(def.fields) : emptyFields(def.fields),
    };
    const list = [...draft().components];
    const at = list.findIndex((b) => b.id === after);
    list.splice(at < 0 ? list.length : at + 1, 0, component);
    update({ ...draft(), components: list });
    setSelected(component.id);
    setError("");
  }
  function openAdd(after?: string) {
    setAdding({ region: draft().components.find((b) => b.id === after)?.region, after });
    addDialog.showModal();
  }
  /** Runs a tool the editor used on the page. */
  function actOnPage({ action, component, item, field }: PageAction) {
    lastEdit = 0; // each tool is its own step to undo
    if (action === "undo") return undo();
    if (action === "redo") return redo();
    if (item) {
      const shown = items().find((i) => i.id === item);
      const type = shown && typeOf(shown);
      if (!shown || !type) return;
      if (action === "settings") return void settle().then(() => p.shared.open(item));
      const target = field && itemPageFields(shown, type)[field];
      if ((action === "image" || action === "file") && target)
        setChoosing({ item, field, value: target.value, kind: target.kind });
      return;
    }
    if (!component) return;
    setSelected(component);
    switch (action) {
      case "up":
        return move(component, -1);
      case "down":
        return move(component, 1);
      case "remove":
        return remove(component);
      case "add":
        return openAdd(component);
      case "settings":
        return setPanel(true);
      case "image":
      case "file": {
        const values = draft().components.find((b) => b.id === component);
        const def = p.componentTypes.find((c) => c.id === values?.type_id);
        if (!values || !def || !field) return;
        const target = pageFields(def.fields, values.fields)[field];
        return target && setChoosing({ component, field, value: target.value, kind: target.kind });
      }
    }
  }
  function move(id: string, delta: number) {
    const region = draft().components.find((b) => b.id === id)?.region;
    if (!region) return;
    const indexes = draft()
        .components.map((b, i) => (b.region === region ? i : -1))
        .filter((i) => i >= 0),
      at = indexes.findIndex((i) => draft().components[i].id === id),
      swap = indexes[at + delta];
    if (swap === undefined) return;
    const copy = [...draft().components],
      own = indexes[at];
    [copy[own], copy[swap]] = [copy[swap], copy[own]];
    update({ ...draft(), components: copy });
  }
  /** The regions a component may be dropped in: its own, and others that allow it and have room. */
  const regionsFor = (component: Component) =>
    (template()?.regions ?? [])
      .filter(
        (region) =>
          region.name === component.region ||
          (region.allowed_component_types.includes(component.type_id) &&
            components(region.name).length < region.max_components),
      )
      .map((region) => region.name);
  /** Puts a dragged component before or after another one, in that component's region. */
  function drop(id: string, target: string, after: boolean) {
    const component = draft().components.find((b) => b.id === id);
    const region = draft().components.find((b) => b.id === target)?.region;
    if (!component || !region || id === target) return;
    if (!regionsFor(component).includes(region))
      return setError(`That component is not allowed in ${region}, or ${region} is full.`);
    const list = draft().components.filter((b) => b.id !== id);
    const at = list.findIndex((b) => b.id === target) + (after ? 1 : 0);
    list.splice(at, 0, { ...component, region });
    const order = (all: Component[]) =>
      all
        .filter((b) => b.region === region)
        .map((b) => b.id)
        .join();
    if (order(list) === order(draft().components)) return;
    lastEdit = 0; // its own step to undo
    update({ ...draft(), components: list });
    setSelected(id);
    setError("");
  }
  /** Selects a component clicked on the canvas and brings its fields into view. */
  function selectOnCanvas(id: string) {
    setExperience(false);
    setSelected(id);
    requestAnimationFrame(() =>
      document
        .querySelector(`[data-component-id="${CSS.escape(id)}"]`)
        ?.scrollIntoView({ block: "nearest" }),
    );
  }
  function remove(id: string) {
    update({ ...draft(), components: draft().components.filter((b) => b.id !== id) });
    setSelected(undefined);
  }
  async function act(name: string, fn: () => Promise<Page>) {
    await settle();
    setBusy(name);
    setError("");
    try {
      const saved = await fn();
      setDraft(structuredClone(saved));
      setDirty(false);
      p.onDirty(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy("");
    }
  }
  async function publish() {
    const submit = mode() === "submit";
    let at: number | undefined;
    let expiry: number | undefined;
    try {
      at = chosenSeconds(publishAt());
      expiry = chosenSeconds(unpublishAt());
    } catch (e) {
      return setError((e as Error).message);
    }
    if (at !== undefined && expiry !== undefined && expiry <= at)
      return setError("Choose an expiry after the publish time.");
    await settle();
    setBusy(submit ? "submit" : "publish");
    setError("");
    try {
      const saved = dirty() ? await saveDraft() : draft();
      setDraft(structuredClone(saved));
      setDirty(false);
      p.onDirty(false);
      setDraft(
        structuredClone(
          await (submit
            ? p.onSubmit(saved, at, expiry)
            : at !== undefined
              ? p.onSchedule(saved, at, expiry)
              : p.onPublish(saved, expiry)),
        ),
      );
      publishDialog.close();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy("");
    }
  }
  /** Saves pending edits, since the app previews the saved draft. */
  async function openPreview() {
    await settle();
    setBusy("preview");
    setError("");
    try {
      if (dirty()) {
        setDraft(structuredClone(await saveDraft()));
        setDirty(false);
        p.onDirty(false);
      }
      setPreview(await p.onPreview(draft()));
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy("");
    }
  }
  async function changeExpiry(at?: number) {
    setBusy("expiry");
    setError("");
    try {
      await p.onChangeExpiry(draft(), at);
      unpublishDialog.close();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not change the expiry");
    } finally {
      setBusy("");
    }
  }
  async function unpublish() {
    let at: number | undefined;
    try {
      at = chosenSeconds(unpublishAt());
    } catch (e) {
      return setError((e as Error).message);
    }
    if (at !== undefined) return changeExpiry(at);
    await settle();
    setBusy("unpublish");
    setError("");
    try {
      const result = await p.onUnpublish(draft());
      // Unpublishing never changes draft content, so unsaved edits stay in place.
      setDraft({ ...draft(), published_revision: result.published_revision });
      unpublishDialog.close();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy("");
    }
  }
  function showComponent(id: string) {
    update({
      ...draft(),
      components: draft().components.map((b) => (b.id === id ? { ...b, hidden: false } : b)),
    });
  }
  async function deletePage() {
    if (!confirm(`Delete ${draft().title}?`)) return;
    setBusy("delete");
    setError("");
    try {
      await p.onDelete(draft());
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not delete page");
      setBusy("");
    }
  }
  function changePageField(name: string, value: FieldValue | undefined) {
    const fields = { ...draft().fields };
    if (value === undefined) delete fields[name];
    else fields[name] = value;
    update({ ...draft(), fields });
  }
  function changeTemplate(id: string) {
    // Values of page fields the new template lacks would fail validation on save.
    const names = new Set(p.templates.find((t) => t.id === id)?.fields?.map((f) => f.name));
    const fields = Object.fromEntries(
      Object.entries(draft().fields ?? {}).filter(([name]) => names.has(name)),
    );
    update({ ...draft(), template_id: id, fields });
  }
  function changeField(id: string, name: string, value: FieldValue | undefined) {
    update({
      ...draft(),
      components: draft().components.map((b) =>
        b.id === id ? { ...b, fields: setField(b.fields, name, value) } : b,
      ),
    });
  }
  const componentFields = (id: string) => (
    <For
      each={
        p.componentTypes.find(
          (c) => c.id === untrack(() => draft().components.find((b) => b.id === id)?.type_id),
        )?.fields
      }
    >
      {(field) => (
        <FieldInput
          path={`component/${id}/${field.name}`}
          issues={issues()}
          field={field}
          value={draft().components.find((b) => b.id === id)?.fields[field.name]}
          pages={p.pages}
          media={p.media}
          shared={p.shared}
          onMediaUploaded={p.onMediaUploaded}
          onChange={(value) => changeField(id, field.name, value)}
        />
      )}
    </For>
  );
  const pageFieldInputs = () => (
    // Rows follow field names, which keep their identity when bootstrap reloads.
    <For each={template()?.fields?.map((field) => field.name)}>
      {(name) => {
        const field = untrack(() => template()!.fields!.find((f) => f.name === name)!);
        return (
          <FieldInput
            path={`page/${name}`}
            issues={issues()}
            field={field}
            value={draft().fields?.[name]}
            pages={p.pages}
            media={p.media}
            shared={p.shared}
            onMediaUploaded={p.onMediaUploaded}
            onChange={(value) => changePageField(name, value)}
          />
        );
      }}
    </For>
  );
  const selectedDefinition = () => {
    const component = draft().components.find((b) => b.id === selected());
    return component && p.componentTypes.find((c) => c.id === component.type_id);
  };
  return (
    <section {...stylex.attrs(styles.editor)}>
      <header {...stylex.attrs(styles.head)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Site / Page editor</p>
          <input
            {...stylex.attrs(common.control, styles.bareInput, styles.title)}
            aria-label="Page title"
            data-field-path="title"
            aria-invalid={message("title") ? "true" : "false"}
            disabled={!!busy()}
            value={draft().title}
            onInput={(e) => update({ ...draft(), title: e.currentTarget.value })}
          />
          <Show when={message("title")}>
            {(text) => <small class="field-error">{text()}</small>}
          </Show>
          <code {...stylex.attrs(styles.slug)}>{draft().slug}</code>
        </div>
        <div {...stylex.attrs(styles.actions)}>
          <span
            {...stylex.attrs(common.badge, draft().published_revision !== null && common.live)}
            data-status={
              draft().published_revision !== null
                ? draft().published_revision === draft().revision
                  ? "published"
                  : "newer"
                : p.previouslyPublished
                  ? "unpublished"
                  : "never"
            }
          >
            {draft().published_revision === null
              ? p.previouslyPublished
                ? "Unpublished"
                : "Never published"
              : draft().published_revision === draft().revision
                ? "Published"
                : "Published · Newer draft"}
          </span>
          <Show
            when={onPage() && !error()}
            fallback={
              <>
                <Show when={dirty()}>
                  <span {...stylex.attrs(common.badge)} role="status" data-status="unsaved">
                    Unsaved changes
                  </span>
                </Show>
                <button
                  {...stylex.attrs(common.button)}
                  disabled={!!busy() || !validPath()}
                  onClick={() => act("save", saveDraft)}
                >
                  {busy() === "save" ? "Saving…" : "Save draft"}
                </button>
              </>
            }
          >
            <span {...stylex.attrs(styles.saveState)} role="status">
              <Show
                when={blocked()}
                fallback={saving() || unsaved() ? "Saving draft…" : "Draft saved"}
              >
                {(issue) => (
                  <button
                    {...stylex.attrs(common.button, styles.notSaved)}
                    aria-label={`Not saved. ${issue().label}: ${issue().message}`}
                    onClick={() => showField(issue())}
                  >
                    Not saved
                  </button>
                )}
              </Show>
            </span>
          </Show>
          <button
            {...stylex.attrs(common.button)}
            disabled={!!busy() || !validPath()}
            title="Let your app show this draft before it goes live"
            onClick={() => void openPreview()}
          >
            {busy() === "preview" ? "Preparing…" : "Preview in app"}
          </button>
          <button
            {...stylex.attrs(common.button, !p.isAdmin && common.primary)}
            disabled={!!busy() || !validPath()}
            onClick={() => openDialog("submit")}
          >
            {busy() === "submit" ? "Submitting…" : "Submit for review"}
          </button>
          <Show when={draft().published_revision != null}>
            <button {...stylex.attrs(common.button)} disabled={!!busy()} onClick={openUnpublish}>
              {busy() === "unpublish" ? "Unpublishing…" : "Unpublish"}
            </button>
          </Show>
          <Show when={p.isAdmin}>
            <button
              {...stylex.attrs(common.button, common.primary)}
              disabled={!!busy() || !validPath()}
              onClick={() => openDialog("publish")}
            >
              {busy() === "publish" ? "Publishing…" : "Publish"}
            </button>
            <button
              {...stylex.attrs(common.button, common.danger)}
              aria-label="Delete page"
              disabled={!!busy()}
              onClick={deletePage}
            >
              Delete
            </button>
          </Show>
        </div>
      </header>
      <div {...stylex.attrs(styles.tabs)} role="group" aria-label="Editing mode">
        <button
          {...stylex.attrs(common.button, !experience() && common.selected)}
          aria-pressed={!experience() ? "true" : "false"}
          onClick={() => setExperience(false)}
        >
          {p.appPreview ? "Form" : "Content"}
        </button>
        <button
          {...stylex.attrs(common.button, experience() && common.selected)}
          aria-pressed={experience() ? "true" : "false"}
          onClick={() => {
            setExperience(true);
            if (p.appPreview && dirty()) autosaveSoon();
          }}
        >
          {p.appPreview ? "Edit on page" : "Preview"}
        </button>
        <Show when={onPage()}>
          <div {...stylex.attrs(styles.tools)} role="group" aria-label="Page tools">
            <button {...stylex.attrs(common.button)} disabled={!past().length} onClick={undo}>
              Undo
            </button>
            <button {...stylex.attrs(common.button)} disabled={!future().length} onClick={redo}>
              Redo
            </button>
            <button {...stylex.attrs(common.button)} onClick={() => openAdd(selected())}>
              + Add component
            </button>
            <button
              {...stylex.attrs(common.button, panel() && common.selected)}
              aria-expanded={panel() ? "true" : "false"}
              onClick={() => setPanel(!panel())}
            >
              {selectedDefinition()?.name ?? "Page"} settings
            </button>
          </div>
        </Show>
        <Show when={experience()}>
          <PreviewWidths width={width()} onChange={setWidth} />
        </Show>
      </div>
      <Show when={p.review}>
        {(review) => (
          <div class="review-strip" data-status={review().status} role="status">
            <strong>
              {review().status === "submitted"
                ? "In review"
                : review().status === "approved"
                  ? review().publish_at
                    ? "Approved"
                    : "Approved and published"
                  : "Changes requested"}
            </strong>
            <span>Submitted revision {review().content.page.revision}</span>
            <Show when={review().publish_at}>
              {(at) => <span>Requested publish time: {formatTime(at())}</span>}
            </Show>
            <Show when={dirty() || review().content.page.revision !== draft().revision}>
              <span>Draft changed. Save your changes, then submit again for review.</span>
            </Show>
            <Show when={review().feedback}>
              <p>{review().feedback}</p>
            </Show>
          </div>
        )}
      </Show>
      <Show when={p.expiry}>
        {(expiry) => (
          <div class="review-strip" role="status">
            <strong>Expires {formatTime(expiry().unpublish_at)}</strong>
            <span>The page goes offline by itself then. Time zone: {timeZone}.</span>
            <button {...stylex.attrs(common.button)} disabled={!!busy()} onClick={openUnpublish}>
              Change expiry
            </button>
            <Show when={p.canCancelSchedule}>
              <button
                {...stylex.attrs(common.button)}
                disabled={!!busy()}
                onClick={() => void changeExpiry()}
              >
                Remove expiry
              </button>
            </Show>
          </div>
        )}
      </Show>
      {error() && <ErrorAlert message={error()} screen="Page editor" />}
      <Show when={issues().length}>
        <div class="issue-links" aria-label="Fields to correct" role="group">
          <For each={issues()}>
            {(issue) => (
              <button type="button" onClick={() => showField(issue)}>
                {issue.label}: {issue.message}
              </button>
            )}
          </For>
        </div>
      </Show>
      <Show when={preview()}>
        {(link) => (
          <div {...stylex.attrs(common.notice, styles.previewNotice)} role="status">
            <Show
              when={link().url}
              fallback={
                <>
                  <span>
                    Preview token for your app, valid until {formatTime(link().expires_at)}:
                  </span>
                  <input
                    {...stylex.attrs(common.control, styles.previewToken)}
                    aria-label="Preview token"
                    readonly
                    value={link().token}
                    onFocus={(e) => e.currentTarget.select()}
                  />
                </>
              }
            >
              {(url) => (
                <>
                  <a
                    {...stylex.attrs(common.button, common.primary)}
                    href={url()}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Open preview ↗
                  </a>
                  <span>
                    Shows saved changes. The link works until {formatTime(link().expires_at)}.
                  </span>
                </>
              )}
            </Show>
            <button {...stylex.attrs(common.button)} onClick={() => setPreview()}>
              Dismiss
            </button>
          </div>
        )}
      </Show>
      <div
        {...stylex.attrs(styles.grid, panelOpen() && styles.besidePanel)}
        style={{ "--preview-width": width() ? `${width()}px` : "100%" }}
        inert={!!busy()}
      >
        <aside {...stylex.attrs(styles.side)} hidden={experience()}>
          <Show when={p.schedule}>
            {(schedule) => (
              <div
                {...stylex.attrs(
                  common.notice,
                  !!schedule().error && common.warning,
                  styles.scheduleNotice,
                )}
                role="status"
              >
                <strong>
                  {schedule().error ? "Scheduled publication failed" : "Scheduled to publish"}
                </strong>
                <p>
                  Revision {schedule().revision} goes live {formatTime(schedule().publish_at)}
                  {schedule().unpublish_at
                    ? ` and expires ${formatTime(schedule().unpublish_at!)}`
                    : ""}
                  .
                </p>
                <Show when={schedule().error}>
                  <p>{schedule().error} Schedule again or publish when it is resolved.</p>
                </Show>
                <Show when={!schedule().error && schedule().revision !== draft().revision}>
                  <p>Later draft changes are not included. Schedule again to include them.</p>
                </Show>
                <Show when={p.canCancelSchedule}>
                  <button
                    {...stylex.attrs(common.button)}
                    disabled={!!busy()}
                    onClick={async () => {
                      setBusy("cancel");
                      setError("");
                      try {
                        await p.onCancelSchedule(draft());
                      } catch (e) {
                        setError(e instanceof Error ? e.message : "Could not cancel schedule");
                      } finally {
                        setBusy("");
                      }
                    }}
                  >
                    {schedule().error ? "Dismiss" : "Cancel schedule"}
                  </button>
                </Show>
              </div>
            )}
          </Show>
          <Show when={template()?.fields?.length}>
            <details {...stylex.attrs(styles.settings)} open>
              <summary {...stylex.attrs(styles.summary)}>Page fields</summary>
              {pageFieldInputs()}
              <p {...stylex.attrs(styles.pathHelp)}>
                Listings and menus on the site filter and sort pages by these fields.
              </p>
            </details>
          </Show>
          <details {...stylex.attrs(styles.settings)}>
            <summary {...stylex.attrs(styles.summary)}>Page details · {template()?.name}</summary>
            <label {...stylex.attrs(common.label)}>
              Template
              <select
                {...stylex.attrs(common.control)}
                value={draft().template_id}
                onChange={(e) => changeTemplate(e.currentTarget.value)}
              >
                <For each={p.templates}>{(t) => <option value={t.id}>{t.name}</option>}</For>
              </select>
            </label>
            <h3 {...stylex.attrs(styles.sideHeading)}>URL</h3>
            <Show
              when={!isRoot()}
              fallback={
                <p {...stylex.attrs(styles.pathHelp)}>
                  The root page stays at <code>/</code> and cannot be moved or renamed.
                </p>
              }
            >
              <label {...stylex.attrs(common.label)}>
                Parent
                <select
                  {...stylex.attrs(common.control)}
                  value={parent()}
                  onChange={(e) => {
                    setParent(e.currentTarget.value);
                    update({
                      ...draft(),
                      slug: joinPath(e.currentTarget.value, segment()),
                    });
                  }}
                >
                  <For each={availableParents()}>
                    {(path) => <option value={path}>{path}</option>}
                  </For>
                </select>
              </label>
              <label {...stylex.attrs(common.label)}>
                URL segment
                <input
                  {...stylex.attrs(common.control)}
                  required
                  pattern="[A-Za-z0-9_\-]+"
                  data-field-path="slug"
                  aria-invalid={message("slug") ? "true" : "false"}
                  value={segment()}
                  onInput={(e) => {
                    setSegment(e.currentTarget.value);
                    update({
                      ...draft(),
                      slug: joinPath(parent(), e.currentTarget.value),
                    });
                  }}
                />
              </label>
              <Show when={message("slug")}>
                {(text) => <small class="field-error">{text()}</small>}
              </Show>
              <p {...stylex.attrs(styles.pathHelp)}>
                Path preview: <code {...stylex.attrs(styles.pathPreview)}>{draft().slug}</code>
              </p>
              <Show when={!validPath()}>
                <p {...stylex.attrs(common.error)}>Use letters, numbers, hyphens or underscores.</p>
              </Show>
              <p {...stylex.attrs(styles.pathHelp)}>
                Saving a move or rename also moves every descendant draft URL. Published pages keep
                their current URLs until each changed page is published again.
              </p>
            </Show>
            <label {...stylex.attrs(common.label)}>
              Route aliases
              <textarea
                {...stylex.attrs(common.control)}
                rows={3}
                placeholder="/summer-sale"
                data-field-path="aliases"
                aria-invalid={message("aliases") ? "true" : "false"}
                aria-describedby="route-alias-help"
                value={aliasesText()}
                onInput={(e) => {
                  setAliasesText(e.currentTarget.value);
                  update({
                    ...draft(),
                    aliases: e.currentTarget.value
                      .split("\n")
                      .map((path) => path.trim())
                      .filter(Boolean),
                  });
                }}
              />
            </label>
            <Show when={message("aliases")}>
              {(text) => <small class="field-error">{text()}</small>}
            </Show>
            <p id="route-alias-help" {...stylex.attrs(styles.pathHelp)}>
              One absolute path per line, using letters, numbers, hyphens or underscores. After
              publication, each alias permanently redirects (301) to this page's published path.
              Query parameters are preserved. The page path stays canonical and appears in the
              browser. Clear this field and publish to remove aliases.
            </p>
          </details>
          <details {...stylex.attrs(styles.settings)}>
            <summary {...stylex.attrs(styles.summary)}>Search and sharing</summary>
            <label {...stylex.attrs(common.label)}>
              SEO title
              <input
                {...stylex.attrs(common.control)}
                placeholder={draft().title}
                value={draft().seo?.title ?? ""}
                onInput={(e) =>
                  update({ ...draft(), seo: { ...seo(), title: e.currentTarget.value } })
                }
              />
            </label>
            <label {...stylex.attrs(common.label)}>
              Meta description
              <textarea
                {...stylex.attrs(common.control)}
                rows={3}
                value={draft().seo?.description ?? ""}
                onInput={(e) =>
                  update({ ...draft(), seo: { ...seo(), description: e.currentTarget.value } })
                }
              />
            </label>
            <MediaField
              field={{ name: "seo-image", label: "Social image", kind: "media", required: false }}
              value={draft().seo?.image ?? ""}
              media={p.media}
              onChange={(value) =>
                update({ ...draft(), seo: { ...seo(), image: (value || null) as MediaId | null } })
              }
              onUploaded={p.onMediaUploaded}
            />
            <p {...stylex.attrs(styles.pathHelp)}>
              Search engines and link previews show these after publication. An empty title uses the
              page title.
            </p>
          </details>
          <h3 {...stylex.attrs(styles.sideHeading)}>Page structure</h3>
          <For each={template()?.regions}>
            {(region) => (
              <div {...stylex.attrs(styles.region)}>
                <div {...stylex.attrs(styles.between)}>
                  <strong>{region.name}</strong>
                  <small {...stylex.attrs(styles.small)}>
                    {components(region.name).length}/{region.max_components}
                  </small>
                </div>
                <For each={components(region.name).map((b) => b.id)}>
                  {(id) => {
                    const component = () => draft().components.find((b) => b.id === id)!;
                    const def = untrack(() =>
                      p.componentTypes.find((c) => c.id === component().type_id)!,
                    );
                    return (
                      <div
                        {...stylex.attrs(
                          styles.component,
                          selected() === id && styles.selectedComponent,
                        )}
                        data-component-id={id}
                      >
                        <div {...stylex.attrs(styles.componentRow)}>
                          <button
                            {...stylex.attrs(
                              common.button,
                              styles.componentMain,
                              selected() === id && common.selected,
                            )}
                            draggable="true"
                            onDragStart={() => (dragged = id)}
                            onDragOver={(e) => e.preventDefault()}
                            onDrop={() => {
                              if (!dragged) return;
                              const ids = draft().components.map((b) => b.id);
                              drop(dragged, id, ids.indexOf(dragged) < ids.indexOf(id));
                            }}
                            aria-expanded={selected() === id ? "true" : "false"}
                            onClick={() => setSelected(selected() === id ? undefined : id)}
                          >
                            <span>⠿</span>
                            {def?.name}
                          </button>
                          <button
                            {...stylex.attrs(common.button)}
                            type="button"
                            onClick={() => move(id, -1)}
                            aria-label={`Move ${def?.name} up`}
                          >
                            ↑
                          </button>
                          <button
                            {...stylex.attrs(common.button)}
                            type="button"
                            onClick={() => move(id, 1)}
                            aria-label={`Move ${def?.name} down`}
                          >
                            ↓
                          </button>
                        </div>
                        <Show when={component().hidden}>
                          <div {...stylex.attrs(styles.componentStatus)}>
                            <span {...stylex.attrs(common.badge)}>Hidden</span>
                            <button
                              {...stylex.attrs(common.button)}
                              type="button"
                              disabled={!!busy()}
                              aria-label={`Show ${def?.name} on live site`}
                              onClick={() => showComponent(id)}
                            >
                              Show on live site
                            </button>
                          </div>
                        </Show>
                        <Show when={!component().hidden && draft().published_revision != null}>
                          <div {...stylex.attrs(styles.componentStatus)}>
                            <button
                              {...stylex.attrs(common.button)}
                              type="button"
                              disabled={!!busy() || dirty()}
                              title={dirty() ? "Save the draft first" : undefined}
                              aria-label={`Unpublish ${def?.name}`}
                              onClick={() =>
                                act("unpublish-component", () =>
                                  p.onUnpublishComponent(draft(), id),
                                )
                              }
                            >
                              Unpublish component
                            </button>
                          </div>
                        </Show>
                        <Show when={selected() === id}>
                          <div {...stylex.attrs(styles.fields)}>
                            {componentFields(id)}
                            <button
                              {...stylex.attrs(common.button, common.danger)}
                              onClick={() => remove(id)}
                            >
                              Remove component
                            </button>
                          </div>
                        </Show>
                      </div>
                    );
                  }}
                </For>
                <select
                  {...stylex.attrs(common.control)}
                  aria-label={`Add to ${region.name}`}
                  value=""
                  onChange={(e) => {
                    add(region, e.currentTarget.value);
                    e.currentTarget.value = "";
                  }}
                >
                  <option value="">+ Add component</option>
                  <For
                    each={p.componentTypes.filter((c) =>
                      region.allowed_component_types.includes(c.id),
                    )}
                  >
                    {(c) => <option value={c.id}>{c.name}</option>}
                  </For>
                </select>
              </div>
            )}
          </For>
          <PageHistory
            page={draft()}
            expiry={p.expiry}
            onRestore={({ content }) => {
              // Keep the current path and aliases; saving checks the components against today's definitions.
              update({
                ...draft(),
                title: content.page.title,
                template_id: content.page.template_id,
                components: structuredClone(content.page.components),
                seo: structuredClone(content.page.seo),
                fields: structuredClone(content.page.fields ?? {}),
              });
              setSelected(content.page.components[0]?.id);
              setError("");
            }}
          />
        </aside>
        <Show
          when={p.appPreview}
          fallback={
            <PagePreview
              page={draft()}
              template={template()}
              pages={p.pages}
              componentTypes={p.componentTypes}
              media={p.media}
              items={items()}
              selected={selected()}
              onSelect={selectOnCanvas}
              visible={experience()}
            />
          }
        >
          <AppPreview
            page={draft()}
            items={items()}
            itemTypes={p.shared.types}
            itemSaves={itemSaves()}
            dirty={unsaved()}
            componentTypes={p.componentTypes}
            selected={selected()}
            onSelect={setSelected}
            onEdit={changeField}
            onEditItem={changeItem}
            onAction={actOnPage}
            onMove={drop}
            regionsFor={regionsFor}
            onPreview={(page) => p.onPreview(page, true)}
            visible={experience()}
          />
        </Show>
        <Show when={panelOpen()}>
          <section {...stylex.attrs(styles.panel)} aria-label="Settings">
            <div {...stylex.attrs(styles.panelHead)}>
              <h3 {...stylex.attrs(styles.sideHeading)}>
                {selectedDefinition()?.name ?? "Page"} settings
              </h3>
              <button {...stylex.attrs(common.button)} onClick={() => setPanel(false)}>
                Close
              </button>
            </div>
            <Show
              when={selectedDefinition()}
              fallback={
                <Show
                  when={template()?.fields?.length}
                  fallback={
                    <p {...stylex.attrs(common.muted)}>
                      This page's template has no page fields. Click a component to see its
                      settings.
                    </p>
                  }
                >
                  {pageFieldInputs()}
                </Show>
              }
            >
              <For each={[selected()!]}>{(id) => componentFields(id)}</For>
            </Show>
          </section>
        </Show>
      </div>
      <footer {...stylex.attrs(styles.footer)}>
        <span role="status">
          {busy()
            ? "Working…"
            : blocked()
              ? `Not saved. ${blocked()!.label}: ${blocked()!.message}`
              : dirty()
                ? `Editing revision ${draft().revision}`
                : `Saved draft · Revision ${draft().revision}`}
        </span>
        <span>Draft changes are private until published.</span>
      </footer>
      <MediaPicker
        label={choosing()?.kind === "file" ? "File" : "Image"}
        kind={choosing()?.kind === "file" ? "file" : "media"}
        value={choosing()?.value ?? ""}
        media={p.media}
        open={!!choosing()}
        onClose={() => setChoosing()}
        onChoose={({ id }) => {
          const target = choosing();
          if (target?.item) changeItem(target.item, target.field, id);
          else if (target?.component) changeField(target.component, target.field, id);
        }}
        onUploaded={p.onMediaUploaded}
      />
      <dialog
        ref={(element) => {
          addDialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="add-heading"
        onClose={() => setAdding()}
      >
        <h2 id="add-heading" {...stylex.attrs(common.heading)}>
          Add a component
        </h2>
        <For
          each={
            adding()
              ? template()?.regions.filter((r) => (adding()!.region ?? r.name) === r.name)
              : []
          }
        >
          {(region) => (
            <div role="group" aria-label={region.name}>
              <p {...stylex.attrs(common.muted)}>
                {adding()?.after ? "Below the selected component" : `At the end of ${region.name}`}
              </p>
              <For
                each={p.componentTypes.filter((c) => region.allowed_component_types.includes(c.id))}
              >
                {(componentType) => (
                  <button
                    {...stylex.attrs(common.button, styles.componentChoice)}
                    onClick={() => {
                      add(region, componentType.id, adding()?.after);
                      addDialog.close();
                    }}
                  >
                    <strong>{componentType.name}</strong>
                    <span {...stylex.attrs(common.muted)}>{componentType.description}</span>
                  </button>
                )}
              </For>
            </div>
          )}
        </For>
        <div {...stylex.attrs(styles.actions, styles.review)}>
          <button {...stylex.attrs(common.button)} onClick={() => addDialog.close()}>
            Cancel
          </button>
        </div>
      </dialog>
      <dialog
        ref={(element) => {
          publishDialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="publish-heading"
        onCancel={(e) => {
          if (busy()) e.preventDefault();
        }}
      >
        <h2 id="publish-heading" {...stylex.attrs(common.heading)}>
          {mode() === "submit"
            ? `Submit ${draft().title} for review?`
            : `Publish ${draft().title}?`}
        </h2>
        <WhenField
          name="publish-at"
          legend="When should it go live?"
          otherwise={mode() === "submit" ? "As soon as it is approved" : "Now"}
          label="Publish at"
          hint={
            mode() === "submit"
              ? "Approval schedules this revision for that time."
              : "This saved revision goes live then; later edits stay in the draft."
          }
          value={publishAt()}
          initial={daysAhead(1)}
          disabled={!!busy()}
          onChange={(value) => {
            setPublishAt(value);
            setError("");
          }}
        />
        <WhenField
          name="publish-expiry"
          legend="When should it expire?"
          otherwise={keptExpiry() ? `Keep ${formatTime(keptExpiry()!)}` : "Never"}
          label="Unpublish at"
          hint="The page goes offline by itself then."
          value={unpublishAt()}
          initial={daysAhead(30)}
          disabled={!!busy()}
          onChange={(value) => {
            setUnpublishAt(value);
            setError("");
          }}
        />
        <dl {...stylex.attrs(styles.metadata)}>
          <dt>URL</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>{draft().slug}</dd>
          <dt>Template</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>{template()?.name}</dd>
          <dt>Saved draft revision</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>{draft().revision}</dd>
          <dt>Currently live revision</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>
            {draft().published_revision ?? "Not published"}
          </dd>
        </dl>
        <NotLiveNotice ids={pageItems(draft(), p.templates, p.componentTypes)} items={items()} />
        <Show when={dirty()}>
          <p {...stylex.attrs(common.muted)}>
            Unsaved changes will be saved as a new revision first.
          </p>
        </Show>
        <div {...stylex.attrs(common.notice)}>
          <strong>This page only</strong>
          <p>
            {draft().title} at {draft().slug} will go live
            {mode() === "submit" ? " once approved" : ""}. Child pages will not be published.
          </p>
          <p>The page, its template and its component types are published together.</p>
        </div>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Page editor: publish dialog" />
        </Show>
        <div {...stylex.attrs(styles.actions, styles.review)}>
          <button
            {...stylex.attrs(common.button)}
            disabled={!!busy()}
            onClick={() => publishDialog.close()}
          >
            Cancel
          </button>
          <button
            {...stylex.attrs(common.button, common.primary)}
            disabled={!!busy()}
            onClick={() => void publish()}
          >
            {busy()
              ? "Working…"
              : mode() === "submit"
                ? dirty()
                  ? "Save and submit"
                  : "Submit page"
                : publishAt() !== undefined
                  ? dirty()
                    ? "Save and schedule"
                    : "Schedule publication"
                  : dirty()
                    ? "Save and publish"
                    : "Publish page"}
          </button>
        </div>
      </dialog>
      <dialog
        ref={(element) => {
          unpublishDialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="unpublish-heading"
        onCancel={(e) => {
          if (busy()) e.preventDefault();
        }}
      >
        <h2 id="unpublish-heading" {...stylex.attrs(common.heading)}>
          Unpublish {draft().title}?
        </h2>
        <WhenField
          name="unpublish-at"
          legend="When should it go offline?"
          otherwise="Now"
          label="Unpublish at"
          hint={
            p.expiry && !p.canCancelSchedule
              ? "You can bring the expiry forward. Only administrators and reviewers can postpone or remove it."
              : "The page expires then and goes offline by itself."
          }
          value={unpublishAt()}
          initial={daysAhead(30)}
          disabled={!!busy()}
          onChange={(value) => {
            setUnpublishAt(value);
            setError("");
          }}
        />
        <div {...stylex.attrs(common.notice)}>
          <p>
            {draft().title} and its aliases go offline{" "}
            {unpublishAt() === undefined
              ? "now. Any scheduled publication is cancelled."
              : "at that time. Any scheduled publication stays."}
          </p>
          <p>The draft is kept, so you can publish it again later. Child pages stay published.</p>
        </div>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Page editor: unpublish dialog" />
        </Show>
        <div {...stylex.attrs(styles.actions, styles.review)}>
          <button
            {...stylex.attrs(common.button)}
            disabled={!!busy()}
            onClick={() => unpublishDialog.close()}
          >
            Cancel
          </button>
          <button
            {...stylex.attrs(
              common.button,
              unpublishAt() === undefined ? common.danger : common.primary,
            )}
            disabled={!!busy()}
            onClick={() => void unpublish()}
          >
            {busy() ? "Working…" : unpublishAt() === undefined ? "Unpublish page" : "Set expiry"}
          </button>
        </div>
      </dialog>
    </section>
  );
}
