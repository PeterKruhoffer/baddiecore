import { createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { createAction } from "../lib/resource";
import type {
  ComponentType,
  DisplaySize,
  Field,
  FieldKind,
  FieldValue,
  ItemType,
  Region,
  RendererName,
  RichTextConfig,
  SelectOption,
  Template,
} from "../types";
import { defaultRichTextFeatures, richTextFeatures } from "../lib/richtext";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { DefinitionKind } from "./contentSearch";
const styles = stylex.create({
  header: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "center",
    flexWrap: "wrap",
    gap: 16,
    marginBottom: 24,
  },
  heading: { fontSize: 26, fontWeight: 650, margin: 0 },
  layout: {
    display: "grid",
    gridTemplateColumns: {
      default: "minmax(0, 1fr) 300px",
      "@media (max-width: 1100px)": "1fr",
    },
    gap: 20,
  },
  preview: {
    backgroundColor: "var(--wash)",
    borderColor: "var(--tint)",
    overflowWrap: "anywhere",
    alignSelf: "start",
  },
  regionPreview: {
    backgroundColor: "var(--wash)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--tint)",
    borderRadius: "var(--radius)",
    padding: 14,
    margin: "14px 0",
  },
  previewType: {
    display: "block",
    backgroundColor: "var(--paper)",
    padding: 8,
    marginTop: 6,
    borderRadius: "var(--radius)",
  },
  small: { color: "var(--muted)", fontSize: 12, lineHeight: 1.6 },
  row: {
    display: "grid",
    gridTemplateColumns: {
      default: "1fr 1fr",
      "@media (max-width: 1200px)": "1fr",
    },
    gap: 12,
  },
  footer: {
    display: "flex",
    justifyContent: "flex-end",
    gap: 8,
    marginTop: 22,
  },
  fieldset: {
    borderWidth: 0,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    marginTop: 25,
  },
  legend: { fontSize: 18, fontWeight: 650 },
  rule: {
    backgroundColor: "var(--surface)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    padding: 16,
    margin: "14px 0",
  },
  /** What few fields need, such as another key. */
  more: { fontSize: 12, color: "var(--muted)", overflowWrap: "anywhere" },
  moreSummary: { paddingBlock: 8 },
  formats: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    backgroundColor: "var(--paper)",
    padding: "4px 12px",
    fontSize: 13,
    lineHeight: 1.6,
  },
  formatButtons: { padding: "8px 0" },
  /** The fields in each entry of a group field. */
  group: {
    margin: "16px 0 0",
    padding: "8px 0 0 16px",
    borderWidth: 0,
    borderLeftWidth: 3,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--tint)",
    minWidth: 0,
  },
  groupLegend: { color: "var(--accent)", fontWeight: 600 },
  checks: { display: "flex", flexWrap: "wrap", gap: "4px 16px" },
  check: { display: "flex", alignItems: "center", gap: 6 },
  autoWidth: { width: "auto" },
  fieldGrid: {
    display: "grid",
    gridTemplateColumns: {
      default: "minmax(0, 1fr) 130px 90px auto",
      "@media (max-width: 1200px)": "1fr",
    },
    alignItems: "end",
    gap: 9,
  },
});
type Definition = Template | ComponentType | ItemType;
type Props = {
  kind: DefinitionKind;
  initialId?: string;
  templates: Template[];
  componentTypes: ComponentType[];
  itemTypes: ItemType[];
  onSave: (value: Definition, isNew: boolean) => Promise<Definition>;
  onDelete: (id: string) => Promise<void>;
  onDirty: (dirty: boolean) => void;
};
const blankTemplate = (): Template => ({
  id: "",
  name: "",
  description: "",
  regions: [{ name: "main", allowed_component_types: [], max_components: 20 }],
});
const blankComponentType = (): ComponentType => ({
  id: "",
  name: "",
  description: "",
  renderer: "text",
  fields: [newField("Title")],
});
const blankItemType = (): ItemType => ({ id: "", name: "", description: "", fields: [] });
const kinds: Record<DefinitionKind, { noun: string; intro: string; blank: () => Definition }> = {
  templates: {
    noun: "template",
    intro: "Define where components can go on a page.",
    blank: blankTemplate,
  },
  "component-types": {
    noun: "component type",
    intro: "Define a renderer and its content fields.",
    blank: blankComponentType,
  },
  "item-types": {
    noun: "item type",
    intro: "Define a kind of shared content, such as a teacher, category or site footer.",
    blank: blankItemType,
  },
};
export function DefinitionEditor(p: Props) {
  const list = (): Definition[] =>
    p.kind === "templates"
      ? p.templates
      : p.kind === "component-types"
        ? p.componentTypes
        : p.itemTypes;
  const kind = () => kinds[p.kind];
  const initial = untrack(() => list().find((item) => item.id === p.initialId));
  const [selected, setSelected] = createSignal(initial?.id ?? "");
  const [dirty, setDirty] = createSignal(false);
  const [draft, setDraft] = createSignal<Definition>(
    initial ? structuredClone(initial) : untrack(kind).blank(),
  );
  const { busy, error, setError, run } = createAction();
  function markDirty(value: boolean) {
    setDirty(value);
    p.onDirty(value);
  }
  function choose(id: string) {
    if (dirty() && !confirm("Discard your unsaved changes?")) return;
    setSelected(id);
    const existing = list().find((x) => x.id === id);
    setDraft(existing ? structuredClone(existing) : kind().blank());
    setError("");
    markDirty(false);
  }
  function patch(values: Partial<Pick<Definition, "name" | "description">>) {
    setDraft({ ...draft(), ...values });
    markDirty(true);
  }
  function change(value: Definition) {
    setDraft(value);
    markDirty(true);
  }
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    await run(async () => {
      const saved = await p.onSave(draft(), !selected());
      setSelected(saved.id);
      setDraft(structuredClone(saved));
      markDirty(false);
    });
  }
  async function remove() {
    const kept = p.kind === "item-types" ? "" : " Pages already published keep it.";
    if (busy() || !confirm(`Delete the ${kind().noun} ${draft().name}?${kept}`)) return;
    await run(async () => {
      await p.onDelete(selected());
      setSelected("");
      setDraft(kind().blank());
      markDirty(false);
    });
  }
  return (
    <section {...stylex.attrs(common.screen)}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Site model</p>
          <h1 {...stylex.attrs(styles.heading)}>
            {selected() ? draft().name : `New ${kind().noun}`}
          </h1>
          <p {...stylex.attrs(common.muted)}>{kind().intro}</p>
        </div>
        <div {...stylex.attrs(styles.checks)}>
          <button
            {...stylex.attrs(common.button)}
            disabled={busy()}
            onClick={() => choose(selected())}
          >
            Cancel changes
          </button>
          <Show when={selected()}>
            <button
              {...stylex.attrs(common.button, common.danger)}
              disabled={busy()}
              onClick={() => void remove()}
            >
              Delete
            </button>
          </Show>
          <button {...stylex.attrs(common.button)} disabled={busy()} onClick={() => choose("")}>
            New {kind().noun}
          </button>
          <button
            {...stylex.attrs(common.button, common.primary)}
            form="definition-form"
            disabled={busy()}
          >
            {busy() ? "Saving…" : `Save ${kind().noun}`}
          </button>
        </div>
      </header>
      <div {...stylex.attrs(styles.layout)}>
        <form id="definition-form" {...stylex.attrs(common.panel)} onSubmit={submit} inert={busy()}>
          <div {...stylex.attrs(styles.row)}>
            <label {...stylex.attrs(common.label)}>
              Name
              <input
                {...stylex.attrs(common.control)}
                required
                value={draft().name}
                onInput={(e) => patch({ name: e.currentTarget.value })}
              />
            </label>
            <label {...stylex.attrs(common.label)}>
              Description
              <input
                {...stylex.attrs(common.control)}
                value={draft().description}
                onInput={(e) => patch({ description: e.currentTarget.value })}
              />
            </label>
          </div>
          <Show
            when={p.kind === "templates"}
            fallback={
              <Show
                when={p.kind === "component-types"}
                fallback={
                  <fieldset {...stylex.attrs(styles.fieldset)}>
                    <legend {...stylex.attrs(styles.legend)}>Fields</legend>
                    <p {...stylex.attrs(styles.small)}>
                      Every shared item also has a name, so a type such as category may need no
                      fields.
                    </p>
                    <FieldListEditor
                      fields={(draft() as ItemType).fields}
                      itemTypes={p.itemTypes}
                      templates={p.templates}
                      onChange={(fields) => change({ ...(draft() as ItemType), fields })}
                    />
                  </fieldset>
                }
              >
                <ComponentTypeFields
                  value={draft() as ComponentType}
                  componentTypes={p.componentTypes}
                  itemTypes={p.itemTypes}
                  templates={p.templates}
                  onChange={change}
                />
              </Show>
            }
          >
            <RegionList
              regions={(draft() as Template).regions}
              componentTypes={p.componentTypes}
              onChange={(regions) => change({ ...(draft() as Template), regions })}
            />
            <fieldset {...stylex.attrs(styles.fieldset)}>
              <legend {...stylex.attrs(styles.legend)}>Page fields</legend>
              <p {...stylex.attrs(styles.small)}>
                Fields on the page itself, such as a teaser, date, category or sort order. Headless
                sites filter and sort listings by them, as <code>field.key</code>.
              </p>
              <FieldListEditor
                fields={(draft() as Template).fields ?? []}
                itemTypes={p.itemTypes}
                templates={p.templates}
                onChange={(fields) => change({ ...(draft() as Template), fields })}
              />
            </fieldset>
            <label {...stylex.attrs(common.label, styles.check)}>
              <input
                {...stylex.attrs(common.control, styles.autoWidth)}
                type="checkbox"
                checked={!!(draft() as Template).newest_first}
                onChange={(e) =>
                  change({
                    ...(draft() as Template),
                    newest_first: e.currentTarget.checked || undefined,
                  })
                }
              />
              List the pages below by date in the page tree, newest first
            </label>
          </Show>
          {error() && <ErrorAlert message={error()} screen="Definition editor" />}
          <footer {...stylex.attrs(styles.footer)}>
            <span {...stylex.attrs(styles.small)} role="status">
              {busy()
                ? "Saving…"
                : dirty()
                  ? "Unsaved changes"
                  : selected()
                    ? "Saved"
                    : "New definition"}
            </span>
            <button {...stylex.attrs(common.button, common.primary)}>
              Save {selected() ? "changes" : kind().noun}
            </button>
          </footer>
        </form>
        <aside
          {...stylex.attrs(common.panel, styles.preview)}
          aria-label={p.kind === "templates" ? "Structure preview" : "Field summary"}
        >
          <Show
            when={p.kind === "templates"}
            fallback={
              <>
                <h3>Fields</h3>
                <Show when={p.kind === "component-types"}>
                  <p {...stylex.attrs(styles.small)}>
                    Renderer: {(draft() as ComponentType).renderer}
                  </p>
                </Show>
                <For each={(draft() as ComponentType | ItemType).fields} keyed={false}>
                  {(field) => (
                    <p {...stylex.attrs(styles.previewType)}>
                      {field().label || field().name} · {field().kind}
                      {field().required ? " · Required" : ""}
                    </p>
                  )}
                </For>
                <p {...stylex.attrs(common.notice)}>
                  {p.kind === "component-types"
                    ? "Templates and other component types decide which of their regions allow this one."
                    : "Pages and components use these shared items through a shared item field."}
                </p>
              </>
            }
          >
            <h3>Structure preview</h3>
            <p {...stylex.attrs(styles.small)}>
              A region map, not the page design. These are allowed types, not default components.
            </p>
            <For each={(draft() as Template).regions} keyed={false}>
              {(region) => (
                <section {...stylex.attrs(styles.regionPreview)}>
                  <strong>{region().name || "Unnamed region"}</strong>
                  <p {...stylex.attrs(styles.small)}>Up to {region().max_components} components</p>
                  <For
                    each={p.componentTypes.filter((c) =>
                      region().allowed_component_types.includes(c.id),
                    )}
                  >
                    {(componentType) => (
                      <span {...stylex.attrs(styles.previewType)}>{componentType.name}</span>
                    )}
                  </For>
                  <Show when={!region().allowed_component_types.length}>
                    <p {...stylex.attrs(styles.small)}>No component types allowed</p>
                  </Show>
                </section>
              )}
            </For>
            <Show when={(draft() as Template).fields?.length}>
              <h3>Page fields</h3>
              <For each={(draft() as Template).fields} keyed={false}>
                {(field) => (
                  <p {...stylex.attrs(styles.previewType)}>
                    {field().label || field().name} · {field().kind}
                    {field().required ? " · Required" : ""}
                  </p>
                )}
              </For>
            </Show>
            <div {...stylex.attrs(common.notice)}>
              <strong>Components have their own fields</strong>
              <p>
                Page fields belong to the page. Edit a component type to change the fields of its
                components.
              </p>
            </div>
          </Show>
        </aside>
      </div>
    </section>
  );
}
/** Edits the regions of a template, or those inside a component. */
function RegionList(p: {
  regions: Region[];
  componentTypes: ComponentType[];
  onChange: (regions: Region[]) => void;
  children?: JSX.Element;
}) {
  const set = (regions: Region[]) => p.onChange(regions);
  return (
    <fieldset {...stylex.attrs(styles.fieldset)}>
      <legend {...stylex.attrs(styles.legend)}>Regions</legend>
      {p.children}
      <For each={p.regions.map((_, index) => index)}>
        {(index) => {
          const i = () => index;
          const region = () => p.regions[index];
          return (
            <div {...stylex.attrs(styles.rule)}>
              <div {...stylex.attrs(styles.row)}>
                <label {...stylex.attrs(common.label)}>
                  Region name
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    value={region().name}
                    onInput={(e) =>
                      set(
                        p.regions.map((r, n) =>
                          n === i() ? { ...r, name: e.currentTarget.value } : r,
                        ),
                      )
                    }
                  />
                </label>
                <label {...stylex.attrs(common.label)}>
                  Maximum components
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    min="1"
                    type="number"
                    value={region().max_components}
                    onInput={(e) =>
                      set(
                        p.regions.map((r, n) =>
                          n === i()
                            ? {
                                ...r,
                                max_components: Number(e.currentTarget.value),
                              }
                            : r,
                        ),
                      )
                    }
                  />
                </label>
              </div>
              <p {...stylex.attrs(styles.small)}>
                Editors can add only components of the selected types.
              </p>
              <span {...stylex.attrs(common.label)}>Allowed component types</span>
              <div {...stylex.attrs(styles.checks)}>
                <For each={p.componentTypes}>
                  {(c) => (
                    <label {...stylex.attrs(common.label, styles.check)}>
                      <input
                        {...stylex.attrs(common.control, styles.autoWidth)}
                        type="checkbox"
                        checked={region().allowed_component_types.includes(c.id)}
                        onChange={(e) =>
                          set(
                            p.regions.map((r, n) =>
                              n === i()
                                ? {
                                    ...r,
                                    allowed_component_types: e.currentTarget.checked
                                      ? [...r.allowed_component_types, c.id]
                                      : r.allowed_component_types.filter((id) => id !== c.id),
                                  }
                                : r,
                            ),
                          )
                        }
                      />
                      {c.name}
                    </label>
                  )}
                </For>
              </div>
              <button
                type="button"
                {...stylex.attrs(common.button, common.danger)}
                onClick={() => set(p.regions.filter((_, n) => n !== i()))}
              >
                Remove region
              </button>
            </div>
          );
        }}
      </For>
      <Show when={p.regions.length}>
        <p {...stylex.attrs(common.notice)}>
          A region with no allowed component types permits no components.
        </p>
      </Show>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        onClick={() =>
          set([
            ...p.regions,
            {
              name: `region_${p.regions.length + 1}`,
              allowed_component_types: [],
              max_components: 10,
            },
          ])
        }
      >
        Add region
      </button>
    </fieldset>
  );
}
function ComponentTypeFields(p: {
  value: ComponentType;
  componentTypes: ComponentType[];
  itemTypes: ItemType[];
  templates: Template[];
  onChange: (v: ComponentType) => void;
}) {
  function set(fields: Field[]) {
    p.onChange({ ...p.value, fields });
  }
  return (
    <>
      <label {...stylex.attrs(common.label)}>
        Renderer
        <select
          {...stylex.attrs(common.control)}
          value={p.value.renderer}
          onChange={(e) =>
            p.onChange({
              ...p.value,
              renderer: e.currentTarget.value as RendererName,
            })
          }
        >
          <For each={["hero", "text", "callout", "cards", "external"] as RendererName[]}>
            {(r) => <option>{r}</option>}
          </For>
        </select>
      </label>
      <Show when={p.value.renderer === "external"}>
        <p {...stylex.attrs(styles.small)}>
          The connected app renders component type ID {p.value.id || "assigned on save"}. Editors
          see a content preview here. Allow this component type in a region of a template or another
          component type to use it on pages.
        </p>
      </Show>
      <fieldset {...stylex.attrs(styles.fieldset)}>
        <legend {...stylex.attrs(styles.legend)}>Fields</legend>
        <FieldListEditor
          fields={p.value.fields}
          itemTypes={p.itemTypes}
          templates={p.templates}
          onChange={set}
        />
      </fieldset>
      <RegionList
        regions={p.value.regions ?? []}
        componentTypes={p.componentTypes}
        onChange={(regions) => p.onChange({ ...p.value, regions })}
      >
        <p {...stylex.attrs(styles.small)}>
          Places for other components inside this one, such as the content of a tab or an accordion
          section. Most component types need none. An app has to render them, so update it first.
        </p>
      </RegionList>
    </>
  );
}
const fieldKinds: { kind: FieldKind; label: string }[] = [
  { kind: "text", label: "Text" },
  { kind: "textarea", label: "Textarea" },
  { kind: "url", label: "URL" },
  { kind: "richtext", label: "Rich text" },
  { kind: "media", label: "Media" },
  { kind: "file", label: "File" },
  { kind: "boolean", label: "Yes/no" },
  { kind: "number", label: "Number" },
  { kind: "date", label: "Date" },
  { kind: "select", label: "Select" },
  { kind: "page", label: "Page link" },
  { kind: "pages", label: "Page links" },
  { kind: "item", label: "Shared item" },
  { kind: "items", label: "Shared items" },
  { kind: "group", label: "Group" },
];
const holdsItems = (kind: FieldKind) => kind === "item" || kind === "items";
/** The kinds whose fields can have a default. */
const startKinds: FieldKind[] = ["text", "textarea", "url", "boolean", "number", "date", "select"];
const holdsPages = (kind: FieldKind) => kind === "page" || kind === "pages";
// Saved definitions are cloned, so only newly added fields follow their label.
const automaticKeys = new WeakSet<Field>();
function newField(label = ""): Field {
  const field: Field = { name: label.toLowerCase(), label, kind: "text", required: !!label };
  automaticKeys.add(field);
  return field;
}

