import type {
  Audience,
  Bootstrap,
  Component,
  ComponentType,
  Content,
  Field,
  FieldKind,
  FieldValue,
  Fields,
  Item,
  ItemType,
  MemberGroup,
  Page,
  PageSummary,
  PageLink,
  RichTextFeature,
  RichTextIcon,
  ShownTo,
  Template,
} from "../types";
import { defaultRichTextFeatures, richTextPlainText } from "./richtext.ts";
import { localDay } from "./time.ts";

/** The string of a text-like field, or "" for a missing or differently shaped value. */
export const text = (value: FieldValue | undefined) => (typeof value === "string" ? value : "");

/** The entries of a group field, or none. */
export const entries = (value: FieldValue | undefined): Fields[] =>
  Array.isArray(value) ? value.filter((entry) => typeof entry !== "string") : [];

/** The IDs in a page, pages, item or items field, in order. */
export function referencedIds(value: FieldValue | undefined): string[] {
  if (Array.isArray(value)) return value.filter((item) => typeof item === "string");
  return typeof value === "string" && value ? [value] : [];
}

/** Whether readers see nothing of a value. A switch that is off counts as unset. */
export const isUnset = (field: Field, value: FieldValue | undefined) =>
  value === undefined ||
  value === false ||
  (Array.isArray(value) && !value.length) ||
  (typeof value === "string" &&
    !(field.kind === "richtext" ? richTextPlainText(value, field.richtext) : value).trim());

/** The values of the fields that have a default, with `today` as the viewer's date. */
export const defaultFields = (fields: Field[]): Fields =>
  Object.fromEntries(
    fields.flatMap((field) => {
      if (field.default === undefined) return [];
      return [[field.name, field.kind === "date" ? localDay(new Date()) : field.default]];
    }),
  );

/** Starting values for a new component, shared item or group entry: its defaults, and otherwise empty strings, false and empty lists. */
export function emptyFields(fields: Field[]): Fields {
  const values: Fields = {};
  for (const field of fields) {
    if (field.kind === "boolean") values[field.name] = false;
    else if (["group", "pages", "items"].includes(field.kind)) values[field.name] = [];
    else if (field.kind !== "number") values[field.name] = "";
  }
  return { ...values, ...defaultFields(fields) };
}

/** Whether a new component shows the field's label as its text, so that it is visible at once. */
const startsWithLabel = (field: Field) =>
  field.required && ["text", "textarea", "richtext"].includes(field.kind);

/** Values that make a new component visible at once: required text shows its label until edited. */
export function starterFields(fields: Field[]): Fields {
  const values = emptyFields(fields);
  for (const field of fields) {
    if (!field.required || field.default !== undefined) continue;
    if (startsWithLabel(field)) values[field.name] = field.label;
    if (field.kind === "select") values[field.name] = field.options?.[0]?.value ?? "";
  }
  return values;
}

/** Text from `starterFields` that readers would see, because nobody has replaced it. */
export const placeholders = (components: Component[], types: ComponentType[]) => {
  const isHidden = (component?: Component): boolean =>
    !!component &&
    (!!component.hidden || isHidden(components.find((c) => c.id === component.parent)));
  return components.flatMap((component) => {
    const type = types.find((t) => t.id === component.type_id);
    if (!type || isHidden(component)) return [];
    return type.fields
      .filter((field) => {
        const value = text(component.fields[field.name]);
        const shown = field.kind === "richtext" ? richTextPlainText(value, field.richtext) : value;
        return startsWithLabel(field) && shown.trim() === field.label.trim();
      })
      .map((field) => ({ component: type.name, text: field.label }));
  });
};

/**
 * Values for the component that takes the second part of a text that is split. Choices, such as a
 * color, and what must be filled in carry over; other text and pictures stay with the first part.
 */
export function secondHalf(fields: Field[], values: Fields, split: string, after: string): Fields {
  const second = { ...starterFields(fields), [split]: after };
  for (const { name, kind, required } of fields) {
    const carried = ["select", "boolean", "number"].includes(kind) || (required && !second[name]);
    if (name !== split && carried && values[name] !== undefined) second[name] = values[name];
  }
  return second;
}

export interface PageField {
  kind: FieldKind;
  label: string;
  value: string;
  features: RichTextFeature[];
  icons: RichTextIcon[];
}
const pageFieldKinds: FieldKind[] = ["text", "textarea", "richtext", "media", "file"];

/**
 * The fields an app can edit on the page, by path. A group entry's field is
 * `<group>/<index>/<field>`. Everything else is edited in the settings panel.
 */
