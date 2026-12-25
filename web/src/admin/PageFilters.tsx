import { createMemo, createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Bootstrap, Edit, PageSummary } from "../types";
import { pageStatus } from "../lib/fields";
import { common } from "../common.stylex";
import { isBelow } from "./pageTree";

const styles = stylex.create({
  bar: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))",
    gap: "0 12px",
    alignItems: "end",
    marginBottom: 12,
    borderWidth: 0,
    padding: 0,
  },
  result: { display: "flex", alignItems: "center", gap: 12, minHeight: 40, margin: "0 0 12px" },
});

const statuses = {
  published: "Published",
  draft: "Draft changes",
  never: "Never published",
  unpublished: "Unpublished",
  review: "Waiting for review",
  scheduled: "Scheduled",
  expires: "Expires",
};
const unset = { status: "", section: "", author: "", from: "", to: "" };
/** The author choice for pages without a recorded one. No member can have an empty name. */
const NOBODY = " ";

/** The first moment of a `YYYY-MM-DD` day, or of the day after it, in the viewer's time zone. */
const dayStart = (day: string, after = 0) => {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date + after).getTime() / 1000;
};

export type PageListData = Pick<
  Bootstrap,
  | "pages"
  | "previously_published"
  | "live_for_members"
  | "live_groups"
  | "personalized"
  | "member_groups"
  | "edits"
  | "reviews"
  | "schedules"
  | "expiries"
>;

const storageKey = "baddie-page-filters";
function saved(): typeof unset {
  try {
    return { ...unset, ...JSON.parse(sessionStorage.getItem(storageKey) ?? "{}") };
  } catch {
    return unset;
  }
}

/** The chosen filters. Kept outside All pages and in this tab, so they last until someone clears them. */
export function createFilterChoice() {
  const [filters, setFilters] = createSignal(saved());
  return [
    filters,
    (next: typeof unset) => {
      setFilters(next);
      try {
        sessionStorage.setItem(storageKey, JSON.stringify(next));
      } catch {
        // Without storage, the filters last until the next reload.
      }
    },
  ] as const;
}

/** What All pages shows. Without a filter that is the whole tree. */
export function createPageFilters(
  data: () => PageListData,
  [filters, setFilters]: ReturnType<typeof createFilterChoice>,
) {
  const active = () => Object.values(filters()).some(Boolean);
  const edits = createMemo(() => new Map(data().edits.map((edit) => [edit.page_id, edit])));
  const everPublished = createMemo(() => new Set(data().previously_published));
  const inReview = createMemo(
    () => new Set(data().reviews.flatMap((r) => (r.status === "submitted" ? [r.id] : []))),
  );
  const scheduled = createMemo(() => new Set(data().schedules.map((s) => s.page_id)));
  const expiring = createMemo(() => new Set(data().expiries.map((e) => e.page_id)));
  const status = (page: PageSummary) => pageStatus(page, everPublished().has(page.id));
  const hasStatus = (page: PageSummary, wanted: string) =>
    wanted === "review"
      ? inReview().has(page.id)
      : wanted === "scheduled"
        ? scheduled().has(page.id)
        : wanted === "expires"
          ? expiring().has(page.id)
          : status(page).key === wanted;
  /** The pages that match every filter, by path. */
  const matches = createMemo(() => {
    const { status, section, author, from, to } = filters();
    return data()
      .pages.filter((page) => {
        const edit = edits().get(page.id);
        return (
          (!status || hasStatus(page, status)) &&
          (!section || page.slug === section || isBelow(page.slug, section)) &&
          (!author || (edit?.edited_by ?? NOBODY) === author) &&
          (!from || (!!edit && edit.edited_at >= dayStart(from))) &&
          (!to || (!!edit && edit.edited_at < dayStart(to, 1)))
        );
      })
      .sort((a, b) => a.slug.localeCompare(b.slug));
  });
  return { filters, setFilters, active, matches, status, edits };
}

/** Paths with pages below them, at most two levels deep, so that the menu stays short. */
function sections(pages: PageSummary[]) {
  const found = new Set<string>();
  for (const page of pages) {
    const parts = page.slug.split("/").filter(Boolean);
    if (parts.length > 1) found.add(`/${parts[0]}`);
    if (parts.length > 2) found.add(`/${parts[0]}/${parts[1]}`);
  }
  return [...found].sort((a, b) => a.localeCompare(b));
}

const authors = (edits: Edit[]) =>
  [...new Set(edits.flatMap((edit) => edit.edited_by ?? []))].sort((a, b) => a.localeCompare(b));

export function PageFilters(p: {
  filters: ReturnType<typeof createPageFilters>;
  pages: PageSummary[];
  edits: Edit[];
}) {
  const places = createMemo(() => sections(p.pages));
  const people = createMemo(() => authors(p.edits));
  const set = (name: keyof typeof unset, value: string) =>
    p.filters.setFilters({ ...p.filters.filters(), [name]: value });
  let first!: HTMLSelectElement;
  return (
    <>
      <fieldset {...stylex.attrs(styles.bar)} aria-label="Filter pages">
        <label {...stylex.attrs(common.label)}>
          Status
          <select
            {...stylex.attrs(common.control)}
            ref={(element) => {
              first = element;
            }}
            value={p.filters.filters().status}
            onChange={(e) => set("status", e.currentTarget.value)}
          >
            <option value="">Any status</option>
            <For each={Object.entries(statuses)}>
              {([key, label]) => <option value={key}>{label}</option>}
            </For>
          </select>
        </label>
        <label {...stylex.attrs(common.label)}>
          Section
          <select
            {...stylex.attrs(common.control)}
            value={p.filters.filters().section}
            onChange={(e) => set("section", e.currentTarget.value)}
          >
            <option value="">Whole site</option>
            <For each={places()}>{(path) => <option value={path}>{path}</option>}</For>
          </select>
        </label>
        <label {...stylex.attrs(common.label)}>
          Last edited by
          <select
            {...stylex.attrs(common.control)}
            value={p.filters.filters().author}
            onChange={(e) => set("author", e.currentTarget.value)}
          >
            <option value="">Anyone</option>
            <For each={people()}>{(id) => <option value={id}>{id}</option>}</For>
            <option value={NOBODY}>Not recorded</option>
          </select>
        </label>
        <label {...stylex.attrs(common.label)}>
          Edited from
          <input
            {...stylex.attrs(common.control)}
            type="date"
            max={p.filters.filters().to}
            value={p.filters.filters().from}
            onChange={(e) => set("from", e.currentTarget.value)}
          />
        </label>
        <label {...stylex.attrs(common.label)}>
          Edited until
          <input
            {...stylex.attrs(common.control)}
            type="date"
            min={p.filters.filters().from}
            value={p.filters.filters().to}
            onChange={(e) => set("to", e.currentTarget.value)}
          />
        </label>
      </fieldset>
      <Show when={p.filters.active()}>
        <p {...stylex.attrs(styles.result)}>
          <span role="status">
            {p.filters.matches().length} of {p.pages.length} pages
          </span>
          <button
            {...stylex.attrs(common.button)}
            onClick={() => {
              p.filters.setFilters(unset);
              first.focus();
            }}
          >
            Clear filters
          </button>
        </p>
      </Show>
    </>
  );
}
