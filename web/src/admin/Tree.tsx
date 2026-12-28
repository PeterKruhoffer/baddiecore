//! A tree of rows that open and close. It knows nothing about pages: PageTree gives it the pages.
// oxlint-disable-next-line no-restricted-imports -- scrolls to the current row, which also a reload or Back can change
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { Icon } from "./Icon";
import { sidebar, tree } from "./sidebar.stylex";

export interface TreeNode<N> {
  /** Names the row, and is unique in the tree. */
  path: string;
  name: string;
  children: N[];
}

/** A tree with more nodes than this starts with its sections closed. */
const SMALL = 100;
/** How many sections this browser remembers, so that old ones close by themselves. */
const REMEMBERED = 10;

/**
 * Which sections of a tree are open: those the editor opened, or opened a row in. Kept outside
 * the tree, which some screens hide, and in the browser under `storageKey` for the next visit.
 */
export function createSections(storageKey: string, count: () => number) {
  const saved = () => {
    try {
      return new Map<string, boolean>(JSON.parse(localStorage.getItem(storageKey) ?? "[]"));
    } catch {
      return new Map<string, boolean>();
    }
  };
  // The latest choice is last.
  const [chosen, setChosen] = createSignal(saved());
  return {
    isOpen: (path: string) => chosen().get(path) ?? count() <= SMALL,
    set(paths: string[], open: boolean) {
      // Two calls in one step both count, because each gets what the one before it wrote.
      const next = setChosen((now) => {
        const next = new Map(now);
        for (const path of paths) {
          next.delete(path);
          next.set(path, open);
        }
        return next;
      });
      try {
        localStorage.setItem(storageKey, JSON.stringify([...next].slice(-REMEMBERED)));
      } catch {
        // Without storage the choice lasts until the page reloads.
      }
    },
  };
}

const ROWS = 100;

/**
 * Draws the first rows of each folder, and more on request, because drawing every page of a
 * large site takes seconds. Kept outside the rows, which a reload of the workspace replaces.
 */
export function createFolderRows() {
  const [limits, setLimits] = createSignal<Record<string, number>>({});
  type Folder<N> = { path: string; children: readonly N[] };
  const limit = (folder: Folder<unknown>) => limits()[folder.path] ?? ROWS;
  return {
    shown: <N,>(folder: Folder<N>) => folder.children.slice(0, limit(folder)),
    hidden: <N,>(folder: Folder<N>) => folder.children.slice(limit(folder)),
    /** How many rows the folder has past its limit. */
    left: (folder: Folder<unknown>) => Math.max(0, folder.children.length - limit(folder)),
    next: (folder: Folder<unknown>) => Math.min(ROWS, folder.children.length - limit(folder)),
    showMore: (folder: Folder<unknown>) =>
      setLimits((now) => ({ ...now, [folder.path]: (now[folder.path] ?? ROWS) + ROWS })),
  };
}

export function Arrow(p: { open: boolean }) {
  return (
    <svg
      {...stylex.attrs(tree.arrow, p.open && tree.arrowOpen)}
      viewBox="0 0 10 10"
      aria-hidden="true"
    >
      <path d="M3 1 7 5 3 9" fill="none" stroke="currentColor" />
    </svg>
  );
}

/** Scrolls `row` to the middle of what scrolls around it, unless all of it is in view. */
function reveal(row: HTMLElement) {
  const at = row.getBoundingClientRect();
  if (!at.height) return;
  let scroller = row.parentElement;
  while (scroller && !/auto|scroll/.test(getComputedStyle(scroller).overflowY))
    scroller = scroller.parentElement;
  const box = scroller?.getBoundingClientRect() ?? { top: 0, bottom: innerHeight };
  // Open sections cover the top.
  const top = box.top + parseFloat(getComputedStyle(row).scrollMarginTop);
  if (at.top >= top && at.bottom <= box.bottom) return;
  (scroller ?? window).scrollBy(0, (at.top + at.bottom) / 2 - (top + box.bottom) / 2);
}

/**
 * Rows that open and close. The whole tree is one Tab stop, because it can have hundreds of rows:
 * arrow keys move between them, and open and close sections. Each row's button has its path in
 * `data-row`; a "Show more" button has the path of its section and `//more`.
 */