export function pageFields(
  fields: Field[],
  values: Fields,
  prefix = "",
): Record<string, PageField> {
  const found: Record<string, PageField> = {};
  for (const field of fields) {
    const path = prefix + field.name;
    if (field.kind === "group")
      entries(values[field.name]).forEach((entry, index) =>
        Object.assign(found, pageFields(field.fields ?? [], entry, `${path}/${index}/`)),
      );
    else if (pageFieldKinds.includes(field.kind))
      found[path] = {
        kind: field.kind,
        label: field.label,
        value: text(values[field.name]),
        features: field.richtext?.features ?? defaultRichTextFeatures,
        icons: field.richtext?.icons ?? [],
      };
  }
  return found;
}

/**
 * Keys an editor row by its field's definition, so that a reload keeps the row and what the editor
 * is doing in it, while a changed definition still makes a new one.
 */
export const fieldKey = (field: Field) => JSON.stringify(field);

/** `values` with the field at `path` changed; `undefined` removes it. */
export function setField(values: Fields, path: string, value: FieldValue | undefined): Fields {
  const [name, index, rest] = path.split("/");
  if (rest !== undefined)
    return {
      ...values,
      [name]: entries(values[name]).map((entry, n) =>
        n === Number(index) ? setField(entry, rest, value) : entry,
      ),
    };
  const copy = { ...values };
  if (value === undefined) delete copy[name];
  else copy[name] = value;
  return copy;
}

/** The fields of a shared item that an app can edit on the page, and its name as `name`. */
export const itemPageFields = (item: Item, type: ItemType): Record<string, PageField> => ({
  name: { kind: "text", label: "Name", value: item.name, features: [], icons: [] },
  ...pageFields(type.fields, item.fields),
});

/** `item` with the field at `path` changed, where `name` is its name unless the type has such a field. */
export const setItemField = (item: Item, type: ItemType, path: string, value: string): Item =>
  path === "name" && !type.fields.some((f) => f.name === "name")
    ? { ...item, name: value }
    : { ...item, fields: setField(item.fields, path, value) };

/** The page's own fields that an app can edit on the page, and its title as `title`. */
export const ownPageFields = (page: Page, template?: Template): Record<string, PageField> => ({
  title: { kind: "text", label: "Page title", value: page.title, features: [], icons: [] },
  ...pageFields(template?.fields ?? [], page.fields ?? {}),
});

/** `page` with its own field at `path` changed; `title` is its title unless the template has such a field. */
export const setPageField = (
  page: Page,
  template: Template | undefined,
  path: string,
  value: string,
): Page =>
  path === "title" && !template?.fields?.some((f) => f.name === "title")
    ? { ...page, title: value }
    : { ...page, fields: setField(page.fields ?? {}, path, value) };

/** The shared items that `values` name directly, group entries included. */
export const usedItems = (fields: Field[], values: Fields): string[] =>
  fields.flatMap((field) => {
    const value = values[field.name];
    if (field.kind === "item" || field.kind === "items") return referencedIds(value);
    if (field.kind === "group")
      return entries(value).flatMap((entry) => usedItems(field.fields ?? [], entry));
    return [];
  });

/** The shared items that a page's draft names directly, each once. */
export const pageItems = (page: Page, templates: Template[], componentTypes: ComponentType[]) => [
  ...new Set([
    ...usedItems(templates.find((t) => t.id === page.template_id)?.fields ?? [], page.fields ?? {}),
    ...page.components.flatMap((component) =>
      usedItems(
        componentTypes.find((c) => c.id === component.type_id)?.fields ?? [],
        component.fields,
      ),
    ),
  ]),
];

/**
 * The components of a live page that show a shared item, directly or through other items. None
 * when a field of the page itself does, because then everyone who can read the page gets it.
 */
export function componentsWith(item: string, { page, template, component_types, items }: Content) {
  const shows = new Set([item]);
  const has = (fields: Field[] | undefined, values: Fields | undefined) =>
    usedItems(fields ?? [], values ?? {}).some((id) => shows.has(id));
  for (let before = 0; before < shows.size;) {
    before = shows.size;
    for (const other of items) if (has(other.definitions, other.fields)) shows.add(other.id);
  }
  if (has(template.fields, page.fields)) return [];
  return page.components
    .filter((c) => has(component_types.find((t) => t.id === c.type_id)?.fields, c.fields))
    .map((c) => c.id);
}

/** What readers see of an item: this draft, an older version, or nothing. */
export const itemStatus = (item: Pick<Item, "revision" | "published_revision">) =>
  item.published_revision === null
    ? ({ key: "never", label: "Not live" } as const)
    : item.published_revision === item.revision
      ? ({ key: "published", label: "Live" } as const)
      : ({ key: "draft", label: "Live, newer draft" } as const);

