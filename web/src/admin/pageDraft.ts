import { createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { ComponentType, Item, Page, Template } from "../types";
import { ApiError } from "../lib/api";
import { setItemField } from "../lib/fields";
import { errorMessage } from "../lib/resource";
import { fieldIssues, itemIssues } from "./fieldIssues";
import type { SharedContent } from "./ItemField";

/** The content before an edit, so it can be undone: this page's, or that of a shared item on it. */
type Step = { page: Page } | { item: Item };

/** Where a draft comes from and is saved to. */
export type DraftSource = {
  page: Page;
  templates: Template[];
  componentTypes: ComponentType[];
  shared: SharedContent;
  onSave: (p: Page) => Promise<Page>;
  /** Saves an edit made on the page, without reloading the workspace. */
  onAutosave: (p: Page) => Promise<Page>;
  /** Saves the draft of a shared item that was edited on the page. */
  onSaveItem: (item: Item) => Promise<Item>;
  onDirty: (dirty: boolean) => void;
};

/**
 * The draft of a page while someone edits it, with the shared items edited on that page: what
 * changed, how to undo it, and when it is saved. It starts from the page as it is now.
 */
export function createPageDraft(
  p: DraftSource,
  editor: {
    /**
     * Whether edits save themselves. They do on the app's own page: a draft is private until
     * someone publishes it, and the app can only show what the server has.
     */
    autosaves: () => boolean;
    /** Whether an action runs that saves or replaces the page itself. */
    busy: () => boolean;
    /** Whether someone saved a newer version, so that the server would refuse this one. */
    stale: () => boolean;
    /** Says why saving failed, or "" once it works again. */
    onError: (message: string) => void;
    /** The server refused the page, and `issues` is about to name the fields to correct. */
    onRejected: () => void;
  },
) {
  const [draft, setDraft] = createSignal(untrack(() => structuredClone(p.page)));
  const [dirty, setDirty] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const [past, setPast] = createSignal<Step[]>([]);
  const [future, setFuture] = createSignal<Step[]>([]);
  /** Shared items edited on the page and not saved yet, by ID. */
  const [itemEdits, setItemEdits] = createSignal<Record<string, Item>>({});
  const [itemSaves, setItemSaves] = createSignal(0);
  const items = createMemo(() => p.shared.items.map((item) => itemEdits()[item.id] ?? item));
  const typeOf = (item: Item) => p.shared.types.find((type) => type.id === item.type_id);
  const unsaved = () => dirty() || Object.keys(itemEdits()).length > 0;
  const template = () => p.templates.find((t) => t.id === draft().template_id);
  const [rejected, setRejected] = createSignal(false);
  const issues = createMemo(() =>
    rejected() ? fieldIssues(draft(), template(), p.componentTypes) : [],
  );
  /** What is wrong with the field at a path, after the server refused the page. */
  const problem = (path: string) => issues().find((issue) => issue.path === path)?.message;
  async function save() {
    setRejected(false);
    try {
      return await p.onSave(draft());
    } catch (e) {
      if (e instanceof ApiError && e.status === 400) {
        setRejected(true);
        // Signal writes are batched, so issues() is still empty here.
        if (fieldIssues(draft(), template(), p.componentTypes).length) editor.onRejected();
      }
      throw e;
    }
  }
  /** Replaces the draft with what the server saved. */
  function replace(saved: Page) {
    setDraft(structuredClone(saved));
    setDirty(false);
    p.onDirty(false);
  }
  /** Takes over what the server changed about the page. Unsaved edits stay. */
  const amend = (changes: Partial<Page>) => setDraft({ ...draft(), ...changes });
  function apply(value: Page) {
    if (rejected()) editor.onError("");
    setDraft(value);
    setDirty(true);
    p.onDirty(true);
    if (editor.autosaves()) autosaveSoon();
  }
  let lastEdit = 0;
  let lastTarget: string | undefined;
  /** Makes the next edit a step of its own to undo. */
  const startStep = () => {
    lastEdit = 0;
  };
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
    startStep();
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
    editor.autosaves()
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
        editor.onError("");
      } catch (e) {
        editor.onError(`${sent.name}: ${errorMessage(e)}`);
      } finally {
        setSaving(false);
      }
    }
  }
  async function autosave() {
    if (!dirty()) return;
    const sent = draft();
    if (editor.busy() || editor.stale() || fieldIssues(sent, template(), p.componentTypes).length)
      return;
    setSaving(true);
    try {
      const saved = await p.onAutosave(sent);
      const current = draft();
      // Keep what was typed while the request ran, and save that next.
      amend({ revision: saved.revision, published_revision: saved.published_revision });
      if (current === sent) {
        setDirty(false);
        p.onDirty(Object.keys(itemEdits()).length > 0);
      } else autosaveSoon();
      editor.onError("");
    } catch (e) {
      editor.onError(errorMessage(e));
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
  return {
    draft,
    template,
    /** The page's shared items, with the edits made here. */
    items,
    typeOf,
    /** Whether the page itself has unsaved edits. */
    dirty,
    /** Whether the page or a shared item on it has unsaved edits. */
    unsaved,
    saving,
    /** Goes up with each shared item that was saved. */
    itemSaves,
    blocked,
    /** The fields to correct after the server refused the page. */
    issues,
    problem,
    update,
    changeItem,
    replace,
    amend,
    startStep,
    canUndo: () => past().length > 0,
    canRedo: () => future().length > 0,
    undo,
    redo,
    save,
    autosaveSoon,
    settle,
  };
}
export type PageDraft = ReturnType<typeof createPageDraft>;
