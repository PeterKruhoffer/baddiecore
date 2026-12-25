import {
  createEffect,
  createMemo,
  createSignal,
  createUniqueId,
  For,
  Show,
  untrack,
} from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { defaultFields, emptyFields, itemStatus, referencedIds, shortDate } from "../lib/fields";
import { common } from "../common.stylex";
import type { Field, FieldValue, Item, ItemType, Media, PageSummary } from "../types";
import { ChosenList } from "./ChosenList";
import { ErrorAlert } from "./ErrorAlert";
import { FieldInput } from "./FieldInput";
import { firstDate } from "./pageDates";
import { type Choice, Picker } from "./Picker";

/** What item fields need from the workspace. */
export interface SharedContent {
  items: Item[];
  types: ItemType[];
  /** Reloads the workspace after an item was created. */
  refresh: () => Promise<void>;
  /** Leaves the current screen for the item's own. */
  open: (id: string) => void;
}

const styles = stylex.create({
  actions: { display: "flex", flexWrap: "wrap", gap: 6 },
  footer: { display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 18 },
});

/** Chooses one shared item, or an ordered list of them. */
export function ItemField(p: {
  field: Field;
  value: FieldValue | undefined;
  shared: SharedContent;
  pages: PageSummary[];
  media: Media[];
  onMediaUploaded: () => Promise<void>;
  onChange: (value: FieldValue) => void;
}) {
  const [choosing, setChoosing] = createSignal(false);
  const [creating, setCreating] = createSignal(false);
  const many = () => p.field.kind === "items";
  const ids = () => referencedIds(p.value);
  const types = () => p.shared.types.filter((type) => p.field.item_types?.includes(type.id));
  const set = (next: string[]) => p.onChange(many() ? next : (next.at(-1) ?? ""));
  const describe = (id: string) => {
    const item = p.shared.items.find((item) => item.id === id);
    return {
      name: item?.name ?? id,
      detail: p.shared.types.find((type) => type.id === item?.type_id)?.name,
      live: item?.published_revision !== null,
    };
  };
  return (
    <div {...stylex.attrs(common.label)} role="group" aria-label={p.field.label}>
      <span>
        {p.field.label}
        {p.field.required ? " *" : ""}
      </span>
      <ChosenList
        ids={ids()}
        describe={describe}
        many={many()}
        open={{ label: "Edit shared item", onOpen: p.shared.open }}
        onChange={set}
      />
      <span {...stylex.attrs(styles.actions)}>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => setChoosing(true)}>
          {ids().length ? "Change" : "Choose existing"}
        </button>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => setCreating(true)}>
          Create new
        </button>
      </span>
      <ItemPicker
        title={`Choose ${p.field.label.toLowerCase()}`}
        shared={p.shared}
        types={types()}
        value={many() ? undefined : ids()[0]}
        chosen={many() ? ids() : undefined}
        open={choosing()}
        onClose={() => setChoosing(false)}
        onChoose={set}
      />
      <Show when={creating()}>
        <NewItemDialog
          types={types()}
          shared={p.shared}
          pages={p.pages}
          media={p.media}
          onMediaUploaded={p.onMediaUploaded}
          onCreated={(item) => set(many() ? [...ids(), item.id] : [item.id])}
          onClose={() => setCreating(false)}
        />
      </Show>
    </div>
  );
}

/** A dialog that picks one shared item, or several in order when `chosen` is given. */
export function ItemPicker(p: {
  title: string;
  shared: SharedContent;
  /** The types to offer items of. */
  types: ItemType[];
  value?: string;
  chosen?: string[];
  /** Items to leave out. */
  exclude?: string[];
  open: boolean;
  onClose: () => void;
  onChoose: (ids: string[]) => void;
}) {
  const choices = createMemo((): Choice[] => {
    if (!p.open) return [];
    const types = new Map(p.types.map((type) => [type.id, type]));
    const excluded = new Set(p.exclude);
    return (
      p.shared.items
        .filter((item) => types.has(item.type_id) && !excluded.has(item.id))
        .map((item) => ({ item, day: firstDate(types.get(item.type_id)!.fields, item.fields) }))
        // Items have no time of their last save, so those without a date, such as authors, go by name.
        .sort((a, b) =>
          a.day === b.day ? a.item.name.localeCompare(b.item.name) : a.day < b.day ? 1 : -1,
        )
        .map(({ item, day }) => {
          const status = itemStatus(item);
          return {
            id: item.id,
            title: item.name,
            detail: types.get(item.type_id)!.name,
            kind: item.type_id,
            warning: status.key === "published" ? undefined : status.label,
            note: day && shortDate(day),
          };
        })
    );
  });
  return (
    <Picker
      title={p.title}
      choices={choices()}
      kinds={p.types}
      kindLabel="Type"
      searchLabel="Search names and types"
      empty="There are no shared items to choose. Create a new one."
      value={p.value}
      chosen={p.chosen}
      nameOf={(id) => p.shared.items.find((item) => item.id === id)?.name ?? id}
      nouns={["shared item", "shared items"]}
      open={p.open}
      onClose={p.onClose}
      onChoose={p.onChoose}
    />
  );
}

