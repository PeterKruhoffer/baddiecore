import type {
  Component,
  ComponentType,
  Content,
  Field,
  Fields,
  FieldValue,
  Item,
  ItemContent,
  Media,
  MemberGroup,
  PageLink,
  Region,
} from "../types";
import { componentsIn } from "./components.ts";
import {
  audienceLabel,
  entries,
  formatDate,
  isUnset,
  referencedIds,
  shownToLabel,
  text,
} from "./fields.ts";
import { richTextDocument, richTextPlainText } from "./richtext.ts";

/** A run of words that both versions have, or only one of them. */
export interface TextPart {
  kind: "same" | "added" | "removed";
  text: string;
}
export interface FieldChange {
  field: Field;
  before?: FieldValue;
  after?: FieldValue;
  /** What to read about the change; an image has none, because it is looked at. */
  parts: TextPart[];
  /** A change that the words do not show. */
  note?: string;
}
export interface ComponentChange {
  id: string;
  /** The component type's name. */
  name: string;
  kind: "added" | "removed" | "changed" | "moved";
  /** Set beside `changed` when it also moved. */
  moved: boolean;
  /** Every field that has a value for an added or removed component, else those that differ. */
  fields: FieldChange[];
}
/** What a submission changes, compared with the version that readers see. */
export interface Changes {
  /** The page's own fields, or the shared item's. */
  fields: FieldChange[];
  components: ComponentChange[];
}
/** Names for the IDs that fields hold. */
export interface Names {
  media: Media[];
  links: PageLink[];
  items: Pick<Item, "id" | "name">[];
  groups?: MemberGroup[];
}

/** Above this many comparisons, a text counts as rewritten where it differs. */
const MAX_COMPARISONS = 4_000_000;

/** The longest list of positions `[in a, in b]` that hold the same thing in the same order. */
function align<T>(a: T[], b: T[]): [number, number][] {
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (
    end < a.length - start &&
    end < b.length - start &&
    a[a.length - 1 - end] === b[b.length - 1 - end]
  )
    end++;
  const rows = a.length - start - end;
  const columns = b.length - start - end;
  const pairs: [number, number][] = Array.from({ length: start }, (_, i) => [i, i]);
  if (rows * columns && rows * columns <= MAX_COMPARISONS) {
    // longest[i, j]: how much a from i and b from j have in common.
    const width = columns + 1;
    const longest = new Uint32Array((rows + 1) * width);
    for (let i = rows - 1; i >= 0; i--)
      for (let j = columns - 1; j >= 0; j--)
        longest[i * width + j] =
          a[start + i] === b[start + j]
            ? longest[(i + 1) * width + j + 1] + 1
            : Math.max(longest[(i + 1) * width + j], longest[i * width + j + 1]);
    for (let i = 0, j = 0; i < rows && j < columns;) {
      if (a[start + i] === b[start + j]) pairs.push([start + i++, start + j++]);
      else if (longest[(i + 1) * width + j] >= longest[i * width + j + 1]) i++;
      else j++;
    }
  }
  for (let i = end; i > 0; i--) pairs.push([a.length - i, b.length - i]);
  return pairs;
}

/** Words, amounts such as 1.450 or 12:30, spaces and signs. */
const words = (value: string) =>
  value.match(/\s+|\p{N}+(?:[.,:/-]\p{N}+)*|[\p{L}\p{N}]+|[^\s\p{L}\p{N}]/gu) ?? [];

/** Two texts word by word. Changes with next to nothing between them are read as one. */
export function textChanges(before: string, after: string): TextPart[] {
  const a = words(before);
  const b = words(after);
  const parts: TextPart[] = [];
  let removed = "";
  let added = "";
  let same = "";
  const flush = () => {
    if (removed) parts.push({ kind: "removed", text: removed });
    if (added) parts.push({ kind: "added", text: added });
    removed = added = "";
  };
  let [i, j] = [0, 0];
  for (const [x, y] of [...align(a, b), [a.length, b.length]]) {
    if (x > i || y > j) {
      if (same && (same.trim().length > 2 || !(removed || added))) {
        flush();
        parts.push({ kind: "same", text: same });
      } else {
        removed += same;
        added += same;
      }
      same = "";
      removed += a.slice(i, x).join("");
      added += b.slice(j, y).join("");
    }
    same += a[x] ?? "";
    [i, j] = [x + 1, y + 1];
  }
  flush();
  if (same) parts.push({ kind: "same", text: same });
  return parts;
}

/** The most of a new or removed text to show in a list. The page shows all of it. */
const LONGEST = 400;

