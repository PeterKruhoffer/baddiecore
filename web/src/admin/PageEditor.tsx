import { createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type {
  Audience,
  Component,
  ComponentType,
  FieldKind,
  FieldValue,
  Item,
  Media,
  MemberGroup,
  MediaId,
  Page,
  PageSummary,
  ReviewSummary,
  PageDelivery,
  PreviewCheck,
  PreviewLink,
  Schedule,
  Expiry,
  Template,
} from "../types";
import { formatTime, localInputSeconds, localInputValue, timeZone } from "../lib/time";
import { chosenSeconds, daysAhead, WhenField } from "./WhenField";
import { PagePreview } from "./PagePreview";
import { LinkForm, type Link } from "./LinkForm";
import { PreviewWidths } from "./PreviewWidths";
import { AppPreview, type PageAction } from "./AppPreview";
import { common } from "../common.stylex";
import { AudienceBadge, AudienceChange, AudienceField, ShownToField } from "./Audience";
import { ErrorAlert } from "./ErrorAlert";
import { MovePage } from "./MovePage";
import { FieldInput } from "./FieldInput";
import { MessageField } from "./MessageField";
import { PlaceholderNotice } from "./PlaceholderNotice";
import { NotLiveNotice, type SharedContent } from "./ItemField";
import { fieldIssues, itemIssues, type FieldIssue } from "./fieldIssues";
import { ApiError } from "../lib/api";
import { errorMessage } from "../lib/resource";
import { MediaField, MediaPicker } from "./MediaPicker";
import { Picker } from "./Picker";
import {
  audienceLabel,
  shownToLabel,
  emptyFields,
  itemPageFields,
  ownPageFields,
  pageFields,
  pageItems,
  setField,
  setItemField,
  setPageField,
  secondHalf,
  starterFields,
} from "../lib/fields";
import {
  componentsIn,
  countIn,
  hasVersions,
  neverShown,
  versionsOf,
  hasRoom,
  placeKey,
  placesFor,
  placesOf,
  without,
  type Place,
} from "../lib/components";
import {
  canRead,
  isPersonalized,
  previewQuery,
  readerOf,
  type Visitor,
  visitorLabel,
} from "../lib/visitors";
import { PageHistory } from "./PageHistory";
import { SiteFrame } from "./SiteFrame";
import { ForVisitor, VisitorChoice } from "./VisitorChoice";
import { createSiteDelivery, SiteDeliveryLine, SiteDeliveryProblem } from "./SiteDelivery";
const styles = stylex.create({
  editor: {
    height: { default: "100%", "@media (max-width: 1050px)": "auto" },
    minHeight: "100%",
    display: "flex",
    flexDirection: "column",
  },
  // Neither row may wrap in a wide window: what they say changes while an editor types on the
  // page below, and a second line would push that page down.
  head: {
    backgroundColor: "var(--paper)",
    display: "grid",
    gap: 4,
    padding: "10px 22px 8px",
  },
  headRow: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "center",
    gap: 16,
    minWidth: 0,
    flexWrap: "wrap",
  },
  bareInput: {
    borderWidth: 0,
    backgroundColor: "transparent",
    padding: 0,
    boxShadow: { default: "none", ":focus": "none" },
  },
  titleBox: { flex: "1 1 320px", minWidth: 0 },
  title: { height: 36, fontSize: 24, fontWeight: 650, textOverflow: "ellipsis" },
  // A headline that is still too long to fit is read in the title's tooltip.
  longTitle: { fontSize: 18 },
  longerTitle: { fontSize: 15 },
  // Two lines of this are as high as the buttons beside it, so news about the site moves nothing.
  where: {
    display: "flex",
    flexWrap: "wrap",
    gap: "0 12px",
    alignItems: "baseline",
    flex: "1 1 240px",
    minWidth: 0,
  },
  slug: {
    fontSize: 12,
    color: "var(--muted)",
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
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
  componentMain: {
    flex: 1,
    textAlign: "left",
    backgroundColor: "color-mix(in srgb, var(--level) 9%, var(--paper))",
  },
  component: {
    margin: "10px 0",
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderLeftWidth: 4,
    borderLeftColor: "var(--level)",
    borderRadius: "var(--radius)",
    overflow: "hidden",
  },
  selectedComponent: { borderColor: "var(--accent)" },
  fields: { padding: "4px 16px 14px" },
  inside: { padding: "0 8px 0 14px" },
  settings: {
    backgroundColor: "var(--paper)",
    padding: 14,
    borderRadius: "var(--radius)",
    marginBottom: 20,
  },
  summary: { cursor: "pointer", fontWeight: 600 },
  tabs: {
    display: "flex",
    flexWrap: { default: null, "@media (max-width: 1050px)": "wrap" },
    alignItems: "center",
    gap: 6,
    backgroundColor: "var(--paper)",
    padding: "0 22px 10px",
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
    flexShrink: 0,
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
  // The margin makes up for the steps' padding, so the bar stays as tall as without a path.
  path: { display: "flex", flexWrap: "wrap", alignItems: "center", gap: 6, margin: "-4px 0" },
  step: {
    borderWidth: 0,
    borderBottomWidth: 3,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--level)",
    backgroundColor: { default: "transparent", ":hover": "var(--row-hover)" },
    color: "var(--muted)",
    cursor: "pointer",
    padding: "1px 4px",
  },
  stepSelected: { color: "var(--ink)" },
  metadata: { display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14, margin: "24px 0" },
  metadataValue: { margin: 0, overflowWrap: "anywhere" },
  review: { marginTop: 16 },
  componentStatus: { display: "flex", alignItems: "center", gap: 6, padding: "6px 8px" },
  pathHelp: { fontSize: 12, lineHeight: 1.45, color: "var(--muted)" },
  pathPreview: { overflowWrap: "anywhere", color: "var(--accent)" },
  besidePanel: { gridTemplateColumns: "minmax(0, 1fr) min(380px, 45%)" },
  // As wide as the text it replaces, so the page below stays put while someone types.
  notSaved: { padding: "9px 6px", color: "var(--danger)", borderColor: "var(--danger)" },
  saveState: { fontSize: 12, color: "var(--muted)", minWidth: 84, textAlign: "right" },
  tools: { display: "flex", gap: 6, marginLeft: 12, minWidth: 0 },
  // The label names the selected component, so its length changes with every click.
  settingsButton: {
    minWidth: 0,
    maxWidth: 220,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
  panel: {
    overflow: "auto",
    padding: "16px 20px",
    backgroundColor: "var(--paper)",
    borderLeftWidth: 1,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
  },
  view: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "flex-end",
    gap: "6px 16px",
    // Takes what the page tools leave, and wraps itself before their labels do.
    flex: { default: "1 1 0", "@media (max-width: 1050px)": "1 1 100%" },
    minWidth: 0,
  },
  asVisitor: {
    display: "grid",
    gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
    backgroundColor: "var(--surface)",
    overflow: "hidden",
    minHeight: { default: null, "@media (max-width: 1050px)": "80vh" },
  },
  waiting: { gridArea: "1 / 1", padding: 24 },
  shownTo: { marginLeft: 10, fontWeight: 400, color: "var(--muted)" },
  panelHead: { display: "flex", justifyContent: "space-between", alignItems: "center" },
});
type Props = {
  page: Page;
  previouslyPublished: boolean;
  /** Who can read the live version, unless that is everyone. */
  liveAudience?: Audience;
  /** The groups that pages and components can be for. */
  memberGroups: MemberGroup[];
  initialComponentId?: string;
  pages: PageSummary[];
  templates: Template[];
  componentTypes: ComponentType[];
  media: Media[];
  shared: SharedContent;
  onMediaUploaded: () => Promise<void>;
  isAdmin: boolean;
  paths: string[];
  review?: ReviewSummary;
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
  onSubmit: (p: Page, message: string, publishAt?: number, unpublishAt?: number) => Promise<Page>;
  /** As one visitor, or with `edit` all versions and drafts of shared items, for the canvas only. */
  onPreview: (p: Page, as?: Visitor | "edit") => Promise<PreviewLink>;
  /** Finds out why the app's preview does not show. */
  onCheckPreview: (p: Page) => Promise<PreviewCheck>;
  /** Edit on the app's own page in a frame instead of the built-in renderer's preview. */
  appPreview: boolean;
  /** Whether readers see the page on a site of the customer's own. */
  connected: boolean;
  /** The latest webhook about this page. */
  onDelivery: () => Promise<PageDelivery>;
  /** Opens the webhook log, for administrators. */
  onWebhooks?: () => void;
  onDelete: (p: Page) => Promise<void>;
  /** Follows a move that has already happened, of this page and those below it. */
  onMoved: (p: Page) => Promise<void>;
  onDirty: (dirty: boolean) => void;
};
/** The content before an edit, so it can be undone: this page's, or that of a shared item on it. */
type Step = { page: Page } | { item: Item };
export function PageEditor(p: Props) {
  // The editor is remounted per page, so it seeds its draft from props once.
  const page = untrack(() => structuredClone(p.page));
  const [draft, setDraft] = createSignal(page);
  const [aliasesText, setAliasesText] = createSignal((page.aliases ?? []).join("\n"));
  const [selected, setSelected] = createSignal<string | undefined>(
    untrack(() => p.initialComponentId ?? (p.appPreview ? undefined : page.components[0]?.id)),
  );
  const [experience, setExperience] = createSignal(untrack(() => p.appPreview));
  const [width, setWidth] = createSignal(0);
  /** Whom the canvas shows the page as. It only shows then; without anyone it has every version. */
  const [visitor, setVisitor] = createSignal<Visitor>();
  /** Whether visitors can differ in what they get, so that choosing one makes sense. */
  const differs = () =>
    p.memberGroups.length > 0 ||
    draft().audience !== "public" ||
    isPersonalized(draft().components);
  const [busy, setBusy] = createSignal("");
  const [error, setError] = createSignal("");
  const [dirty, setDirty] = createSignal(false);
  /** The link to the app and whom it shows the page as. It has no link until that arrives. */
  const [preview, setPreview] = createSignal<{ as?: Visitor; link?: PreviewLink }>();
  const [mode, setMode] = createSignal<"publish" | "submit">("publish");
  const [toReviewer, setToReviewer] = createSignal("");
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
  let added: string | undefined;
  /** Asks what to add: below a component or inside it, in one region, or anywhere on the page. */
  const [adding, setAdding] = createSignal<{ place?: string; after?: string }>();
  /** The media or file field on the page that the picker is choosing for. */
  const [choosing, setChoosing] = createSignal<{
    component?: string;
    item?: string;
    field: string;
    value: string;
    kind: FieldKind;
  }>();
  /** The link on the page that the link form is open for. */
  const [linking, setLinking] = createSignal<{ link?: Link }>();
  const [saving, setSaving] = createSignal(false);
  const [past, setPast] = createSignal<Step[]>([]);
  const [future, setFuture] = createSignal<Step[]>([]);
  /** Shared items edited on the page and not saved yet, by ID. */
  const [itemEdits, setItemEdits] = createSignal<Record<string, Item>>({});
  const [itemSaves, setItemSaves] = createSignal(0);
  const items = createMemo(() => p.shared.items.map((item) => itemEdits()[item.id] ?? item));
  const typeOf = (item: Item) => p.shared.types.find((type) => type.id === item.type_id);
  const site = untrack(() => createSiteDelivery(() => p.onDelivery(), p.previouslyPublished));
  const unsaved = () => dirty() || Object.keys(itemEdits()).length > 0;
  let publishDialog!: HTMLDialogElement;
  let linkDialog!: HTMLDialogElement;
  /** What the link form ended with; closing it otherwise leaves the text as it was. */
  let linkAnswer: Link | null | undefined;
  let answerLink!: (link?: Link | null) => void;
  let unpublishDialog!: HTMLDialogElement;
  /** The schedule that is still to come. */
  const planned = () =>
    p.schedule && !p.schedule.error && p.schedule.publish_at * 1000 > Date.now()
      ? p.schedule
      : undefined;
  const changedSince = (schedule: Schedule) => dirty() || schedule.revision !== draft().revision;
  const inputTime = (seconds?: number | null) =>
    seconds ? localInputValue(new Date(seconds * 1000)) : undefined;
  function openDialog(value: "publish" | "submit") {
    setMode(value);
    // A schedule keeps its time unless someone chooses another, so nothing goes live early.
    const { publish_at, unpublish_at } = (value === "publish" && planned()) || {};
    setPublishAt(inputTime(publish_at));
    setUnpublishAt(inputTime(unpublish_at));
    setError("");
    publishDialog.showModal();
  }
  function openUnpublish() {
    setUnpublishAt(inputTime(p.expiry?.unpublish_at));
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
  const onPage = () => p.appPreview && experience();
  const panelOpen = () => onPage() && panel() && !visitor();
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
    const { title, template_id, components, seo, fields, audience } = before.page;
    setTo([...to, { page: draft() }]);
    apply({ ...draft(), title, template_id, components, seo, fields, audience });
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
        setError(`${sent.name}: ${errorMessage(e)}`);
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
      setError(errorMessage(e));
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
  /** Every region on the page, with those inside its components. */
  const places = createMemo(() => placesOf(draft().components, template(), p.componentTypes));
  /** The components that publishing would include. */
  const shown = createMemo(
    () => new Set(without(draft().components, (b) => b.hidden === true).map((b) => b.id)),
  );
  function add({ region, parent }: Place, id: string, after?: string) {
    if (countIn(draft().components, region.name, parent) >= region.max_components)
      return setError(`${region.name} allows up to ${region.max_components} components.`);
    const def = p.componentTypes.find((c) => c.id === id);
    if (!def || !region.allowed_component_types.includes(id))
      return setError("That component is not allowed in this region.");
    const component: Component = {
      id: crypto.randomUUID(),
      type_id: id,
      region: region.name,
      ...(parent && { parent }),
      fields: onPage() ? starterFields(def.fields) : emptyFields(def.fields),
    };
    const list = [...draft().components];
    const at = list.findIndex((b) => b.id === after);
    list.splice(at < 0 ? list.length : at + 1, 0, component);
    update({ ...draft(), components: list });
    setSelected(component.id);
    setError("");
    added = component.id;
  }
  /**
   * Adds a copy for members, above the versions for all members and everyone else, which would
   * otherwise take the visitors of any group that the editor chooses for it.
   */
  function addVersion(id: string) {
    lastEdit = 0; // its own step to undo
    const copy = crypto.randomUUID();
    const list = [...draft().components];
    const component = list.find((c) => c.id === id);
    if (!component) return;
    const version_of = versionsOf(component);
    const same = list.filter((c) => versionsOf(c) === version_of);
    const below = same.find((c) => !c.shown_to || c.shown_to === "members");
    const at = below ? list.indexOf(below) : list.indexOf(same[same.length - 1]) + 1;
    list.splice(at, 0, { ...component, id: copy, shown_to: "members", version_of });
    update({ ...draft(), components: list });
    setSelected(copy);
    setError("");
  }
  /** Puts the second part of a component's rich text in a component of its own below it. */
  function split(id: string, field: string, [before, after]: [string, string]) {
    const component = draft().components.find((b) => b.id === id);
    const def = p.componentTypes.find((c) => c.id === component?.type_id);
    if (!component || !def || !hasRoom(component, draft().components, places())) return;
    lastEdit = 0; // its own step to undo
    update({
      ...draft(),
      components: draft().components.flatMap((b) =>
        b !== component
          ? [b]
          : [
              { ...b, fields: { ...b.fields, [field]: before } },
              {
                ...b,
                id: crypto.randomUUID(),
                // As another version, visitors would never get it beside the first part.
                version_of: undefined,
                fields: secondHalf(def.fields, b.fields, field, after),
              },
            ],
      ),
    });
    // The upper one stays selected, so what is added next lands in between.
    setSelected(id);
    setError("");
  }
  /** Lets an editor type in the component they just added. */
  function focusAdded() {
    const id = added;
    added = undefined;
    if (!id) return;
    if (experience()) {
      // The page cannot show a component that is not saved, so what it still needs comes first.
      const missing = fieldIssues(draft(), template(), p.componentTypes).find(
        (issue) => issue.component === id,
      );
      if (missing) showField(missing);
      return;
    }
    const row = document.querySelector(`[data-component-id="${id}"]`);
    if (!row) return;
    row.scrollIntoView({ block: "center" });
    const field = "[data-field-path] :is(input,textarea,select,[contenteditable=true],button)";
    (row.querySelector<HTMLElement>(field) ?? row.querySelector("button"))?.focus();
  }
  /** The places that the add dialog offers. */
  const offered = createMemo(() => {
    const to = adding();
    if (!to) return [];
    if (to.place) return places().filter(({ key }) => key === to.place);
    const after = draft().components.find((b) => b.id === to.after);
    if (!after) return places().filter(({ parent }) => !parent);
    const own = placeKey(after);
    return places().filter(({ key, parent }) => key === own || parent === after.id);
  });
  /** What can be added there: each component once for every place that allows it. */
  const additions = createMemo(() =>
    offered().flatMap((place) => {
      // Only the component's own region puts the new one below it; its others are inside it.
      const after = adding()?.after !== place.parent ? adding()?.after : undefined;
      return p.componentTypes
        .filter((c) => place.region.allowed_component_types.includes(c.id))
        .map((c) => ({
          id: JSON.stringify([place.key, c.id]),
          title: c.name,
          detail: c.description,
          group: after ? "Below the selected component" : `At the end of ${place.label}`,
          add: () => add(place, c.id, after),
        }));
    }),
  );
  /** Runs a tool the editor used on the page. */
  function actOnPage({ action, component, item, page, region, field, link, halves }: PageAction) {
    lastEdit = 0; // each tool is its own step to undo
    if (action === "undo") return undo();
    if (action === "redo") return redo();
    if (action === "link") {
      setLinking({ link });
      return linkDialog.showModal();
    }
    if (page) {
      if (action === "settings") {
        setSelected(undefined);
        return setPanel(true);
      }
      const target = field && ownPageFields(draft(), template())[field];
      if ((action === "image" || action === "file") && target)
        setChoosing({ field, value: target.value, kind: target.kind });
      return;
    }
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
    if (region) return setAdding({ place: region });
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
        return setAdding({ after: component });
      case "settings":
        return setPanel(true);
      case "split":
        return field && halves && split(component, field, halves);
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
    const component = draft().components.find((b) => b.id === id);
    if (!component) return;
    const own = placeKey(component);
    const indexes = draft()
        .components.map((b, i) => (placeKey(b) === own ? i : -1))
        .filter((i) => i >= 0),
      at = indexes.findIndex((i) => draft().components[i].id === id),
      swap = indexes[at + delta];
    if (swap === undefined) return;
    const copy = [...draft().components],
      from = indexes[at];
    [copy[from], copy[swap]] = [copy[swap], copy[from]];
    update({ ...draft(), components: copy });
  }
  /** Puts a dragged component before or after another one, or last in the region with a key. */
  function drop(id: string, to: { target: string; after: boolean } | { region: string }) {
    const component = draft().components.find((b) => b.id === id);
    const target = "target" in to && draft().components.find((b) => b.id === to.target);
    const key = "region" in to ? to.region : target && placeKey(target);
    if (!component || !key || (target && target.id === id)) return;
    const place = placesFor(component, draft().components, places()).find((x) => x.key === key);
    if (!place) {
      const label = places().find((x) => x.key === key)?.label ?? "that region";
      return setError(
        hasVersions(component, draft().components)
          ? "That component has versions for other visitors, and they all stay in the same region."
          : `That component is not allowed in ${label}, or ${label} is full or too deep.`,
      );
    }
    const { parent: _, ...moved } = component;
    const list = draft().components.filter((b) => b.id !== id);
    const at =
      "target" in to ? list.findIndex((b) => b.id === to.target) + (to.after ? 1 : 0) : list.length;
    list.splice(at, 0, {
      ...moved,
      region: place.region.name,
      ...(place.parent && { parent: place.parent }),
    });
    const order = (all: Component[]) =>
      all
        .filter((b) => placeKey(b) === key)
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
    const component = draft().components.find((b) => b.id === id);
    const beside = component
      ? componentsIn(draft().components, component.region, component.parent)
      : [];
    const at = beside.findIndex((b) => b.id === id);
    update({ ...draft(), components: without(draft().components, (b) => b.id === id) });
    // On the page, the next one is selected, so work goes on from there by keyboard.
    setSelected(
      onPage() ? ((beside[at + 1] ?? beside[at - 1])?.id ?? component?.parent) : undefined,
    );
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
      setError(errorMessage(e));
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
            ? p.onSubmit(saved, toReviewer(), at, expiry)
            : at !== undefined
              ? p.onSchedule(saved, at, expiry)
              : p.onPublish(saved, expiry)),
        ),
      );
      if (!submit && at === undefined) site.changed();
      publishDialog.close();
      setToReviewer("");
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy("");
    }
  }
  /** Saves pending edits, since the app previews the saved draft. */
  async function openPreview(
    as = differs() ? (visitor() ?? readerOf(draft().audience)) : undefined,
  ) {
    // The link for the visitor before must not stand beside the name of this one.
    setPreview({ as });
    await settle();
    setBusy("preview");
    setError("");
    try {
      if (dirty()) {
        setDraft(structuredClone(await saveDraft()));
        setDirty(false);
        p.onDirty(false);
      }
      setPreview({ as, link: await p.onPreview(draft(), as) });
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy("");
    }
  }
  async function cancelSchedule() {
    setBusy("cancel");
    setError("");
    try {
      await p.onCancelSchedule(draft());
    } catch (e) {
      setError(errorMessage(e));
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
      setError(errorMessage(e));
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
      site.changed();
      unpublishDialog.close();
    } catch (e) {
      setError(errorMessage(e));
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
    if (
      !confirm(
        `Move ${draft().title} to the trash? A live page goes offline at once. Administrators can restore it.`,
      )
    )
      return;
    setBusy("delete");
    setError("");
    try {
      await p.onDelete(draft());
    } catch (e) {
      setError(errorMessage(e));
      setBusy("");
    }
  }
  function changePageField(name: string, value: FieldValue | undefined) {
    const fields = { ...draft().fields };
    if (value === undefined) delete fields[name];
    else fields[name] = value;
    update({ ...draft(), fields });
  }
  /** Changes a page field, a field in one of its entries, or the title from the page itself. */
  const changeOnPage = (path: string, value: string) =>
    update(setPageField(draft(), template(), path, value));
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
  const shownToField = (id: string) => {
    const component = () => draft().components.find((c) => c.id === id);
    return (
      <Show when={component()}>
        {(component) => (
          <ShownToField
            shownTo={component().shown_to}
            groups={p.memberGroups}
            versions={hasVersions(component(), draft().components)}
            never={neverShown(component(), draft().components)}
            onChange={(shown_to) =>
              update({
                ...draft(),
                components: draft().components.map((c) => (c.id === id ? { ...c, shown_to } : c)),
              })
            }
            onAddVersion={() => addVersion(id)}
          />
        )}
      </Show>
    );
  };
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
          onSplit={
            hasRoom(
              draft().components.find((b) => b.id === id),
              draft().components,
              places(),
            )
              ? (halves) => split(id, field.name, halves)
              : undefined
          }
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
  const audienceField = () => (
    <AudienceField
      page={draft()}
      live={p.liveAudience}
      ownSite={p.appPreview}
      groups={p.memberGroups}
      onChange={(audience) => update({ ...draft(), audience })}
    />
  );
  /** The regions of the page, or of one component, with their components and tools. */
  const structure = (parent?: string): JSX.Element => (
    // Rows follow keys, since every edit makes new places.
    <For
      each={places()
        .filter((place) => place.parent === parent)
        .map(({ key }) => key)}
    >
      {(key) => {
        const place = () => places().find((place) => place.key === key);
        const { region, label, level } = untrack(place)!;
        const inPlace = () => componentsIn(draft().components, region.name, parent);
        return (
          <div
            {...stylex.attrs(styles.region)}
            role="group"
            aria-label={label}
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.stopPropagation();
              if (dragged) drop(dragged, { region: key });
            }}
          >
            <div {...stylex.attrs(styles.between)}>
              <strong>{region.name}</strong>
              <small {...stylex.attrs(styles.small)}>
                {countIn(draft().components, region.name, parent)}/{region.max_components}
              </small>
            </div>
            <For each={inPlace().map((b) => b.id)}>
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
                    style={{ "--level": `var(--level-${level})` }}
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
                        onDrop={(e) => {
                          e.stopPropagation();
                          if (!dragged) return;
                          const ids = inPlace().map((b) => b.id);
                          const from = ids.indexOf(dragged);
                          drop(dragged, {
                            target: id,
                            after: from >= 0 && from < ids.indexOf(id),
                          });
                        }}
                        aria-expanded={selected() === id ? "true" : "false"}
                        onClick={() => setSelected(selected() === id ? undefined : id)}
                      >
                        <span>⠿</span>
                        {def?.name}
                        <Show
                          when={
                            component().shown_to || hasVersions(component(), draft().components)
                          }
                        >
                          <small {...stylex.attrs(styles.shownTo)}>
                            {shownToLabel(
                              component().shown_to,
                              p.memberGroups,
                              hasVersions(component(), draft().components),
                            )}
                            {neverShown(component(), draft().components) && " · nobody gets it"}
                          </small>
                        </Show>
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
                    <Show when={shown().has(id) && draft().published_revision != null}>
                      <div {...stylex.attrs(styles.componentStatus)}>
                        <button
                          {...stylex.attrs(common.button)}
                          type="button"
                          disabled={!!busy() || dirty()}
                          title={dirty() ? "Save the draft first" : undefined}
                          aria-label={`Unpublish ${def?.name}`}
                          onClick={() =>
                            act("unpublish-component", async () => {
                              const saved = await p.onUnpublishComponent(draft(), id);
                              site.changed();
                              return saved;
                            })
                          }
                        >
                          Unpublish component
                        </button>
                      </div>
                    </Show>
                    <Show when={selected() === id}>
                      <div {...stylex.attrs(styles.fields)}>
                        {shownToField(id)}
                        {componentFields(id)}
                        <button
                          {...stylex.attrs(common.button, common.danger)}
                          onClick={() => remove(id)}
                        >
                          Remove component
                          {draft().components.some((b) => b.parent === id)
                            ? " and what is inside"
                            : ""}
                        </button>
                      </div>
                    </Show>
                    <Show when={places().some((place) => place.parent === id)}>
                      <div {...stylex.attrs(styles.inside)}>{structure(id)}</div>
                    </Show>
                  </div>
                );
              }}
            </For>
            <button
              {...stylex.attrs(common.button)}
              type="button"
              aria-label={`Add component to ${label}`}
              onClick={() => setAdding({ place: place()!.key })}
            >
              + Add component
            </button>
          </div>
        );
      }}
    </For>
  );
  /** The selected component and those it is inside, outermost first. */
  const path = createMemo(() => {
    const found: { id: string; name: string }[] = [];
    let at = draft().components.find((b) => b.id === selected());
    while (at) {
      const { id, type_id, parent } = at;
      found.unshift({ id, name: p.componentTypes.find((c) => c.id === type_id)?.name ?? type_id });
      at = draft().components.find((b) => b.id === parent);
    }
    return found;
  });
  const selectedDefinition = () => {
    const component = draft().components.find((b) => b.id === selected());
    return component && p.componentTypes.find((c) => c.id === component.type_id);
  };
  return (
    <section {...stylex.attrs(styles.editor)}>
      <header {...stylex.attrs(styles.head)}>
        <div {...stylex.attrs(styles.headRow)}>
          <div {...stylex.attrs(styles.titleBox)}>
            <input
              {...stylex.attrs(
                common.control,
                styles.bareInput,
                styles.title,
                draft().title.length > 50 && styles.longTitle,
                draft().title.length > 75 && styles.longerTitle,
              )}
              aria-label="Page title"
              title={draft().title}
              data-field-path="title"
              aria-invalid={message("title") ? "true" : "false"}
              disabled={!!busy()}
              value={draft().title}
              onInput={(e) => update({ ...draft(), title: e.currentTarget.value })}
            />
            <Show when={message("title")}>
              {(text) => <small class="field-error">{text()}</small>}
            </Show>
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
            <AudienceBadge
              page={draft()}
              live={p.liveAudience}
              personalized={isPersonalized(draft().components)}
            />
            <Show
              when={onPage() && !error()}
              fallback={
                <>
                  <Show when={dirty()}>
                    <span {...stylex.attrs(common.badge)} role="status" data-status="unsaved">
                      Unsaved changes
                    </span>
                  </Show>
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
          </div>
        </div>
        <div {...stylex.attrs(styles.headRow)}>
          <div {...stylex.attrs(styles.where)}>
            <code {...stylex.attrs(styles.slug)} title={draft().slug}>
              {draft().slug}
            </code>
            <SiteDeliveryLine site={site} connected={p.connected} />
          </div>
          <div {...stylex.attrs(styles.actions)}>
            <Show when={!onPage() || error()}>
              <button
                {...stylex.attrs(common.button)}
                disabled={!!busy()}
                onClick={() => act("save", saveDraft)}
              >
                {busy() === "save" ? "Saving…" : "Save draft"}
              </button>
            </Show>
            <PageHistory
              page={draft()}
              expiry={p.expiry}
              appPreview={p.appPreview}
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
            <button
              {...stylex.attrs(common.button)}
              disabled={!!busy()}
              title="Let your app show this draft before it goes live"
              onClick={() => void openPreview()}
            >
              {busy() === "preview" ? "Preparing…" : "Preview in app"}
            </button>
            <button
              {...stylex.attrs(common.button, !p.isAdmin && common.primary)}
              disabled={!!busy()}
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
                disabled={!!busy()}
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
        </div>
      </header>
      <div {...stylex.attrs(styles.tabs)} role="group" aria-label="Editing mode" data-editing-mode>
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
            <button
              {...stylex.attrs(common.button)}
              disabled={!!visitor() || !past().length}
              onClick={undo}
            >
              Undo
            </button>
            <button
              {...stylex.attrs(common.button)}
              disabled={!!visitor() || !future().length}
              onClick={redo}
            >
              Redo
            </button>
            <button
              {...stylex.attrs(common.button)}
              disabled={!!visitor()}
              onClick={() => setAdding({ after: selected() })}
            >
              + Add component
            </button>
            <button
              {...stylex.attrs(
                common.button,
                styles.settingsButton,
                panelOpen() && common.selected,
              )}
              title={`${selectedDefinition()?.name ?? "Page"} settings`}
              disabled={!!visitor()}
              aria-expanded={panelOpen() ? "true" : "false"}
              onClick={() => setPanel(!panel())}
            >
              {selectedDefinition()?.name ?? "Page"} settings
            </button>
          </div>
        </Show>
        <Show when={experience()}>
          <div {...stylex.attrs(styles.view)}>
            <Show when={differs()}>
              <VisitorChoice
                all
                visitor={visitor()}
                groups={p.memberGroups}
                onChange={setVisitor}
              />
            </Show>
            <PreviewWidths width={width()} onChange={setWidth} />
          </div>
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
      <Show when={p.schedule}>
        {(schedule) => (
          <div
            class="review-strip"
            data-status={schedule().error || changedSince(schedule()) ? "failed" : undefined}
            role="status"
          >
            <strong>
              {schedule().error ? "Scheduled publication failed" : "Scheduled to publish"}
            </strong>
            <span>
              Revision {schedule().revision} goes live {formatTime(schedule().publish_at)}
              {schedule().unpublish_at
                ? ` and expires ${formatTime(schedule().unpublish_at!)}`
                : ""}
              .
            </span>
            {/* One of the two always shows, so the page does not move down with the first edit. */}
            <span>
              {schedule().error
                ? `${schedule().error} Schedule again or publish when it is resolved.`
                : changedSince(schedule())
                  ? "Later changes are not included until you schedule again."
                  : "Changes from now on are not included."}
            </span>
            <Show when={p.isAdmin}>
              <button
                {...stylex.attrs(common.button)}
                disabled={!!busy()}
                onClick={() => openDialog("publish")}
              >
                Change time
              </button>
            </Show>
            <Show when={p.canCancelSchedule}>
              <button
                {...stylex.attrs(common.button)}
                disabled={!!busy()}
                onClick={() => void cancelSchedule()}
              >
                {schedule().error ? "Dismiss" : "Cancel schedule"}
              </button>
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
      <SiteDeliveryProblem site={site} onWebhooks={p.onWebhooks} />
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
        {(shown) => (
          <div {...stylex.attrs(common.notice, styles.previewNotice)} role="status">
            <Show when={shown().as}>
              {(visitor) => (
                <VisitorChoice
                  visitor={visitor()}
                  groups={p.memberGroups}
                  disabled={!!busy()}
                  onChange={(as) => void openPreview(as)}
                />
              )}
            </Show>
            <Show
              when={canRead(shown().as ?? readerOf(draft().audience), draft().audience)}
              fallback={
                <span>
                  This page is not for {visitorLabel(shown().as!, p.memberGroups)}, so there is
                  nothing to open.
                </span>
              }
            >
              <Show
                when={shown().link}
                fallback={
                  <Show when={busy() !== "preview"} fallback={<span>Preparing the link…</span>}>
                    <span>The link could not be made.</span>
                    <button
                      {...stylex.attrs(common.button)}
                      disabled={!!busy()}
                      onClick={() => void openPreview(shown().as)}
                    >
                      Try again
                    </button>
                  </Show>
                }
              >
                {(link) => (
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
                          Shows saved changes. The link works until {formatTime(link().expires_at)}
                          <Show when={shown().as && shown().as !== "guests"}>
                            {" "}
                            and shows anyone who has it what is for members
                          </Show>
                          .
                        </span>
                      </>
                    )}
                  </Show>
                )}
              </Show>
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
          {audienceField()}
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
                onChange={(e) => changeTemplate(e.currentTarget.value)}
              >
                {/* Chosen on the option, because a reload of the templates replaces the options. */}
                <For each={p.templates}>
                  {(t) => (
                    <option value={t.id} selected={t.id === draft().template_id}>
                      {t.name}
                    </option>
                  )}
                </For>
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
              <p {...stylex.attrs(styles.pathHelp)}>
                <code {...stylex.attrs(styles.pathPreview)}>{draft().slug}</code>
              </p>
              <MovePage
                page={draft()}
                pages={p.pages}
                paths={p.paths}
                isAdmin={p.isAdmin}
                blocked={
                  busy() || saving() || unsaved() ? "Save your changes before you move" : undefined
                }
                onMoved={async (moved) => {
                  setDraft({
                    ...draft(),
                    slug: moved.slug,
                    aliases: moved.aliases,
                    revision: moved.revision,
                    published_revision: moved.published_revision,
                  });
                  setAliasesText((moved.aliases ?? []).join("\n"));
                  await p.onMoved(moved);
                }}
              />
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
          {structure()}
        </aside>
        <Show
          when={p.appPreview}
          fallback={
            <PagePreview
              page={draft()}
              visitor={visitor()}
              groups={p.memberGroups}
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
            template={template()}
            selected={selected()}
            onSelect={setSelected}
            onEdit={changeField}
            onEditItem={changeItem}
            onEditPage={changeOnPage}
            onAction={actOnPage}
            onMove={drop}
            places={places()}
            onPreview={(page) => p.onPreview(page, "edit")}
            onCheck={p.onCheckPreview}
            onForm={() => setExperience(false)}
            onLinkAnswer={(answer) => (answerLink = answer)}
            visible={experience() && !visitor()}
          />
          <Show when={experience() && visitor()}>
            {(visitor) => (
              <main aria-label="Page" {...stylex.attrs(styles.asVisitor)}>
                <ForVisitor visitor={visitor()} audience={draft().audience} groups={p.memberGroups}>
                  <Show
                    when={!unsaved()}
                    fallback={
                      <p {...stylex.attrs(common.muted, styles.waiting)} role="status">
                        {blocked()
                          ? `Not saved. ${blocked()!.label}: ${blocked()!.message}`
                          : "Saving the draft…"}
                      </p>
                    }
                  >
                    {/* A frame shows one version for one visitor, so another choice takes a new one. */}
                    <For each={[`${draft().revision}${previewQuery(visitor())}`]}>
                      {() => (
                        <SiteFrame
                          load={() => p.onPreview(draft(), visitor())}
                          title={`The page for ${visitorLabel(visitor(), p.memberGroups)}`}
                          shown
                          changed={[]}
                          onKey={() => {}}
                        />
                      )}
                    </For>
                  </Show>
                </ForVisitor>
              </main>
            )}
          </Show>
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
                <>
                  {audienceField()}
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
                </>
              }
            >
              <For each={[selected()!]}>
                {(id) => (
                  <>
                    {shownToField(id)}
                    {componentFields(id)}
                  </>
                )}
              </For>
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
        <Show
          when={experience() && !visitor() && path().length > 1}
          fallback={
            <span>
              {onPage() && visitor()
                ? "Choose All versions to edit on the page."
                : "Draft changes are private until published."}
            </span>
          }
        >
          <nav {...stylex.attrs(styles.path)} aria-label="Selected component">
            <For each={path()} keyed={(step) => step.id}>
              {(step, i) => (
                <>
                  <Show when={i() > 0}>
                    <span aria-hidden="true">›</span>
                  </Show>
                  <button
                    {...stylex.attrs(styles.step, step().id === selected() && styles.stepSelected)}
                    style={{ "--level": `var(--level-${i() + 1})` }}
                    type="button"
                    aria-current={step().id === selected() ? "true" : undefined}
                    onClick={() => setSelected(step().id)}
                  >
                    {step().name}
                  </button>
                </>
              )}
            </For>
          </nav>
        </Show>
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
          else if (target) changeOnPage(target.field, id);
        }}
        onUploaded={p.onMediaUploaded}
      />
      <dialog
        ref={(element) => {
          linkDialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-label="Edit link"
        onClose={() => {
          setLinking();
          answerLink(linkAnswer);
          linkAnswer = undefined;
        }}
      >
        <Show when={linking()}>
          {(open) => {
            const close = (answer?: Link | null) => {
              linkAnswer = answer;
              linkDialog.close();
            };
            return (
              <LinkForm
                link={open().link}
                pages={p.pages}
                media={p.media}
                onMediaUploaded={p.onMediaUploaded}
                onApply={close}
                onRemove={() => close(null)}
                onCancel={() => close()}
              />
            );
          }}
        </Show>
      </dialog>
      <Picker
        title="Add a component"
        searchLabel="Search components"
        empty="No component is allowed here."
        choices={additions()}
        open={!!adding()}
        onChoose={([id]) =>
          additions()
            .find((addition) => addition.id === id)
            ?.add()
        }
        onClose={() => {
          setAdding();
          // Closing gives the focus back to the button that opened the dialog, so this comes after.
          focusAdded();
        }}
      />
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
        <Show when={mode() === "submit"}>
          <MessageField value={toReviewer()} disabled={!!busy()} onChange={setToReviewer} />
        </Show>
        <Show when={mode() === "publish" && planned()}>
          {(schedule) => (
            <p {...stylex.attrs(common.notice)} role="status">
              Now set to go live {formatTime(schedule().publish_at)}.{" "}
              {publishAt() === undefined
                ? "Publishing now replaces that."
                : "Scheduling again uses the page as it is now, with all changes."}
            </p>
          )}
        </Show>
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
          <dt>Who can read it</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>
            {audienceLabel(draft().audience, p.memberGroups)}
          </dd>
          <dt>Template</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>{template()?.name}</dd>
          <dt>Saved draft revision</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>{draft().revision}</dd>
          <dt>Currently live revision</dt>
          <dd {...stylex.attrs(styles.metadataValue)}>
            {draft().published_revision ?? "Not published"}
          </dd>
        </dl>
        <AudienceChange
          audience={draft().audience}
          isLive={draft().published_revision !== null}
          live={p.liveAudience}
          groups={p.memberGroups}
        />
        <PlaceholderNotice components={draft().components} componentTypes={p.componentTypes} />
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
