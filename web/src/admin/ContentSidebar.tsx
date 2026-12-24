import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type {
  ComponentType,
  FoundComponents,
  Item,
  ItemType,
  PageSummary,
  Template,
} from "../types";
import { api } from "../lib/api";
import { buildPageTree, createFolderRows, type PageTreeNode } from "./pageTree";
import { searchContent, type ContentSearchResult, type DefinitionKind } from "./contentSearch";

const resultLabels: Record<ContentSearchResult["kind"], string> = {
  page: "Page",
  component: "Component",
  item: "Shared item",
  templates: "Template",
  "component-types": "Component type",
  "item-types": "Item type",
};

export interface ContentSidebarProps {
  pages: readonly PageSummary[];
  componentTypes: readonly ComponentType[];
  templates: readonly Template[];
  items: readonly Item[];
  itemTypes: readonly ItemType[];
  canManageDefinitions: boolean;
  selectedSection: string;
  selectedPageId?: string;
  selectedComponentId?: string;
  selectedItemId?: string;
  selectedDefinitionId?: string;
  /** Parent owns the dirty guard and switches to the pages section. No ID opens all pages. */
  onNavigatePage: (pageId?: string, componentId?: string) => void;
  /** Parent owns the dirty guard. */
  onNavigateItem: (itemId: string) => void;
  /** Parent owns the dirty guard. No ID opens the definition list. */
  onNavigateDefinition: (kind: DefinitionKind, definitionId?: string) => void;
  /** Parent-owned Review and People navigation. */
  children?: JSX.Element;
}

const styles = stylex.create({
  nav: { minWidth: 0, fontSize: 13 },
  label: { display: "block", color: "var(--muted)", fontSize: 11, marginBottom: 6 },
  search: {
    boxSizing: "border-box",
    width: "100%",
    minWidth: 0,
    font: "inherit",
    padding: "9px 8px",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    outlineColor: "var(--accent)",
    outlineOffset: 2,
  },
  section: { marginTop: 20 },
  heading: {
    margin: "0 0 6px",
    padding: "0 8px",
    color: "var(--muted)",
    fontSize: 11,
    fontWeight: 600,
    textTransform: "uppercase",
    letterSpacing: "0.1em",
  },
  list: { listStyleType: "none", padding: 0, margin: 0 },
  nested: {
    paddingLeft: 10,
    borderLeftWidth: 1,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
    marginLeft: 8,
  },
  row: { display: "flex", alignItems: "center", minWidth: 0 },
  button: {
    font: "inherit",
    borderWidth: 0,
    borderRadius: "var(--radius)",
    padding: "8px",
    width: "100%",
    minWidth: 0,
    textAlign: "left",
    cursor: "pointer",
    overflowWrap: "anywhere",
    outlineColor: "var(--accent)",
    outlineOffset: -2,
  },
  active: { fontWeight: 600 },
  toggle: { width: 26, flexShrink: 0, padding: "8px 3px", textAlign: "center" },
  folder: { color: "var(--muted)", fontStyle: "italic" },
  more: { color: "var(--muted)", textDecorationLine: "underline" },
  detail: { display: "block", color: "var(--muted)", fontSize: 11, lineHeight: 1.5, marginTop: 3 },
  hint: { padding: "4px 8px", fontSize: 12, color: "var(--muted)", overflowWrap: "anywhere" },
});