export function Tree<N extends TreeNode<N>>(p: {
  /** The rows of the first level. */
  nodes: readonly N[];
  /** The path of the row that is open. */
  current?: string;
  /** The path of a row to outline, such as the one that a file is dragged over. */
  highlighted?: string;
  sections: ReturnType<typeof createSections>;
  /** Whether the current row's own section opens too, and not only those it is in. */
  opensCurrent?: boolean;
  rows: ReturnType<typeof createFolderRows>;
  onOpen: (node: N) => void;
  /** Whether a click opens the node. On other nodes it opens and closes the section. */
  opens?: (node: N) => boolean;
  /** The text of the row, when it is not the node's name. */
  title?: (node: N) => string;
  /** The tooltip of the row. */
  hint?: (node: N) => string;
  /** Whether the row gets a folder icon. By default, the rows with others below them do. */
  folder?: (node: N) => boolean;
  /** An icon for a row that is not a folder. */
  icon?: (node: N) => JSX.Element;
  /** A line under the title. */
  detail?: (node: N) => JSX.Element;
  /** What comes at the right edge, such as a count. */
  after?: (node: N) => JSX.Element;
}) {
  let list!: HTMLUListElement;
  const root = createMemo(() => ({ path: "", children: p.nodes }));
  const places = createMemo(() => {
    const all = new Map<string, { node: N; parent?: N }>();
    const add = (nodes: readonly N[], parent?: N) => {
      for (const node of nodes) {
        all.set(node.path, { node, parent });
        add(node.children, node);
      }
    };
    add(p.nodes);
    return all;
  });
  /** The paths of the sections that `path` is in, the outermost first. */
  const above = (path: string) => {
    const paths: string[] = [];
    for (let at = places().get(path)?.parent; at; at = places().get(at.path)?.parent)
      paths.unshift(at.path);
    return paths;
  };
  const currentAbove = createMemo(() => new Set(p.current === undefined ? [] : above(p.current)));
  const currentParent = createMemo(() =>
    p.current === undefined ? undefined : places().get(p.current)?.parent?.path,
  );
  /** The row that was focused last. */
  const [focused, setFocused] = createSignal<string>();
  const button = (path: string) => rowsOnScreen().find((row) => row.dataset.row === path);
  // The rows are drawn first.
  const revealNext = (path: string) =>
    requestAnimationFrame(() => {
      const row = button(path);
      if (row) reveal(row);
    });
  createEffect(
    () => p.current,
    (path) => {
      if (path === undefined) return;
      const opened = untrack(() =>
        p.opensCurrent && places().get(path)?.node.children.length
          ? [...above(path), path]
          : above(path),
      );
      p.sections.set(opened, true);
      setFocused(undefined);
      revealNext(path);
    },
  );
  /** The one row that Tab reaches. When its section is closed, that is the section. */
  const tabStop = createMemo(() => {
    // A "Show more" button stands for its section.
    const path = focused()?.replace(/\/\/more$/, "") ?? p.current;
    if (path === undefined || !places().has(path)) return p.nodes[0]?.path;
    return above(path).find((section) => !p.sections.isOpen(section)) ?? path;
  });
  const rowsOnScreen = () => [...list.querySelectorAll<HTMLElement>("[data-row]")];
  const toggle = (path: string) => {
    const open = !p.sections.isOpen(path);
    p.sections.set([path], open);
    // Closing a section that is scrolled far down would leave its row out of view.
    if (!open) revealNext(path);
  };
  function onKeyDown(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    // The arrow beside a section counts as its row.
    const row = (e.target as HTMLElement).closest("li")?.querySelector<HTMLElement>("[data-row]");
    if (!row) return;
    const path = row.dataset.row!;
    const rows = rowsOnScreen();
    const at = rows.indexOf(row);
    const place = places().get(path);
    const section = !!place?.node.children.length;
    let next: HTMLElement | undefined;
    if (e.key === "ArrowDown") next = rows[at + 1];
    else if (e.key === "ArrowUp") next = rows[at - 1];
    else if (e.key === "Home") next = rows[0];
    else if (e.key === "End") next = rows.at(-1);
    else if (e.key === "ArrowRight") {
      if (section && !p.sections.isOpen(path)) toggle(path);
      else if (section) next = rows[at + 1];
    } else if (e.key === "ArrowLeft") {
      if (section && p.sections.isOpen(path)) toggle(path);
      else
        next =
          button(place ? (place.parent?.path ?? "") : path.replace(/\/\/more$/, "")) ?? rows[0];
    } else return;
    e.preventDefault();
    next?.focus();
  }
  // The sections inside a section stop below its row, which has two lines when its title is long.
  const heights = new ResizeObserver((entries) => {
    for (const { target } of entries)
      target.parentElement?.style.setProperty(
        "--below",
        `calc(var(--top, 0px) + ${(target as HTMLElement).offsetHeight}px)`,
      );
  });
  onCleanup(() => heights.disconnect());
  function Rows(r: { folder: { path: string; children: readonly N[] }; level: number }) {
    /** The row past the limit that is or leads to the current one. */
    const far = createMemo(() =>
      p.rows
        .hidden(r.folder)
        .filter((node) => node.path === p.current || currentAbove().has(node.path)),
    );
    return (
      <>
        <For each={p.rows.shown(r.folder)}>{(node) => <Row node={node} level={r.level} />}</For>
        <Show when={p.rows.left(r.folder)}>
          <li>
            <div {...stylex.attrs(tree.row)}>
              <button
                type="button"
                data-row={`${r.folder.path}//more`}
                {...stylex.attrs(tree.button, tree.leaf, tree.more)}
                tabindex={-1}
                aria-label={`Show ${p.rows.next(r.folder)} more in ${r.folder.path || "this list"}`}
                onFocus={() => setFocused(`${r.folder.path}//more`)}
                onClick={(e) => {
                  const at = rowsOnScreen().indexOf(e.currentTarget);
                  p.rows.showMore(r.folder);
                  // The first of the new rows takes this button's place, and the button may be gone.
                  requestAnimationFrame(() => rowsOnScreen()[at]?.focus());
                }}
              >
                Show {p.rows.next(r.folder)} more of {p.rows.left(r.folder)}
              </button>
            </div>
          </li>
        </Show>
        <For each={far()}>
          {(node) => (
            <>
              <Row node={node} level={r.level} />
              <Show when={node !== r.folder.children.at(-1)}>
                <li {...stylex.attrs(tree.gap)} aria-hidden="true">
                  ⋯
                </li>
              </Show>
            </>
          )}
        </For>
      </>
    );
  }
  function Row(r: { node: N; level: number }) {
    // StyleX evaluates arrow functions in its arguments while it builds, and stops at the props
    // that these read. It leaves declared functions alone.
    function section() {
      return r.node.children.length > 0;
    }
    function expanded() {
      return section() && p.sections.isOpen(r.node.path);
    }
    function current() {
      return r.node.path === p.current;
    }
    /** Whether the current row is somewhere below this one. */
    function leads() {
      return currentAbove().has(r.node.path);
    }
    function opens() {
      return p.opens?.(r.node) ?? true;
    }
    return (
      <li {...stylex.attrs(tree.item)} style={{ "--level": r.level }}>
        <div
          ref={(element) => {
            if (section()) heights.observe(element);
          }}
          {...stylex.attrs(
            tree.row,
            expanded() && tree.open,
            leads() && tree.above,
            !expanded() && leads() && tree.holdsCurrent,
            current() && tree.current,
            r.node.path === p.highlighted && tree.highlighted,
          )}
        >
          <Show when={section()}>
            <button
              type="button"
              {...stylex.attrs(tree.toggle)}
              tabindex={-1}
              aria-label={`${expanded() ? "Collapse" : "Expand"} ${r.node.name}`}
              aria-expanded={expanded() ? "true" : "false"}
              onClick={() => toggle(r.node.path)}
            >
              <Arrow open={expanded()} />
            </button>
          </Show>
          <button
            type="button"
            data-row={r.node.path}
            {...stylex.attrs(tree.button, !section() && tree.leaf)}
            tabindex={tabStop() === r.node.path ? 0 : -1}
            aria-current={current() ? "page" : undefined}
            aria-expanded={section() ? (expanded() ? "true" : "false") : undefined}
            title={p.hint?.(r.node)}
            onFocus={() => setFocused(r.node.path)}
            onClick={() => (opens() ? p.onOpen(r.node) : toggle(r.node.path))}
          >
            <span {...stylex.attrs(tree.icon)}>
              <Show when={p.folder?.(r.node) ?? section()} fallback={p.icon?.(r.node)}>
                <Icon name="folder" size={14} filled />
              </Show>
            </span>
            <span {...stylex.attrs(tree.text)}>
              <span
                {...stylex.attrs(
                  tree.title,
                  current() && tree.whole,
                  leads() && tree.whole,
                  !opens() && !leads() && tree.folder,
                )}
              >
                {p.title?.(r.node) ?? r.node.name}
              </span>
              {p.detail?.(r.node)}
            </span>
            {p.after?.(r.node)}
          </button>
        </div>
        <Show when={expanded()}>
          <ul
            {...stylex.attrs(
              sidebar.list,
              tree.nested,
              r.node.path === currentParent() && tree.nestedCurrent,
            )}
          >
            <Rows folder={r.node} level={r.level + 1} />
          </ul>
        </Show>
      </li>
    );
  }
  return (
    <ul
      ref={(element) => {
        list = element;
      }}
      data-tree
      {...stylex.attrs(sidebar.list, tree.list)}
      onKeyDown={onKeyDown}
    >
      <Rows folder={root()} level={0} />
    </ul>
  );
}