/** Edits a list of fields. Group entries use it again for their own fields, without groups. */
function FieldListEditor(p: {
  fields: Field[];
  itemTypes: ItemType[];
  templates: Template[];
  onChange: (fields: Field[]) => void;
  inGroup?: boolean;
}) {
  // A shared item field must accept a type, so there is nothing to offer before one exists.
  const offered = () =>
    fieldKinds.filter(
      (k) => (!p.inGroup || k.kind !== "group") && (!holdsItems(k.kind) || p.itemTypes.length),
    );
  function edit(index: number, change: Partial<Field>) {
    const previous = p.fields[index];
    const next = { ...previous, ...change };
    if (automaticKeys.has(previous) && change.name === undefined) {
      automaticKeys.add(next);
      const slug = next.label
        .toLowerCase()
        .normalize("NFKD")
        .replace(/\p{M}/gu, "")
        .replace(/[^a-z0-9]+/g, "_")
        .replace(/^_+|_+$/g, "");
      const base = (/^[a-z]/.test(slug) ? slug : `field_${slug}`).slice(0, 60);
      next.name = base;
      let suffix = 2;
      while (p.fields.some((f, i) => i !== index && f.name === next.name))
        next.name = `${base}_${suffix++}`;
    }
    p.onChange(p.fields.map((field, i) => (i === index ? next : field)));
  }
  return (
    <>
      <For each={p.fields.map((_, index) => index)}>
        {(index) => {
          const field = () => p.fields[index];
          return (
            <div {...stylex.attrs(styles.rule)}>
              <div {...stylex.attrs(styles.fieldGrid)}>
                <label {...stylex.attrs(common.label)}>
                  Label
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    value={field().label}
                    onInput={(e) => edit(index, { label: e.currentTarget.value })}
                  />
                </label>
                <label {...stylex.attrs(common.label)}>
                  Type
                  <select
                    {...stylex.attrs(common.control)}
                    value={field().kind}
                    onChange={(e) => {
                      const kind = e.currentTarget.value as FieldKind;
                      const f = field();
                      edit(index, {
                        kind,
                        required: kind === "boolean" ? false : f.required,
                        richtext: kind === "richtext" ? f.richtext : undefined,
                        options:
                          kind === "select"
                            ? f.options?.length
                              ? f.options
                              : [{ value: "option", label: "Option" }]
                            : undefined,
                        fields:
                          kind === "group"
                            ? f.fields?.length
                              ? f.fields
                              : [newField("Title")]
                            : undefined,
                        item_types: holdsItems(kind)
                          ? (f.item_types ?? [p.itemTypes[0].id])
                          : undefined,
                        templates: holdsPages(kind) ? f.templates : undefined,
                        display_size: kind === "media" ? f.display_size : undefined,
                        default: undefined,
                      });
                    }}
                  >
                    <For each={offered()}>{(k) => <option value={k.kind}>{k.label}</option>}</For>
                  </select>
                </label>
                <label {...stylex.attrs(common.label, styles.check)}>
                  <input
                    {...stylex.attrs(common.control, styles.autoWidth)}
                    type="checkbox"
                    checked={field().required}
                    disabled={field().kind === "boolean"}
                    title={field().kind === "boolean" ? "A yes/no field is always set" : undefined}
                    onChange={(e) => edit(index, { required: e.currentTarget.checked })}
                  />{" "}
                  Required
                </label>
                <button
                  type="button"
                  {...stylex.attrs(common.button, common.danger)}
                  onClick={() => p.onChange(p.fields.filter((_, n) => n !== index))}
                >
                  Remove
                </button>
              </div>
              <details {...stylex.attrs(styles.more)}>
                <summary {...stylex.attrs(styles.moreSummary)}>
                  Key: <code>{field().name || "Generated from label"}</code>
                </summary>
                <label {...stylex.attrs(common.label)}>
                  Key
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    pattern="[a-z][a-z0-9_]*"
                    maxlength={64}
                    value={field().name}
                    onInput={(e) => edit(index, { name: e.currentTarget.value })}
                  />
                </label>
              </details>
              <Show when={startKinds.includes(field().kind)}>
                <details {...stylex.attrs(styles.more)}>
                  <summary {...stylex.attrs(styles.moreSummary)}>{startSummary(field())}</summary>
                  <FieldStart
                    field={field()}
                    onChange={(value) => edit(index, { default: value })}
                  />
                </details>
              </Show>
              <Show when={field().kind === "media"}>
                <details {...stylex.attrs(styles.more)}>
                  <summary {...stylex.attrs(styles.moreSummary)}>
                    {sizeSummary(field().display_size)}
                  </summary>
                  <FieldSize
                    size={field().display_size}
                    onChange={(display_size) => edit(index, { display_size })}
                  />
                </details>
              </Show>
              <Show when={field().kind === "richtext"}>
                <RichTextOptions
                  field={field()}
                  inGroup={p.inGroup}
                  onChange={(richtext) => edit(index, { richtext })}
                />
              </Show>
              <Show when={field().kind === "select"}>
                <SelectOptions
                  options={field().options ?? []}
                  inGroup={p.inGroup}
                  onChange={(options) =>
                    edit(index, {
                      options,
                      default: options.some((option) => option.value === field().default)
                        ? field().default
                        : undefined,
                    })
                  }
                />
              </Show>
              <Show when={holdsItems(field().kind)}>
                <fieldset {...stylex.attrs(styles.fieldset)}>
                  <legend {...stylex.attrs(styles.small, p.inGroup && styles.groupLegend)}>
                    Item types editors can choose
                  </legend>
                  <div {...stylex.attrs(styles.checks)}>
                    <For each={p.itemTypes}>
                      {(type) => {
                        const accepted = () => field().item_types ?? [];
                        const on = () => accepted().includes(type.id);
                        return (
                          <label {...stylex.attrs(common.label, styles.check)}>
                            <input
                              {...stylex.attrs(common.control, styles.autoWidth)}
                              type="checkbox"
                              checked={on()}
                              disabled={on() && accepted().length === 1}
                              title={
                                on() && accepted().length === 1
                                  ? "A shared item field accepts at least one type"
                                  : undefined
                              }
                              onChange={(e) =>
                                edit(index, {
                                  item_types: e.currentTarget.checked
                                    ? [...accepted(), type.id]
                                    : accepted().filter((id) => id !== type.id),
                                })
                              }
                            />
                            {type.name}
                          </label>
                        );
                      }}
                    </For>
                  </div>
                </fieldset>
              </Show>
              <Show when={holdsPages(field().kind)}>
                <fieldset {...stylex.attrs(styles.fieldset)}>
                  <legend {...stylex.attrs(styles.small, p.inGroup && styles.groupLegend)}>
                    Templates editors can choose pages of. None offers every page
                  </legend>
                  <div {...stylex.attrs(styles.checks)}>
                    <For each={p.templates}>
                      {(template) => {
                        const accepted = () => field().templates ?? [];
                        return (
                          <label {...stylex.attrs(common.label, styles.check)}>
                            <input
                              {...stylex.attrs(common.control, styles.autoWidth)}
                              type="checkbox"
                              checked={accepted().includes(template.id)}
                              onChange={(e) => {
                                const next = e.currentTarget.checked
                                  ? [...accepted(), template.id]
                                  : accepted().filter((id) => id !== template.id);
                                edit(index, { templates: next.length ? next : undefined });
                              }}
                            />
                            {template.name}
                          </label>
                        );
                      }}
                    </For>
                  </div>
                </fieldset>
              </Show>
              <Show when={field().kind === "group"}>
                <fieldset {...stylex.attrs(styles.group)}>
                  <legend {...stylex.attrs(styles.groupLegend)}>
                    Fields in each {field().label || "group"} entry
                  </legend>
                  <FieldListEditor
                    fields={field().fields ?? []}
                    itemTypes={p.itemTypes}
                    templates={p.templates}
                    inGroup
                    onChange={(fields) => edit(index, { fields })}
                  />
                </fieldset>
              </Show>
            </div>
          );
        }}
      </For>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        onClick={() => p.onChange([...p.fields, newField()])}
      >
        {p.inGroup ? "Add entry field" : "Add field"}
      </button>
    </>
  );
}
/** Says what a field starts with, such as "Starts as Nyhed". */
function startSummary(field: Field) {
  if (field.kind === "boolean") return `Starts as ${field.default ? "yes" : "no"}`;
  if (field.default === undefined) return "Starts empty";
  if (field.kind === "date") return "Starts as the day it is created";
  const option = field.options?.find((option) => option.value === field.default);
  return `Starts as ${option?.label ?? field.default}`;
}
/** Says how large a field's image is shown, such as "Display size: 800 × 450 px, cropped". */
function sizeSummary(size: DisplaySize | undefined) {
  if (!size) return "Display size: as large as it fits";
  return size.height
    ? `Display size: ${size.width} × ${size.height} px, cropped`
    : `Display size: ${size.width} px wide`;
}
/** Chooses how large the image in a media field is shown. */
function FieldSize(p: {
  size: DisplaySize | undefined;
  onChange: (size: DisplaySize | undefined) => void;
}) {
  const pixels = (e: { currentTarget: HTMLInputElement }) =>
    Number(e.currentTarget.value) || undefined;
  return (
    <>
      <div {...stylex.attrs(styles.row)}>
        <label {...stylex.attrs(common.label)}>
          Width in pixels
          <input
            {...stylex.attrs(common.control)}
            type="number"
            min="1"
            max="10000"
            value={p.size?.width ?? ""}
            onInput={(e) => {
              const width = pixels(e);
              if (width) p.onChange({ ...p.size, width });
            }}
            // Not while typing, or clearing the width to type another would lose the height.
            onChange={(e) => {
              if (!pixels(e)) p.onChange(undefined);
            }}
          />
        </label>
        <label {...stylex.attrs(common.label)}>
          Height in pixels
          <input
            {...stylex.attrs(common.control)}
            type="number"
            min="1"
            max="10000"
            disabled={!p.size}
            value={p.size?.height ?? ""}
            onInput={(e) => p.size && p.onChange({ width: p.size.width, height: pixels(e) })}
          />
        </label>
      </div>
      <p {...stylex.attrs(styles.small)}>
        Images shrink on small screens. Without a height, each image keeps its own shape. With one,
        the edges are cut off to fit, and the uploaded file stays as it is.
      </p>
    </>
  );
}
/** Chooses what a field starts with when an editor creates a page, component, shared item or entry. */
function FieldStart(p: { field: Field; onChange: (value: FieldValue | undefined) => void }) {
  const checkbox = () => p.field.kind === "date" || p.field.kind === "boolean";
  return (
    <Show
      when={checkbox()}
      fallback={
        <label {...stylex.attrs(common.label)}>
          Starts as
          <Show
            when={p.field.kind === "select"}
            fallback={
              <input
                {...stylex.attrs(common.control)}
                type={p.field.kind === "number" ? "number" : "text"}
                step="any"
                value={String(p.field.default ?? "")}
                onChange={(e) => {
                  const value = e.currentTarget.value.trim();
                  p.onChange(
                    value ? (p.field.kind === "number" ? Number(value) : value) : undefined,
                  );
                }}
              />
            }
          >
            <select
              {...stylex.attrs(common.control)}
              value={String(p.field.default ?? "")}
              onChange={(e) => p.onChange(e.currentTarget.value || undefined)}
            >
              <option value="">Nothing chosen</option>
              <For each={p.field.options}>
                {(option) => <option value={option.value}>{option.label}</option>}
              </For>
            </select>
          </Show>
        </label>
      }
    >
      <label {...stylex.attrs(common.label, styles.check)}>
        <input
          {...stylex.attrs(common.control, styles.autoWidth)}
          type="checkbox"
          checked={!!p.field.default}
          onChange={(e) =>
            p.onChange(
              e.currentTarget.checked ? (p.field.kind === "date" ? "today" : true) : undefined,
            )
          }
        />
        {p.field.kind === "date" ? "Start as the day it is created" : "Start as yes"}
      </label>
    </Show>
  );
}
function SelectOptions(p: {
  options: SelectOption[];
  /** Whether the field is part of a group field. */
  inGroup?: boolean;
  onChange: (options: SelectOption[]) => void;
}) {
  const edit = (index: number, change: Partial<SelectOption>) =>
    p.onChange(p.options.map((o, n) => (n === index ? { ...o, ...change } : o)));
  return (
    <fieldset {...stylex.attrs(styles.fieldset)}>
      <legend {...stylex.attrs(styles.small, p.inGroup && styles.groupLegend)}>Options</legend>
      <For each={p.options.map((_, index) => index)}>
        {(index) => (
          <div {...stylex.attrs(styles.row)}>
            <label {...stylex.attrs(common.label)}>
              Stored value
              <input
                {...stylex.attrs(common.control)}
                required
                value={p.options[index].value}
                onInput={(e) => edit(index, { value: e.currentTarget.value })}
              />
            </label>
            <label {...stylex.attrs(common.label)}>
              Label
              <span {...stylex.attrs(styles.check)}>
                <input
                  {...stylex.attrs(common.control)}
                  required
                  value={p.options[index].label}
                  onInput={(e) => edit(index, { label: e.currentTarget.value })}
                />
                <button
                  type="button"
                  {...stylex.attrs(common.button, common.danger)}
                  aria-label={`Remove option ${p.options[index].label}`}
                  onClick={() => p.onChange(p.options.filter((_, n) => n !== index))}
                >
                  Remove
                </button>
              </span>
            </label>
          </div>
        )}
      </For>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        onClick={() => p.onChange([...p.options, { value: "", label: "" }])}
      >
        Add option
      </button>
    </fieldset>
  );
}
function RichTextOptions(p: {
  field: Field;
  /** Whether the field is part of a group field. */
  inGroup?: boolean;
  onChange: (config: RichTextConfig) => void;
}) {
  const features = () => p.field.richtext?.features ?? defaultRichTextFeatures;
  const icons = () => p.field.richtext?.icons ?? [];
  return (
    <fieldset {...stylex.attrs(styles.fieldset)}>
      <legend {...stylex.attrs(common.label, p.inGroup && styles.groupLegend)}>
        {p.field.label} rich text options
      </legend>
      <p {...stylex.attrs(styles.small)}>
        Choose the formatting editors can use. Remove formatting from drafts before disabling it.
      </p>
      <details {...stylex.attrs(styles.formats)}>
        <summary {...stylex.attrs(styles.moreSummary)}>
          {richTextFeatures
            .filter((f) => features().includes(f.id))
            .map((f) => f.label)
            .join(", ") || "No formatting"}
        </summary>
        <div {...stylex.attrs(styles.checks, styles.formatButtons)}>
          <For each={richTextFeatures}>
            {(feature) => (
              <button
                type="button"
                {...stylex.attrs(common.button, features().includes(feature.id) && common.selected)}
                aria-pressed={features().includes(feature.id) ? "true" : "false"}
                onClick={() =>
                  p.onChange({
                    ...p.field.richtext,
                    features: features().includes(feature.id)
                      ? features().filter((id) => id !== feature.id)
                      : [...features(), feature.id],
                  })
                }
              >
                {feature.label}
              </button>
            )}
          </For>
          <button
            type="button"
            {...stylex.attrs(common.button)}
            onClick={() =>
              p.onChange({
                ...p.field.richtext,
                features:
                  features().length === richTextFeatures.length ? [] : defaultRichTextFeatures,
              })
            }
          >
            {features().length === richTextFeatures.length ? "Clear all" : "Select all"}
          </button>
        </div>
      </details>
      <p {...stylex.attrs(styles.small)}>
        Site icons use images you host, including SVG. Use a stable ID, a readable label, and a site
        path or HTTPS URL.
      </p>
      <For each={icons().map((_, index) => index)}>
        {(index) => {
          const icon = () => icons()[index];
          const patch = (values: Partial<ReturnType<typeof icon>>) =>
            p.onChange({
              ...p.field.richtext,
              icons: icons().map((item, i) => (i === index ? { ...item, ...values } : item)),
            });
          return (
            <div {...stylex.attrs(styles.rule)}>
              <div {...stylex.attrs(styles.row)}>
                <label {...stylex.attrs(common.label)}>
                  Icon ID
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    pattern="[a-zA-Z0-9_\-]+"
                    value={icon().id}
                    onInput={(e) => patch({ id: e.currentTarget.value })}
                  />
                </label>
                <label {...stylex.attrs(common.label)}>
                  Icon label
                  <input
                    {...stylex.attrs(common.control)}
                    required
                    value={icon().label}
                    onInput={(e) => patch({ label: e.currentTarget.value })}
                  />
                </label>
              </div>
              <label {...stylex.attrs(common.label)}>
                Icon image URL
                <input
                  {...stylex.attrs(common.control)}
                  required
                  value={icon().src}
                  placeholder="/assets/icons/star.svg"
                  onInput={(e) => patch({ src: e.currentTarget.value })}
                />
              </label>
              <button
                {...stylex.attrs(common.button, common.danger)}
                type="button"
                onClick={() =>
                  p.onChange({ ...p.field.richtext, icons: icons().filter((_, i) => i !== index) })
                }
              >
                Remove icon
              </button>
            </div>
          );
        }}
      </For>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        onClick={() =>
          p.onChange({ ...p.field.richtext, icons: [...icons(), { id: "", label: "", src: "" }] })
        }
      >
        Add site icon
      </button>
    </fieldset>
  );
}