/** What readers see of a page: this draft, an older version, or nothing. */
export const pageStatus = (
  page: Pick<PageSummary, "revision" | "published_revision">,
  everPublished: boolean,
) =>
  page.published_revision === null
    ? everPublished
      ? ({ key: "unpublished", label: "Unpublished" } as const)
      : ({ key: "never", label: "Never published" } as const)
    : page.published_revision === page.revision
      ? ({ key: "published", label: "Published" } as const)
      : ({ key: "draft", label: "Draft changes" } as const);

/** Names of the groups, for a sentence or label. One that is not in the list shows its ID. */
export const groupNames = (ids: string[], groups: MemberGroup[]) =>
  ids.map((id) => groups.find((group) => group.id === id)?.name ?? id).join(", ");

export const audienceLabel = (audience: Audience, groups: MemberGroup[] = []) =>
  audience === "public"
    ? "Everyone"
    : audience === "members"
      ? "Members only"
      : groups.length
        ? `Only ${groupNames(audience.groups, groups)}`
        : "Certain members only";

/** Whether nobody is in `audience` who is not in `other`. The server's `Audience::is_within`. */
export const isWithin = (audience: Audience, other: Audience) =>
  other === "public" ||
  (audience !== "public" &&
    (other === "members" ||
      (audience !== "members" && audience.groups.every((id) => other.groups.includes(id)))));

/** Who sees a component. `versions` says that it has other versions, for other visitors. */
export const shownToLabel = (
  shown_to: ShownTo | undefined,
  groups: MemberGroup[],
  versions = false,
) =>
  !shown_to
    ? versions
      ? "Everyone else"
      : "Everyone"
    : shown_to === "guests"
      ? "Not signed in"
      : shown_to === "members"
        ? "All members"
        : groupNames(shown_to.groups, groups) || "Nobody yet";

/** Who can read the live version of each page that is not for everyone. */
export const liveAudiences = (
  data: Pick<Bootstrap, "live_for_members" | "live_groups">,
): LiveAudiences =>
  Object.fromEntries(
    data.live_for_members.map((id) => [
      id,
      data.live_groups[id] ? { groups: data.live_groups[id] } : "members",
    ]),
  );
export type LiveAudiences = Record<string, Audience>;

export const sameAudience = (one: Audience, other: Audience) =>
  typeof one === "object" && typeof other === "object"
    ? one.groups.length === other.groups.length &&
      one.groups.every((id) => other.groups.includes(id))
    : one === other;

/**
 * Who can read a page. A draft's choice counts once it is published, so until then the live page's
 * does. `personalized` says that some components of a page for everyone are not.
 */
export function audienceStatus(
  page: Pick<PageSummary, "audience" | "published_revision">,
  live: Audience = "public",
  personalized = false,
) {
  if (page.published_revision !== null && !sameAudience(page.audience, live))
    return live === "public"
      ? ({ key: "open", label: "Public until published" } as const)
      : ({ key: "members", label: `${audienceLabel(live)} until published` } as const);
  if (page.audience !== "public")
    return { key: "members", label: audienceLabel(page.audience) } as const;
  return personalized
    ? ({ key: "parts", label: "Parts for certain visitors" } as const)
    : ({ key: "public", label: audienceLabel("public") } as const);
}

/** Who can read a page, in a sentence: `Only Students can read it`. `before` is who could until then. */
export const whoCan = (audience: Audience, groups: MemberGroup[], before: Audience) =>
  audience === "public"
    ? "everyone"
    : audience === "members"
      ? typeof before === "object"
        ? "all members"
        : "only members"
      : audience.groups.length
        ? `only members of ${groupNames(audience.groups, groups)}`
        : "nobody";

/** Draft pages as links, for previews in the editor where nothing is published yet. */
export const draftLinks = (pages: PageSummary[]): PageLink[] =>
  pages.map(({ id, slug, title, audience }) => ({ id, slug, title, audience }));

/** Formats `YYYY-MM-DD` dates without shifting them across time zones. */
function dateFormatter(dateStyle: "long" | "medium") {
  // Making a formatter takes longer than using it, which shows in a list of thousands.
  const format = new Intl.DateTimeFormat(undefined, { dateStyle, timeZone: "UTC" });
  return (value: string) => {
    const [year, month, day] = value.split("-").map(Number);
    const date = new Date(Date.UTC(year, month - 1, day));
    return Number.isNaN(date.getTime()) ? value : format.format(date);
  };
}
/** A date as readers see it, such as December 24, 2026. */
export const formatDate = dateFormatter("long");
/** A date in the admin's lists, such as Dec 24, 2026. */
export const shortDate = dateFormatter("medium");