/** Warns which of `ids` readers will not see as drafted, since items are published on their own. */
export function NotLiveNotice(p: { ids: string[]; items: Item[] }) {
  const names = (status: ReturnType<typeof itemStatus>["key"]) =>
    p.items
      .filter((item) => p.ids.includes(item.id) && itemStatus(item).key === status)
      .map((item) => item.name)
      .join(", ");
  return (
    <Show when={names("never") || names("draft")}>
      <div {...stylex.attrs(common.notice, common.warning)} role="status">
        <strong>Shared items are published separately</strong>
        <Show when={names("never")}>
          <p>Not live, so readers won't see: {names("never")}.</p>
        </Show>
        <Show when={names("draft")}>
          <p>Readers see the published version, not the newer draft, of: {names("draft")}.</p>
        </Show>
      </div>
    </Show>
  );
}

/** Opens a dialog that exists only while it is shown. */
function openOnMount(dialog: () => HTMLDialogElement) {
  createEffect(
    () => true,
    () => dialog().showModal(),
  );
}

/** Creates a draft item. It asks only for what the server requires. */
export function NewItemDialog(p: {
  types: ItemType[];
  shared: SharedContent;
  pages: PageSummary[];
  media: Media[];
  onMediaUploaded: () => Promise<void>;
  onCreated: (item: Item) => void;
  onClose: () => void;
}) {
  let dialog!: HTMLDialogElement;
  const heading = createUniqueId();
  const [typeId, setTypeId] = createSignal(untrack(() => p.types[0]?.id ?? ""));
  const [name, setName] = createSignal("");
  const [fields, setFields] = createSignal(untrack(() => defaultFields(p.types[0]?.fields ?? [])));
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const type = () => p.types.find((type) => type.id === typeId());
  const required = () => type()?.fields.filter((field) => field.required) ?? [];
  openOnMount(() => dialog);
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    // This form may sit inside the new page form.
    e.stopPropagation();
    if (busy()) return;
    setBusy(true);
    setError("");
    try {
      const item = await api.createItem({
        type_id: typeId(),
        name: name(),
        fields: { ...emptyFields(type()?.fields ?? []), ...fields() },
      });
      await p.shared.refresh();
      p.onCreated(item);
      dialog.close();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not create the shared item");
    } finally {
      setBusy(false);
    }
  }
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog)}
      aria-labelledby={heading}
      onCancel={(e) => {
        if (busy()) e.preventDefault();
      }}
      onClose={() => p.onClose()}
    >
      <form onSubmit={submit}>
        <h2 id={heading} {...stylex.attrs(common.heading)}>
          New {p.types.length === 1 ? p.types[0].name.toLowerCase() : "shared item"}
        </h2>
        <Show when={p.types.length > 1}>
          <label {...stylex.attrs(common.label)}>
            Type
            <select
              {...stylex.attrs(common.control)}
              value={typeId()}
              onChange={(e) => {
                const id = e.currentTarget.value;
                setTypeId(id);
                setFields(defaultFields(p.types.find((type) => type.id === id)?.fields ?? []));
              }}
            >
              <For each={p.types}>{(type) => <option value={type.id}>{type.name}</option>}</For>
            </select>
          </label>
        </Show>
        <label {...stylex.attrs(common.label)}>
          Name *
          <input
            {...stylex.attrs(common.control)}
            required
            autofocus
            value={name()}
            onInput={(e) => setName(e.currentTarget.value)}
          />
        </label>
        <For each={required()}>
          {(field) => (
            <FieldInput
              field={field}
              value={fields()[field.name]}
              pages={p.pages}
              media={p.media}
              shared={p.shared}
              onMediaUploaded={p.onMediaUploaded}
              onChange={(value) => {
                const next = { ...fields() };
                if (value === undefined) delete next[field.name];
                else next[field.name] = value;
                setFields(next);
              }}
            />
          )}
        </For>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Shared content: new item dialog" />
        </Show>
        <footer {...stylex.attrs(styles.footer)}>
          <button
            {...stylex.attrs(common.button)}
            type="button"
            disabled={busy()}
            onClick={() => dialog.close()}
          >
            Cancel
          </button>
          <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
            {busy() ? "Creating…" : "Create draft"}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