/** `parts` with long unchanged stretches cut to the words next to a change. */
export function excerpt(parts: TextPart[], around = 45): TextPart[] {
  return parts.map((part, index) => {
    if (part.kind !== "same")
      return part.text.length > LONGEST
        ? { ...part, text: `${part.text.slice(0, LONGEST).replace(/\S*$/, "")}…` }
        : part;
    const head = index > 0 ? part.text.slice(0, around).replace(/\S*$/, "") : "";
    const tail = index < parts.length - 1 ? part.text.slice(-around).replace(/^\S*/, "") : "";
    return part.text.length > head.length + tail.length + 20
      ? { kind: "same", text: `${head}…${tail}` }
      : part;
  });
}

function equal(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || !a || !b) return false;
  const [x, y] = [a, b] as Record<string, unknown>[];
  const keys = new Set([...Object.keys(x), ...Object.keys(y)]);
  return [...keys].every((key) => equal(x[key], y[key]));
}

/** A value as a reader would say it, with names in place of IDs. */
function valueText(field: Field, value: FieldValue | undefined, names: Names): string {
  if (field.kind === "boolean") return value === true ? "Yes" : "No";
  if (typeof value === "number") return String(value);
  if (field.kind === "group")
    return entries(value)
      .map((entry) =>
        (field.fields ?? [])
          .filter((sub) => !isUnset(sub, entry[sub.name]))
          .map((sub) => `${sub.label}: ${valueText(sub, entry[sub.name], names)}`)
          .join("\n"),
      )
      .join("\n\n");
  if (field.kind === "item" || field.kind === "items")
    return referencedIds(value)
      .map((id) => names.items.find((item) => item.id === id)?.name ?? "an item that is not live")
      .join(", ");
  if (field.kind === "pages")
    return referencedIds(value)
      .map((id) => names.links.find((link) => link.id === id)?.title ?? "a page that is not live")
      .join(", ");
  const raw = text(value);
  if (!raw) return "";
  if (field.kind === "richtext") return richTextPlainText(raw, field.richtext).trim();
  if (field.kind === "media" || field.kind === "file")
    return names.media.find((item) => item.id === raw)?.filename ?? raw;
  if (field.kind === "page") return names.links.find((link) => link.id === raw)?.title ?? raw;
  if (field.kind === "select")
    return field.options?.find((option) => option.value === raw)?.label ?? raw;
  return field.kind === "date" ? formatDate(raw) : raw;
}

/** The addresses that the links in rich text lead to. */
function linkedTo(value: string): string[] {
  const found: string[] = [];
  const visit = (node: ReturnType<typeof richTextDocument>) => {
    for (const mark of node.marks ?? [])
      if (mark.type === "link" && found.at(-1) !== mark.attrs?.href) found.push(mark.attrs?.href);
    node.content?.forEach(visit);
  };
  visit(richTextDocument(value));
  return found;
}

/** What two values of a field differ in, or nothing when readers get the same from both. */
function fieldChange(
  field: Field,
  before: FieldValue | undefined,
  after: FieldValue | undefined,
  names: Names,
): FieldChange[] {
  if (isUnset(field, before) && isUnset(field, after)) return [];
  const change = { field, before, after };
  if (field.kind === "media")
    return before === after ? [] : [{ ...change, parts: [] satisfies TextPart[] }];
  const parts = textChanges(valueText(field, before, names), valueText(field, after, names));
  const reworded = parts.some((part) => part.kind !== "same");
  if (field.kind === "richtext") {
    const [a, b] = [text(before), text(after)];
    const [from, to] = [linkedTo(a), linkedTo(b)];
    if (from.length && to.length && !equal(from, to))
      return [
        {
          ...change,
          parts: reworded ? parts : [],
          note: `Links went to ${from.join(", ")} and now go to ${to.join(", ")}.`,
        },
      ];
    if (!reworded)
      return equal(richTextDocument(a), richTextDocument(b))
        ? []
        : [{ ...change, parts: [], note: "The words are the same. Links or formatting changed." }];
  }
  if (reworded) return [{ ...change, parts }];
  return equal(before, after)
    ? []
    : [{ ...change, parts: [], note: "The words are the same. Something else in it changed." }];
}

/** The fields whose values differ. `definitions` name each field once; the first one counts. */
function fieldChanges(definitions: Field[], before: Fields, after: Fields, names: Names) {
  const fields = new Map<string, Field>();
  for (const field of definitions) if (!fields.has(field.name)) fields.set(field.name, field);
  return [...fields.values()].flatMap((field) =>
    fieldChange(field, before[field.name], after[field.name], names),
  );
}

/** The components of a page from top to bottom, each before those inside it. */
function inReadingOrder({ page, template, component_types }: Content): Component[] {
  const inside = (regions: Region[], parent?: string): Component[] =>
    regions.flatMap((region) =>
      componentsIn(page.components, region.name, parent).flatMap((component) => [
        component,
        ...inside(typeOf(component, component_types)?.regions ?? [], component.id),
      ]),
    );
  return inside(template.regions);
}
const typeOf = (component: Component, types: ComponentType[]) =>
  types.find((type) => type.id === component.type_id);

