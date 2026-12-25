import { createEffect, createMemo, createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { PageSummary, Template } from "../types";
import { shortDate } from "../lib/fields";
import { buildPageTree, createFolderRows, parentPath, type PageTreeNode } from "./pageTree";
import { sidebar } from "./sidebar.stylex";

const storageKey = "baddiecore.sections";
/** On a site with more pages than this, sections start closed. */
const SMALL_SITE = 100;
/** How many sections this browser remembers, so that old ones close by themselves. */
const REMEMBERED = 10;

/**
 * Which sections of the tree are open: those the editor opened, or opened a page in. Kept
 * outside the tree, which some screens hide, and in the browser for the next visit.
 */
export function createSections(pages: () => readonly PageSummary[]) {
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
    isOpen: (path: string) => chosen().get(path) ?? pages().length <= SMALL_SITE,
    set(paths: string[], open: boolean) {
      const next = new Map(untrack(chosen));
      for (const path of paths) {
        next.delete(path);
        next.set(path, open);
      }
      setChosen(next);
      try {
        localStorage.setItem(storageKey, JSON.stringify([...next].slice(-REMEMBERED)));
      } catch {
        // Without storage the choice lasts until the page reloads.
      }
    },
  };
}

const styles = stylex.create({
  nested: {
    paddingLeft: 10,
    borderLeftWidth: 1,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
    marginLeft: 8,
  },
  folder: { color: "var(--muted)", fontStyle: "italic" },
  more: { color: "var(--muted)", textDecorationLine: "underline" },
});

/** Every path from the first segment of `path` down to its parent. */
const sectionsAbove = (path: string) => {
  const above: string[] = [];
  for (let at = parentPath(path); at !== "/"; at = parentPath(at)) above.unshift(at);
  return above;
};

/**
 * The pages of the site as a tree. The whole tree is one Tab stop, because a site has hundreds
 * of rows: arrow keys move between them, and open and close sections.
 */
