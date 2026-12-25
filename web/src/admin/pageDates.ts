import type { Bootstrap, Field, Fields, PageSummary, Template } from "../types";
import { localDay } from "../lib/time.ts";

export interface PageDate {
  /** `YYYY-MM-DD`, or empty when nothing dates the page. */
  day: string;
  /** Whether `day` is when the draft was last saved, because the page has no date of its own. */
  saved: boolean;
  /** When the draft was last saved, in Unix seconds. */
  savedAt: number;
}

/** The first date among `fields` that has a value: an article's date rather than its later update. */
export function firstDate(fields: Field[], values: Fields) {
  for (const field of fields) {
    const value = field.kind === "date" ? values[field.name] : undefined;
    if (typeof value === "string" && value) return value;
  }
  return "";
}

/** The day that each page is sorted by when the newest come first. */
export function pageDates(
  pages: readonly PageSummary[],
  templates: readonly Template[],
  edits: Bootstrap["edits"],
) {
  const fields = new Map(templates.map((template) => [template.id, template.fields ?? []]));
  const saves = new Map(edits.map((edit) => [edit.page_id, edit.edited_at]));
  return new Map(
    pages.map((page): [string, PageDate] => {
      const savedAt = saves.get(page.id) ?? 0;
      const own = firstDate(fields.get(page.template_id) ?? [], page.fields ?? {});
      const day = own || (savedAt ? localDay(new Date(savedAt * 1000)) : "");
      return [page.id, { day, saved: !own, savedAt }];
    }),
  );
}

/** Orders pages by day, newest first; the latest save comes first within a day. */
export const newestFirst = (dates: Map<string, PageDate>) => (a: PageSummary, b: PageSummary) => {
  const [x, y] = [dates.get(a.id), dates.get(b.id)];
  const [day, other] = [x?.day ?? "", y?.day ?? ""];
  if (day !== other) return day < other ? 1 : -1;
  return (y?.savedAt ?? 0) - (x?.savedAt ?? 0) || a.title.localeCompare(b.title);
};
