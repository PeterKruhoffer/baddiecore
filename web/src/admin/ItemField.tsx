import { createEffect, createSignal, createUniqueId, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { emptyFields, itemIds, itemStatus } from "../lib/fields";
import { common } from "../common.stylex";
import type { Field, Fields, FieldValue, Item, ItemType, Media, PageSummary } from "../types";
import { ErrorAlert } from "./ErrorAlert";
import { FieldInput } from "./FieldInput";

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
  list: {
    listStyleType: "none",
    margin: 0,
    padding: 0,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--field-line)",
    borderRadius: "var(--radius)",
    backgroundColor: "var(--field)",
  },
  row: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "6px 12px",
    padding: "8px 10px",
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  name: { minWidth: 0, overflowWrap: "anywhere", fontSize: 13 },
  detail: { display: "block", fontWeight: 400, fontSize: 12, color: "var(--muted)" },
  notLive: { color: "var(--warn-ink)" },
  actions: { display: "flex", flexWrap: "wrap", gap: 6 },
  choices: { maxHeight: "50vh", overflowY: "auto", display: "grid", gap: 6, marginBlock: 14 },
  choice: { textAlign: "left", width: "100%" },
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
  const ids = () => itemIds(p.value);
  const types = () => p.shared.types.filter((type) => p.field.item_types?.includes(type.id));
  const set = (next: string[]) => p.onChange(many() ? next : (next.at(-1) ?? ""));
  const add = (id: string) => set(many() ? [...ids(), id] : [id]);
  function move(index: number, delta: number) {
    const next = [...ids()];
    [next[index], next[index + delta]] = [next[index + delta], next[index]];
    set(next);
  }
  return (
    <div {...stylex.attrs(common.label)} role="group" aria-label={p.field.label}>
      <span>
        {p.field.label}
        {p.field.required ? " *" : ""}
      </span>
      <Show
        when={ids().length}
        fallback={<span {...stylex.attrs(common.muted)}>Nothing chosen</span>}
      >
        <ul {...stylex.attrs(styles.list)}>
          <For each={ids()}>
            {(id, index) => {
              const item = () => p.shared.items.find((item) => item.id === id);
              const name = () => item()?.name ?? id;
              return (
                <li {...stylex.attrs(styles.row)}>
                  <span {...stylex.attrs(styles.name)}>
                    {name()}
                    <span {...stylex.attrs(styles.detail)}>
                      {p.shared.types.find((type) => type.id === item()?.type_id)?.name}
                    </span>
                    <Show when={item()?.published_revision === null}>
                      <span {...stylex.attrs(styles.detail, styles.notLive)}>
                        Not live. Readers don't see it until it is published.
                      </span>
                    </Show>
                  </span>
                  <span {...stylex.attrs(styles.actions)}>
                    <Show when={many()}>
                      <button
                        {...stylex.attrs(common.button)}
                        type="button"
                        disabled={index() === 0}
                        aria-label={`Move ${name()} up`}
                        onClick={() => move(index(), -1)}
                      >
                        ↑
                      </button>
                      <button
                        {...stylex.attrs(common.button)}
                        type="button"
                        disabled={index() === ids().length - 1}
                        aria-label={`Move ${name()} down`}
                        onClick={() => move(index(), 1)}
                      >
                        ↓
                      </button>
                    </Show>
                    <button
                      {...stylex.attrs(common.button)}
                      type="button"
                      aria-label={`Edit ${name()}`}
                      onClick={() => p.shared.open(id)}
                    >
                      Edit shared item
                    </button>
                    <button
                      {...stylex.attrs(common.button, common.danger)}
                      type="button"
                      aria-label={`Remove ${name()}`}
                      onClick={() => set(ids().filter((other) => other !== id))}
                    >
                      Remove
                    </button>
                  </span>
                </li>
              );
            }}
          </For>
        </ul>
      </Show>
      <span {...stylex.attrs(styles.actions)}>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => setChoosing(true)}>
          {many() ? "Add existing" : ids().length ? "Change" : "Choose existing"}
        </button>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => setCreating(true)}>
          Create new
        </button>
      </span>
      <Show when={choosing()}>
        <ItemPicker
          label={p.field.label}
          items={p.shared.items.filter(
            (item) => p.field.item_types?.includes(item.type_id) && !ids().includes(item.id),
          )}
          types={types()}
          onChoose={add}
          onClose={() => setChoosing(false)}
        />
      </Show>
      <Show when={creating()}>
        <NewItemDialog
          types={types()}
          shared={p.shared}
          pages={p.pages}
          media={p.media}
          onMediaUploaded={p.onMediaUploaded}
          onCreated={(item) => add(item.id)}
          onClose={() => setCreating(false)}
        />
      </Show>
    </div>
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

function ItemPicker(p: {
  label: string;
  items: Item[];
  types: ItemType[];
  onChoose: (id: string) => void;
  onClose: () => void;
}) {
  let dialog!: HTMLDialogElement;
  const heading = createUniqueId();
  const [search, setSearch] = createSignal("");
  const typeName = (item: Item) => p.types.find((type) => type.id === item.type_id)?.name ?? "";
  const matches = () => {
    const query = search().trim().toLocaleLowerCase();
    return p.items
      .filter((item) => `${item.name} ${typeName(item)}`.toLocaleLowerCase().includes(query))
      .sort((a, b) => a.name.localeCompare(b.name));
  };
  openOnMount(() => dialog);
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog)}
      aria-labelledby={heading}
      onClose={() => p.onClose()}
    >
      <h2 id={heading} {...stylex.attrs(common.heading)}>
        Choose for {p.label}
      </h2>
      <input
        {...stylex.attrs(common.control)}
        type="search"
        aria-label="Search shared content"
        placeholder="Search by name or type"
        onInput={(e) => setSearch(e.currentTarget.value)}
        onKeyDown={(e) => {
          // The field may sit inside a form, which Enter would submit.
          if (e.key === "Enter") e.preventDefault();
        }}
      />
      <div {...stylex.attrs(styles.choices)}>
        <For
          each={matches()}
          fallback={
            <p {...stylex.attrs(common.muted)}>No shared items to choose. Create a new one.</p>
          }
        >
          {(item) => (
            <button
              {...stylex.attrs(common.button, styles.choice)}
              type="button"
              onClick={() => {
                p.onChoose(item.id);
                dialog.close();
              }}
            >
              {item.name}
              <span {...stylex.attrs(styles.detail)}>
                {typeName(item)} · {itemStatus(item).label}
              </span>
            </button>
          )}
        </For>
      </div>
      <div {...stylex.attrs(styles.footer)}>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => dialog.close()}>
          Cancel
        </button>
      </div>
    </dialog>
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
  const [fields, setFields] = createSignal<Fields>({});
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
                setTypeId(e.currentTarget.value);
                setFields({});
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