export function PageTree(p: {
  pages: readonly PageSummary[];
  templates: readonly Template[];
  /** The page that is open. */
  openId?: string;
  sections: ReturnType<typeof createSections>;
  rows: ReturnType<typeof createFolderRows>;
  onOpen: (id: string) => void;
}) {
  let list!: HTMLUListElement;
  const tree = createMemo(() => buildPageTree(p.pages, p.templates));
  const openPath = createMemo(() => p.pages.find((page) => page.id === p.openId)?.slug);
  /** The row that was focused last. */
  const [focused, setFocused] = createSignal<string>();
  createEffect(openPath, (path) => {
    if (path === undefined) return;
    p.sections.set(sectionsAbove(path), true);
    setFocused(undefined);
    // The row is drawn first when its section was closed.
    requestAnimationFrame(() =>
      list.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" }),
    );
  });
  const find = (path: string) =>
    path
      .split("/")
      .filter(Boolean)
      .reduce<PageTreeNode | undefined>(
        (node, name) => node?.children.find((child) => child.name === name),
        tree(),
      );
  /** The one row that Tab reaches. When its section is closed, that is the section. */
  const tabStop = createMemo(() => {
    // A "Show more" button stands for its section.
    const path = focused()?.replace(/\/\/more$/, "") ?? openPath();
    const node = path === undefined ? undefined : find(path);
    if (!node || (node.path === "/" && !node.page))
      return tree().page ? "/" : tree().children[0]?.path;
    return sectionsAbove(node.path).find((above) => !p.sections.isOpen(above)) ?? node.path;
  });
  const rowsOnScreen = () => [...list.querySelectorAll<HTMLElement>("[data-row]")];
  function onKeyDown(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    // The arrow beside a section counts as its row.
    const row = (e.target as HTMLElement).closest("li")?.querySelector<HTMLElement>("[data-row]");
    if (!row) return;
    const path = row.dataset.row!;
    const rows = rowsOnScreen();
    const at = rows.indexOf(row);
    const section = path !== "/" && !!find(path)?.children.length;
    let next: HTMLElement | undefined;
    if (e.key === "ArrowDown") next = rows[at + 1];
    else if (e.key === "ArrowUp") next = rows[at - 1];
    else if (e.key === "Home") next = rows[0];
    else if (e.key === "End") next = rows.at(-1);
    else if (e.key === "ArrowRight") {
      if (section && !p.sections.isOpen(path)) p.sections.set([path], true);
      else if (section) next = rows[at + 1];
    } else if (e.key === "ArrowLeft") {
      if (section && p.sections.isOpen(path)) p.sections.set([path], false);
      else next = rows.find((other) => other.dataset.row === parentPath(path));
    } else return;
    e.preventDefault();
    next?.focus();
  }
  /** What every row has in common: its place among the arrow keys and Tab. */
  const rowProps = (path: string) => ({
    type: "button" as const,
    "data-row": path,
    onFocus: () => setFocused(path),
  });
  function Rows(r: { folder: PageTreeNode }) {
    return (
      <>
        <For each={p.rows.shown(r.folder, openPath())}>{(node) => <Row node={node} />}</For>
        <Show when={p.rows.left(r.folder)}>
          <li>
            <button
              {...rowProps(`${r.folder.path}//more`)}
              {...stylex.attrs(sidebar.button, styles.more)}
              tabindex={-1}
              aria-label={`Show ${p.rows.next(r.folder)} more pages in ${r.folder.path}`}
              onClick={(e) => {
                const at = rowsOnScreen().indexOf(e.currentTarget);
                p.rows.showMore(r.folder);
                // The first of the new rows takes this button's place, and the button may be gone.
                requestAnimationFrame(() => rowsOnScreen()[at]?.focus());
              }}
            >
              Show {p.rows.next(r.folder)} more of {p.rows.left(r.folder)}
            </button>
          </li>
        </Show>
      </>
    );
  }
  function Row(r: { node: PageTreeNode }) {
    const section = () => r.node.children.length > 0;
    const expanded = () => p.sections.isOpen(r.node.path);
    const toggle = () => p.sections.set([r.node.path], !expanded());
    const tabindex = () => (tabStop() === r.node.path ? 0 : -1);
    const selected = () => !!r.node.page && r.node.page.id === p.openId;
    return (
      <li>
        <div {...stylex.attrs(sidebar.row)}>
          <Show when={section()}>
            <button
              type="button"
              {...stylex.attrs(sidebar.button, sidebar.toggle)}
              tabindex={-1}
              aria-label={`${expanded() ? "Collapse" : "Expand"} ${r.node.name}`}
              aria-expanded={expanded() ? "true" : "false"}
              onClick={toggle}
            >
              {expanded() ? "▾" : "▸"}
            </button>
          </Show>
          <Show
            when={r.node.page}
            fallback={
              <button
                {...rowProps(r.node.path)}
                {...stylex.attrs(sidebar.button, styles.folder)}
                tabindex={tabindex()}
                aria-expanded={expanded() ? "true" : "false"}
                title={`Folder ${r.node.path}`}
                onClick={toggle}
              >
                {r.node.name}/
              </button>
            }
          >
            {(page) => (
              <button
                {...rowProps(r.node.path)}
                {...stylex.attrs(sidebar.button, selected() && sidebar.active)}
                tabindex={tabindex()}
                aria-current={selected() ? "page" : undefined}
                aria-expanded={section() ? (expanded() ? "true" : "false") : undefined}
                title={page().slug}
                onClick={() => p.onOpen(page().id)}
              >
                {page().title || r.node.name}
                <Show when={r.node.day}>
                  {(day) => <span {...stylex.attrs(sidebar.detail)}>{shortDate(day())}</span>}
                </Show>
              </button>
            )}
          </Show>
        </div>
        <Show when={section() && expanded()}>
          <ul {...stylex.attrs(sidebar.list, styles.nested)}>
            <Rows folder={r.node} />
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
      {...stylex.attrs(sidebar.list)}
      onKeyDown={onKeyDown}
    >
      <Show when={tree().page}>
        {(page) => (
          <li>
            <button
              {...rowProps("/")}
              {...stylex.attrs(sidebar.button, page().id === p.openId && sidebar.active)}
              tabindex={tabStop() === "/" ? 0 : -1}
              aria-current={page().id === p.openId ? "page" : undefined}
              title="/"
              onClick={() => p.onOpen(page().id)}
            >
              {page().title || "Home"}
            </button>
          </li>
        )}
      </Show>
      <Rows folder={tree()} />
    </ul>
  );
}
