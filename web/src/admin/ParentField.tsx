import { createMemo, createSignal, For, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { PageSummary } from "../types";
import { common } from "../common.stylex";
import { PagePicker } from "./PagePicker";
import { isBelow, sectionPaths } from "./pageTree";

const styles = stylex.create({
  field: { display: "flex", alignItems: "end", gap: 8 },
  menu: { flex: 1, minWidth: 0 },
  search: { flexShrink: 0, marginBottom: 14 },
});

/** Chooses the page that pages go below: a menu of the site's sections, and a search for the rest. */
export function ParentField(p: {
  pages: PageSummary[];
  /** The paths that the member may edit below. */
  paths: string[];
  value: string;
  /** Pages that move. They cannot go below themselves. */
  moving?: PageSummary[];
  /** What the menu shows while `value` is empty. */
  placeholder?: string;
  disabled?: boolean;
  onChange: (path: string) => void;
}) {
  const [searching, setSearching] = createSignal(false);
  const titles = createMemo(() => new Map(p.pages.map((page) => [page.slug, page.title])));
  const moves = (path: string) =>
    !!p.moving?.some((page) => path === page.slug || isBelow(path, page.slug));
  const sections = createMemo(() => sectionPaths(p.pages, p.paths));
  // Plain paths, so that the menu keeps its options, and with them its choice.
  const parents = createMemo(() =>
    [...new Set([...sections(), ...(p.value ? [p.value] : [])])]
      .filter((path) => !moves(path))
      .sort((a, b) => a.localeCompare(b)),
  );
  return (
    <div {...stylex.attrs(styles.field)}>
      <label {...stylex.attrs(common.label, styles.menu)}>
        Parent
        <select
          {...stylex.attrs(common.control)}
          name="parent"
          required
          autofocus={untrack(() => p.placeholder !== undefined)}
          value={p.value}
          disabled={p.disabled}
          onChange={(e) => p.onChange(e.currentTarget.value)}
        >
          {untrack(() => p.placeholder) && <option value="">{p.placeholder}</option>}
          <For each={parents()}>
            {(path) => (
              <option value={path}>
                {titles().has(path) ? `${titles().get(path)} · ${path}` : path}
              </option>
            )}
          </For>
        </select>
      </label>
      <button
        {...stylex.attrs(common.button, styles.search)}
        type="button"
        disabled={p.disabled}
        onClick={() => setSearching(true)}
      >
        Another page
      </button>
      <PagePicker
        title="Choose the parent page"
        exclude={
          searching() ? p.pages.filter((page) => moves(page.slug)).map((page) => page.id) : []
        }
        open={searching()}
        onClose={() => setSearching(false)}
        onChoose={(id) => {
          const page = p.pages.find((page) => page.id === id);
          if (page) p.onChange(page.slug);
        }}
      />
    </div>
  );
}
