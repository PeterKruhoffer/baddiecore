import { createSignal, For, lazy, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Field, FieldValue, Fields, Media, PageSummary } from "../types";
import { common } from "../common.stylex";
import { emptyFields, entries, referencedIds, setField, text } from "../lib/fields";
import { pathNotice } from "../lib/richtext";
import { MediaField } from "./MediaPicker";
import { ItemField, ItemPicker, type SharedContent } from "./ItemField";
import { PageField, PagesPicker } from "./PagePicker";
import type { FieldIssue } from "./fieldIssues";
const RichTextEditor = lazy(() => import("./RichTextEditor"), { export: "RichTextEditor" });
const styles = stylex.create({
  check: { display: "flex", alignItems: "center", gap: 8 },
  notice: { margin: "6px 0 0", fontSize: 12, fontWeight: 600 },
  autoWidth: { width: "auto" },
  group: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    padding: "4px 12px 12px",
    margin: "12px 0",
  },
  legend: { fontSize: 12, fontWeight: 600, padding: "0 4px" },
  entry: {
    backgroundColor: "var(--surface)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    padding: "2px 12px 10px",
    marginTop: 10,
  },
  entryHead: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 4,
    paddingTop: 8,
    fontSize: 12,
    fontWeight: 600,
  },
  entryActions: { display: "flex", gap: 4 },
  add: { display: "flex", flexWrap: "wrap", gap: 6, marginTop: 10 },
});
type Props = {
  path?: string;
  issues?: FieldIssue[];
  field: Field;
  value: FieldValue | undefined;
  pages: PageSummary[];
  media: Media[];
  shared: SharedContent;
  onMediaUploaded: () => Promise<void>;
  /** `undefined` removes the value, as an empty number field does. */
  onChange: (value: FieldValue | undefined) => void;
  /** Splits rich text in two components, when there is room for one more. */
  onSplit?: (halves: [string, string]) => void;
};
/** The editor input for one field of any kind. Group entries repeat it for their own fields. */
export function FieldInput(p: Props) {
  const issue = () => p.issues?.find((i) => i.path === p.path);
  return (
    <div data-field-path={p.path} {...stylex.attrs(issue() ? common.problem : undefined)}>
      <FieldControl {...p} />
      <Show when={issue()}>{(i) => <small>{i().message}</small>}</Show>
    </div>
  );
}
function FieldControl(p: Props) {
  const label = () => `${p.field.label}${p.field.required ? " *" : ""}`;
  const input = (type: string) => (
    <label {...stylex.attrs(common.label)}>
      {label()}
      <input
        {...stylex.attrs(common.control)}
        type={type}
        required={p.field.required}
        value={text(p.value)}
        onInput={(e) => p.onChange(e.currentTarget.value)}
      />
    </label>
  );
  switch (p.field.kind) {
    case "media":
    case "file":
      return (
        <MediaField
          field={p.field}
          value={text(p.value)}
          media={p.media}
          onChange={p.onChange}
          onUploaded={p.onMediaUploaded}
        />
      );
    case "richtext":
      return (
        <div {...stylex.attrs(common.label)}>
          <span>{label()}</span>
          {/* The editor reads its settings once, so a changed field takes a new one. */}
          <For each={[p.field]}>
            {(field) => (
              <RichTextEditor
                field={field}
                pages={p.pages}
                media={p.media}
                onMediaUploaded={p.onMediaUploaded}
                value={text(p.value)}
                onChange={p.onChange}
                onSplit={p.onSplit}
              />
            )}
          </For>
        </div>
      );
    case "textarea":
      return (
        <label {...stylex.attrs(common.label)}>
          {label()}
          <textarea
            {...stylex.attrs(common.control, common.textarea)}
            required={p.field.required}
            value={text(p.value)}
            onInput={(e) => p.onChange(e.currentTarget.value)}
          />
        </label>
      );
    case "boolean":
      return (
        <label {...stylex.attrs(common.label, styles.check)}>
          <input
            {...stylex.attrs(common.control, styles.autoWidth)}
            type="checkbox"
            checked={p.value === true}
            onChange={(e) => p.onChange(e.currentTarget.checked)}
          />
          {p.field.label}
        </label>
      );
    case "number":
      return (
        <label {...stylex.attrs(common.label)}>
          {label()}
          <input
            {...stylex.attrs(common.control)}
            type="number"
            step="any"
            required={p.field.required}
            value={typeof p.value === "number" ? p.value : ""}
            onInput={(e) => {
              const value = e.currentTarget.valueAsNumber;
              // Leave a half-typed number such as "-" out until it parses.
              if (e.currentTarget.value === "") p.onChange(undefined);
              else if (Number.isFinite(value)) p.onChange(value);
            }}
          />
        </label>
      );
    case "date":
      return input("date");
    case "select":
      return (
        <label {...stylex.attrs(common.label)}>
          {label()}
          <select
            {...stylex.attrs(common.control)}
            required={p.field.required}
            value={text(p.value)}
            onChange={(e) => p.onChange(e.currentTarget.value)}
          >
            <option value="">Not set</option>
            <For each={p.field.options ?? []}>
              {(option) => <option value={option.value}>{option.label}</option>}
            </For>
          </select>
        </label>
      );
    case "page":
    case "pages":
      return <PageField field={p.field} value={p.value} onChange={p.onChange} />;
    case "item":
    case "items":
      return (
        <ItemField
          field={p.field}
          value={p.value}
          shared={p.shared}
          pages={p.pages}
          media={p.media}
          onMediaUploaded={p.onMediaUploaded}
          onChange={p.onChange}
        />
      );
    case "group":
      return <GroupInput {...p} />;
    case "url":
      return (
        <>
          {input("text")}
          <Show when={pathNotice(text(p.value), p.pages)}>
            {(notice) => <p {...stylex.attrs(styles.notice)}>{notice()}</p>}
          </Show>
        </>
      );
    default:
      return input("text");
  }
}
function GroupInput(p: Props) {
  const list = () => entries(p.value);
  const set = (next: Fields[]) => p.onChange(next);
  const change = (index: number, name: string, value: FieldValue | undefined) =>
    set(list().map((entry, n) => (n === index ? setField(entry, name, value) : entry)));
  const move = (index: number, delta: number) => {
    const copy = [...list()];
    [copy[index], copy[index + delta]] = [copy[index + delta], copy[index]];
    set(copy);
  };
  const [choosing, setChoosing] = createSignal(false);
  /** The first field that names a page or shared item. Picking several at once fills it in. */
  const reference = () => p.field.fields?.find((f) => f.kind === "page" || f.kind === "item");
  const used = () =>
    list().flatMap((entry) => (reference() ? referencedIds(entry[reference()!.name]) : []));
  const addEntries = (ids: string[]) =>
    set([
      ...list(),
      ...ids.map((id) => ({ ...emptyFields(p.field.fields ?? []), [reference()!.name]: id })),
    ]);
  return (
    <fieldset {...stylex.attrs(styles.group)}>
      <legend {...stylex.attrs(styles.legend)}>
        {p.field.label}
        {p.field.required ? " *" : ""}
      </legend>
      <For each={list().map((_, index) => index)}>
        {(index) => (
          <div {...stylex.attrs(styles.entry)} role="group" aria-label={`Entry ${index + 1}`}>
            <div {...stylex.attrs(styles.entryHead)}>
              <span>Entry {index + 1}</span>
              <div {...stylex.attrs(styles.entryActions)}>
                <button
                  {...stylex.attrs(common.button)}
                  type="button"
                  disabled={index === 0}
                  aria-label={`Move entry ${index + 1} up`}
                  onClick={() => move(index, -1)}
                >
                  ↑
                </button>
                <button
                  {...stylex.attrs(common.button)}
                  type="button"
                  disabled={index === list().length - 1}
                  aria-label={`Move entry ${index + 1} down`}
                  onClick={() => move(index, 1)}
                >
                  ↓
                </button>
                <button
                  {...stylex.attrs(common.button, common.danger)}
                  type="button"
                  aria-label={`Remove entry ${index + 1}`}
                  onClick={() => set(list().filter((_, n) => n !== index))}
                >
                  Remove
                </button>
              </div>
            </div>
            <For each={p.field.fields ?? []}>
              {(field) => (
                <FieldInput
                  path={`${p.path}/${index}/${field.name}`}
                  issues={p.issues}
                  field={field}
                  value={list()[index]?.[field.name]}
                  pages={p.pages}
                  media={p.media}
                  shared={p.shared}
                  onMediaUploaded={p.onMediaUploaded}
                  onChange={(value) => change(index, field.name, value)}
                />
              )}
            </For>
          </div>
        )}
      </For>
      <Show when={!list().length}>
        <p {...stylex.attrs(common.muted)}>No entries yet.</p>
      </Show>
      <div {...stylex.attrs(styles.add)}>
        <button
          {...stylex.attrs(common.button)}
          type="button"
          onClick={() => set([...list(), emptyFields(p.field.fields ?? [])])}
        >
          Add {p.field.label.toLowerCase()} entry
        </button>
        <Show when={reference()}>
          {(field) => (
            <>
              <button
                {...stylex.attrs(common.button)}
                type="button"
                onClick={() => setChoosing(true)}
              >
                {field().kind === "page" ? "Add several pages" : "Add several shared items"}
              </button>
              <Show
                when={field().kind === "page"}
                fallback={
                  <ItemPicker
                    title={`Add to ${p.field.label.toLowerCase()}`}
                    shared={p.shared}
                    types={p.shared.types.filter((type) => field().item_types?.includes(type.id))}
                    chosen={[]}
                    exclude={used()}
                    open={choosing()}
                    onClose={() => setChoosing(false)}
                    onChoose={addEntries}
                  />
                }
              >
                <PagesPicker
                  title={`Add to ${p.field.label.toLowerCase()}`}
                  templates={field().templates}
                  chosen={[]}
                  exclude={used()}
                  open={choosing()}
                  onClose={() => setChoosing(false)}
                  onChoose={addEntries}
                />
              </Show>
            </>
          )}
        </Show>
      </div>
    </fieldset>
  );
}