/** The components in both versions that another one now comes before, or that changed region. */
function movedComponents(before: Component[], after: Component[]): Set<string> {
  const old = new Map(before.map((component) => [component.id, component]));
  const place = ({ parent, region }: Component) => `${parent ?? ""}/${region}`;
  const stayed = after.filter((c) => old.has(c.id) && place(old.get(c.id)!) === place(c));
  const moved = new Set(after.filter((c) => old.has(c.id) && !stayed.includes(c)).map((c) => c.id));
  for (const at of new Set(stayed.map(place))) {
    const now = stayed.filter((c) => place(c) === at).map((c) => c.id);
    const then = before.map((c) => c.id).filter((id) => now.includes(id));
    const kept = new Set(align(then, now).map(([, index]) => now[index]));
    for (const id of now) if (!kept.has(id)) moved.add(id);
  }
  return moved;
}

function componentChanges(live: Content, content: Content, names: Names): ComponentChange[] {
  const before = inReadingOrder(live);
  const after = inReadingOrder(content);
  const old = new Map(before.map((component) => [component.id, component]));
  const ids = new Set(after.map((component) => component.id));
  const moved = movedComponents(before, after);
  const describe = (
    kind: ComponentChange["kind"],
    component: Component,
    from: Fields,
    to: Fields,
    previous?: Component,
  ): ComponentChange => {
    const [now, then] = [content, live].map((c) => typeOf(component, c.component_types));
    return {
      id: component.id,
      name: (now ?? then)?.name ?? component.type_id,
      kind,
      moved: moved.has(component.id),
      fields: [
        ...fieldChanges(
          [textField("shown_to", "Who sees it")],
          { shown_to: previous ? shownToLabel(previous.shown_to, names.groups ?? []) : "" },
          {
            shown_to:
              previous || component.shown_to
                ? shownToLabel(component.shown_to, names.groups ?? [])
                : "",
          },
          names,
        ),
        ...fieldChanges([...(now?.fields ?? []), ...(then?.fields ?? [])], from, to, names),
      ],
    };
  };
  const changes = after.flatMap((component): ComponentChange[] => {
    const previous = old.get(component.id);
    if (!previous) return [describe("added", component, {}, component.fields)];
    const change = describe("changed", component, previous.fields, component.fields, previous);
    if (change.fields.length) return [change];
    return change.moved ? [{ ...change, kind: "moved" }] : [];
  });
  // A removed component is listed where it was: after the nearest one above it in the list.
  before.forEach((component, index) => {
    if (ids.has(component.id)) return;
    const above = before.slice(0, index).map((c) => c.id);
    const next = 1 + Math.max(-1, ...changes.map((c, i) => (above.includes(c.id) ? i : -1)));
    changes.splice(next, 0, describe("removed", component, component.fields, {}));
  });
  return changes;
}

const textField = (name: string, label: string, kind: Field["kind"] = "text"): Field => ({
  name,
  label,
  kind,
  required: false,
});
const pageProperties = [
  textField("title", "Page title"),
  textField("slug", "Page path"),
  textField("aliases", "Route aliases", "textarea"),
  textField("audience", "Who can read it"),
  textField("template", "Template"),
];
const searchProperties = [
  textField("seo_title", "Title in search results"),
  textField("seo_description", "Description in search results"),
  textField("seo_image", "Picture when shared", "media"),
];
function propertiesOf({ page, template }: Content, groups?: MemberGroup[]): Fields {
  return {
    title: page.title,
    slug: page.slug,
    aliases: page.aliases.join("\n"),
    audience: audienceLabel(page.audience, groups),
    template: template.name,
    seo_title: page.seo.title,
    seo_description: page.seo.description,
    seo_image: page.seo.image ?? "",
  };
}

/** What `content` changes for readers of `live`. */
export function pageChanges(live: Content, content: Content, names: Names): Changes {
  const [from, to] = [propertiesOf(live, names.groups), propertiesOf(content, names.groups)];
  return {
    fields: [
      ...fieldChanges(pageProperties, from, to, names),
      ...fieldChanges(
        [...(content.template.fields ?? []), ...(live.template.fields ?? [])],
        live.page.fields ?? {},
        content.page.fields ?? {},
        names,
      ),
      ...fieldChanges(searchProperties, from, to, names),
    ],
    components: componentChanges(live, content, names),
  };
}

/** What a submitted shared item changes on every page that shows it. */
export function itemChanges(live: ItemContent, content: ItemContent, names: Names): Changes {
  return {
    fields: [
      ...fieldChanges(
        [textField("name", "Name")],
        { name: live.item.name },
        { name: content.item.name },
        names,
      ),
      ...fieldChanges(
        [...content.item_type.fields, ...live.item_type.fields],
        live.item.fields,
        content.item.fields,
        names,
      ),
    ],
    components: [],
  };
}