export function ContentSidebar(props: ContentSidebarProps) {
  const [query, setQuery] = createSignal("");
  const [collapsedPaths, setCollapsedPaths] = createSignal(new Set<string>());
  const tree = createMemo(() => buildPageTree([...props.pages]));
  const rows = createFolderRows();
  const openPath = createMemo(
    () => props.pages.find((page) => page.id === props.selectedPageId)?.slug,
  );
  const [found, setFound] = createSignal<FoundComponents>();
  const [failed, setFailed] = createSignal(false);
  const [searching, setSearching] = createSignal(false);
  // Searches again when the workspace reloads, because a save can change the matches.
  createEffect(
    () => ({ query: query().trim(), pages: props.pages }),
    ({ query }) => {
      setFailed(false);
      setSearching(Boolean(query));
      if (!query) return setFound(undefined);
      let current = true;
      const timer = setTimeout(async () => {
        try {
          const result = await api.searchComponents(query);
          if (current) setFound(result);
        } catch {
          if (current) setFailed(true);
        } finally {
          if (current) setSearching(false);
        }
      }, 200);
      return () => {
        current = false;
        clearTimeout(timer);
      };
    },
  );
  const results = createMemo(() =>
    searchContent(
      query(),
      props.pages,
      found()?.components ?? [],
      props.componentTypes,
      props.templates,
      props.canManageDefinitions,
      props.items,
      props.itemTypes,
    ),
  );
  const status = () => {
    if (failed()) return "Could not search inside pages. Change the search to try again.";
    const hidden = (found()?.total ?? 0) - (found()?.components.length ?? 0);
    const count = results().length + hidden;
    if (!count)
      return searching() ? "Searching…" : "No results. Try a page title, path, or content text.";
    return `${count} ${count === 1 ? "result" : "results"}${hidden ? ". Add a word to narrow them down." : ""}`;
  };
  const pageSelected = (id?: string) =>
    props.selectedSection === "pages" && props.selectedPageId === id;
  const definitionSelected = (kind: string, id?: string) =>
    props.selectedSection === kind && props.selectedDefinitionId === id;
  function openResult(result: ContentSearchResult) {
    if (result.kind === "page") props.onNavigatePage(result.pageId);
    else if (result.kind === "component") props.onNavigatePage(result.pageId, result.componentId);
    else if (result.kind === "item") props.onNavigateItem(result.itemId);
    else props.onNavigateDefinition(result.kind, result.definitionId);
  }
  function resultSelected(result: ContentSearchResult) {
    if (result.kind === "page") return pageSelected(result.pageId) && !props.selectedComponentId;
    if (result.kind === "component")
      return pageSelected(result.pageId) && props.selectedComponentId === result.componentId;
    if (result.kind === "item")
      return props.selectedSection === "items" && props.selectedItemId === result.itemId;
    return definitionSelected(result.kind, result.definitionId);
  }
  function PageRows(p: { folder: PageTreeNode }) {
    return (
      <>
        <For each={rows.shown(p.folder, openPath())}>{(node) => <PageNode node={node} />}</For>
        <Show when={rows.left(p.folder)}>
          <li>
            <button
              type="button"
              {...stylex.attrs(styles.button, styles.more)}
              aria-label={`Show ${rows.next(p.folder)} more pages in ${p.folder.path}`}
              onClick={() => rows.showMore(p.folder)}
            >
              Show {rows.next(p.folder)} more of {rows.left(p.folder)}
            </button>
          </li>
        </Show>
      </>
    );
  }
  function PageNode(p: { node: PageTreeNode }) {
    const expanded = () => !collapsedPaths().has(p.node.path);
    function toggle() {
      const next = new Set(collapsedPaths());
      if (expanded()) next.add(p.node.path);
      else next.delete(p.node.path);
      setCollapsedPaths(next);
    }
    return (
      <li>
        <div {...stylex.attrs(styles.row)}>
          <Show when={p.node.children.length > 0}>
            <button
              type="button"
              {...stylex.attrs(styles.button, styles.toggle)}
              aria-label={`${expanded() ? "Collapse" : "Expand"} ${p.node.name}`}
              aria-expanded={expanded() ? "true" : "false"}
              onClick={toggle}
            >
              {expanded() ? "▾" : "▸"}
            </button>
          </Show>
          <Show
            when={p.node.page}
            fallback={
              <button
                type="button"
                {...stylex.attrs(styles.button, styles.folder)}
                aria-expanded={expanded() ? "true" : "false"}
                title={`Folder ${p.node.path}`}
                onClick={toggle}
              >
                {p.node.name}/
              </button>
            }
          >
            {(page) => (
              <button
                type="button"
                {...stylex.attrs(styles.button, pageSelected(page().id) && styles.active)}
                aria-current={pageSelected(page().id) ? "page" : undefined}
                title={page().slug}
                onClick={() => props.onNavigatePage(page().id)}
              >
                {page().title || p.node.name}
              </button>
            )}
          </Show>
        </div>
        <Show when={expanded() && p.node.children.length > 0}>
          <ul {...stylex.attrs(styles.list, styles.nested)}>
            <PageRows folder={p.node} />
          </ul>
        </Show>
      </li>
    );
  }
  function Definitions(p: {
    kind: DefinitionKind;
    label: string;
    items: readonly (Template | ComponentType | ItemType)[];
  }) {
    const [expanded, setExpanded] = createSignal(false);
    return (
      <li>
        <div {...stylex.attrs(styles.row)}>
          <button
            type="button"
            {...stylex.attrs(styles.button, styles.toggle)}
            aria-label={`${expanded() ? "Collapse" : "Expand"} ${p.label}`}
            aria-expanded={expanded() ? "true" : "false"}
            onClick={() => setExpanded(!expanded())}
          >
            {expanded() ? "▾" : "▸"}
          </button>
          <button
            type="button"
            {...stylex.attrs(styles.button, definitionSelected(p.kind) && styles.active)}
            aria-current={definitionSelected(p.kind) ? "page" : undefined}
            onClick={() => props.onNavigateDefinition(p.kind)}
          >
            {p.label}
          </button>
        </div>
        <Show when={expanded()}>
          <ul {...stylex.attrs(styles.list, styles.nested)}>
            <For each={p.items}>
              {(item) => (
                <li>
                  <button
                    type="button"
                    {...stylex.attrs(
                      styles.button,
                      definitionSelected(p.kind, item.id) && styles.active,
                    )}
                    aria-current={definitionSelected(p.kind, item.id) ? "page" : undefined}
                    onClick={() => props.onNavigateDefinition(p.kind, item.id)}
                  >
                    {item.name}
                  </button>
                </li>
              )}
            </For>
          </ul>
          <Show when={!p.items.length}>
            <p {...stylex.attrs(styles.hint)}>No {p.label.toLowerCase()} yet.</p>
          </Show>
        </Show>
      </li>
    );
  }
  return (
    <nav {...stylex.attrs(styles.nav)} aria-label="Content navigation">
      <label {...stylex.attrs(styles.label)}>
        <input
          {...stylex.attrs(styles.search)}
          aria-label="Search pages and content"
          type="search"
          placeholder="Search content…"
          value={query()}
          onInput={(event) => setQuery(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setQuery("");
          }}
        />
      </label>
      <div class="desk-links">{props.children}</div>
      <Show
        when={query().trim()}
        fallback={
          <>
            <Show when={props.selectedSection !== "pages" || props.selectedPageId}>
              <section {...stylex.attrs(styles.section)} aria-label="Site">
                <h2 {...stylex.attrs(styles.heading)}>Page tree</h2>
                <ul {...stylex.attrs(styles.list)}>
                  <Show when={tree().page}>
                    {(page) => (
                      <li>
                        <button
                          type="button"
                          {...stylex.attrs(styles.button, pageSelected(page().id) && styles.active)}
                          aria-current={pageSelected(page().id) ? "page" : undefined}
                          title="/"
                          onClick={() => props.onNavigatePage(page().id)}
                        >
                          {page().title || "Home"}
                        </button>
                      </li>
                    )}
                  </Show>
                  <PageRows folder={tree()} />
                </ul>
                <Show when={!props.pages.length}>
                  <p {...stylex.attrs(styles.hint)}>No pages available.</p>
                </Show>
              </section>
            </Show>
            <Show when={props.canManageDefinitions}>
              <section {...stylex.attrs(styles.section)} aria-label="System">
                <h2 {...stylex.attrs(styles.heading)}>System</h2>
                <ul {...stylex.attrs(styles.list)}>
                  <Definitions kind="templates" label="Templates" items={props.templates} />
                  <Definitions
                    kind="component-types"
                    label="Component types"
                    items={props.componentTypes}
                  />
                  <Definitions kind="item-types" label="Item types" items={props.itemTypes} />
                </ul>
              </section>
            </Show>
          </>
        }
      >
        <section {...stylex.attrs(styles.section)} aria-label="Search results">
          <p {...stylex.attrs(styles.hint)} role="status">
            {status()}
          </p>
          <ul {...stylex.attrs(styles.list)}>
            <For each={results()}>
              {(result) => (
                <li>
                  <button
                    type="button"
                    {...stylex.attrs(styles.button, resultSelected(result) && styles.active)}
                    aria-current={resultSelected(result) ? "page" : undefined}
                    onClick={() => openResult(result)}
                  >
                    <small {...stylex.attrs(styles.detail)}>{resultLabels[result.kind]}</small>
                    {result.title}
                    <span {...stylex.attrs(styles.detail)}>{result.detail}</span>
                  </button>
                </li>
              )}
            </For>
          </ul>
        </section>
      </Show>
    </nav>
  );
}
