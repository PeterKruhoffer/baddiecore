import type {
  Field,
  FieldKind,
  FieldValue,
  Fields,
  Page,
  PageLink,
  RichTextFeature,
  RichTextIcon,
} from "../types";
import { defaultRichTextFeatures } from "./richtext";

/** The string of a text-like field, or "" for a missing or differently shaped value. */
export const text = (value: FieldValue | undefined) => (typeof value === "string" ? value : "");

/** The items of a group field, or none. */
export const items = (value: FieldValue | undefined): Fields[] =>
  Array.isArray(value) ? value : [];

/** Starting values for a new block or group item: empty strings, false and no items. */
export function emptyFields(fields: Field[]): Fields {
  const values: Fields = {};
  for (const field of fields) {
    if (field.kind === "boolean") values[field.name] = false;
    else if (field.kind === "group") values[field.name] = [];
    else if (field.kind !== "number") values[field.name] = "";
  }
  return values;
}

/** Values that make a new block visible at once: required text shows its label until edited. */
export function starterFields(fields: Field[]): Fields {
  const values = emptyFields(fields);
  for (const field of fields) {
    if (!field.required) continue;
    if (["text", "textarea", "richtext"].includes(field.kind)) values[field.name] = field.label;
    if (field.kind === "select") values[field.name] = field.options?.[0]?.value ?? "";
  }
  return values;
}

export interface PageField {
  kind: FieldKind;
  label: string;
  value: string;
  features: RichTextFeature[];
  icons: RichTextIcon[];
}
const pageFieldKinds: FieldKind[] = ["text", "textarea", "richtext", "media"];

/**
 * The fields an app can edit on the page, by path. A group item's field is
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
      items(values[field.name]).forEach((item, index) =>
        Object.assign(found, pageFields(field.fields ?? [], item, `${path}/${index}/`)),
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

/** `values` with the field at `path` changed; `undefined` removes it. */
export function setField(values: Fields, path: string, value: FieldValue | undefined): Fields {
  const [name, index, rest] = path.split("/");
  if (rest !== undefined)
    return {
      ...values,
      [name]: items(values[name]).map((item, n) =>
        n === Number(index) ? setField(item, rest, value) : item,
      ),
    };
  const copy = { ...values };
  if (value === undefined) delete copy[name];
  else copy[name] = value;
  return copy;
}

/** Draft pages as links, for previews in the editor where nothing is published yet. */
export const draftLinks = (pages: Page[]): PageLink[] =>
  pages.map(({ id, slug, title }) => ({ id, slug, title }));

/** Formats a `YYYY-MM-DD` date for readers, without shifting it across time zones. */
export function formatDate(value: string) {
  const [year, month, day] = value.split("-").map(Number);
  const date = new Date(Date.UTC(year, month - 1, day));
  return Number.isNaN(date.getTime())
    ? value
    : new Intl.DateTimeFormat(undefined, { dateStyle: "long", timeZone: "UTC" }).format(date);
}
