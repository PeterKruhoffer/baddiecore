import type { Field, FieldValue, Fields, Page, PageLink } from "../types";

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
