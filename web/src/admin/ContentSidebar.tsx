import {
  createDeferred,
  createMemo,
  createSignal,
  For,
  isPending,
  onCleanup,
  Show,
} from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type {
  ComponentType,
  FoundComponents,
  Item,
  ItemType,
  PageSummary,
  Person,
  Template,
} from "../types";
import { api } from "../lib/api";
import type { LiveAudiences } from "../lib/fields";
import { PageTree } from "./PageTree";
import { sidebar, tree } from "./sidebar.stylex";
import { Arrow, createFolderRows, createSections } from "./Tree";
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
  /** The pages whose live version is for members. */
  liveAudiences: LiveAudiences;
  personalized: readonly string[];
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
  /** Which others have a page open. */
  peopleOn: (pageId: string) => Person[];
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
  nav: {
    minWidth: 0,
    fontSize: 13,
    color: "var(--rail-ink)",
    "--ground": "var(--rail)",
    "--ground-hover": "var(--rail-hover)",
  },
  label: { display: "block", color: "var(--muted)", fontSize: 11, marginBottom: 6 },
  search: {
    boxSizing: "border-box",
    width: "100%",
    minWidth: 0,
    font: "inherit",
    fontSize: 13,
    color: "var(--rail-on-ink)",
    backgroundColor: "var(--rail-field)",
    padding: "10px 12px",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--rail-field-line)",
    borderRadius: "var(--radius)",
    outline: { default: null, ":focus-visible": "2px solid var(--focus)" },
    outlineOffset: -2,
  },
  links: { display: "grid", gap: 3, margin: "20px 0 24px" },
  section: { marginTop: 20 },
  heading: {
    margin: "0 0 9px",
    padding: "0 8px",
    color: "var(--muted)",
    fontSize: 10,
    fontWeight: 600,
    textTransform: "uppercase",
    letterSpacing: "0.1em",
  },
  hint: { padding: "4px 8px", fontSize: 12, color: "var(--muted)", overflowWrap: "anywhere" },
});

export function ContentSidebar(props: ContentSidebarProps) {
  const [query, setQuery] = createSignal("");
  // Kept here because the tree is hidden during a search and on All pages.
  const sections = createSections("baddiecore.sections", () => props.pages.length);
  const rows = createFolderRows();
  type Search = { found?: FoundComponents; failed?: boolean };
  const search = createDeferred((last?: Search): Search | Promise<Search> => {
    const text = query().trim();
    // Searches again when the workspace reloads, because a save can change the matches.
    // oxlint-disable-next-line typescript/no-meaningless-void-operator -- reading it is the point
    void props.pages;
    if (!text) return {};
    let current = true;
    onCleanup(() => (current = false));
    return new Promise((resolve) => setTimeout(resolve, 200)).then(async () => {
      if (!current) return {};
      try {
        return { found: await api.searchComponents(text) };
      } catch {
        return { found: last?.found, failed: true };
      }
    });
  });
  // A memo, so that a failed search does not draw the same results again.
  const found = createMemo(() => search().found);
  const searching = () => isPending(search);
  const failed = () => search().failed && !searching();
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
  function Definitions(p: {
    kind: DefinitionKind;
    label: string;
    items: readonly (Template | ComponentType | ItemType)[];
  }) {
    const [expanded, setExpanded] = createSignal(false);
    return (
      <li>
        <div {...stylex.attrs(tree.row, definitionSelected(p.kind) && tree.current)}>
          <button
            type="button"
            {...stylex.attrs(tree.toggle)}
            aria-label={`${expanded() ? "Collapse" : "Expand"} ${p.label}`}
            aria-expanded={expanded() ? "true" : "false"}
            onClick={() => setExpanded(!expanded())}
          >
            <Arrow open={expanded()} />
          </button>
          <button
            type="button"
            {...stylex.attrs(tree.button)}
            aria-current={definitionSelected(p.kind) ? "page" : undefined}
            onClick={() => props.onNavigateDefinition(p.kind)}
          >
            {p.label}
          </button>
        </div>
        <Show when={expanded()}>
          <ul {...stylex.attrs(sidebar.list, tree.nested)}>
            <For each={p.items}>
              {(item) => (
                <li>
                  <div
                    {...stylex.attrs(tree.row, definitionSelected(p.kind, item.id) && tree.current)}
                  >
                    <button
                      type="button"
                      {...stylex.attrs(tree.button, tree.leaf)}
                      aria-current={definitionSelected(p.kind, item.id) ? "page" : undefined}
                      onClick={() => props.onNavigateDefinition(p.kind, item.id)}
                    >
                      {item.name}
                    </button>
                  </div>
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
      <div {...stylex.attrs(styles.links)}>{props.children}</div>
      <Show
        when={query().trim()}
        fallback={
          <>
            <Show when={props.selectedSection !== "pages" || props.selectedPageId}>
              <section {...stylex.attrs(styles.section)} aria-label="Site">
                <h2 {...stylex.attrs(styles.heading)}>Page tree</h2>
                <PageTree
                  pages={props.pages}
                  templates={props.templates}
                  liveAudiences={props.liveAudiences}
                  personalized={props.personalized}
                  peopleOn={props.peopleOn}
                  openId={props.selectedSection === "pages" ? props.selectedPageId : undefined}
                  sections={sections}
                  rows={rows}
                  onOpen={(id) => props.onNavigatePage(id)}
                />
                <Show when={!props.pages.length}>
                  <p {...stylex.attrs(styles.hint)}>No pages available.</p>
                </Show>
              </section>
            </Show>
            <Show when={props.canManageDefinitions}>
              <section {...stylex.attrs(styles.section)} aria-label="System">
                <h2 {...stylex.attrs(styles.heading)}>System</h2>
                <ul data-tree {...stylex.attrs(sidebar.list, tree.list)}>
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
          <ul {...stylex.attrs(sidebar.list)}>
            <For each={results()}>
              {(result) => (
                <li>
                  <button
                    type="button"
                    {...stylex.attrs(sidebar.button, resultSelected(result) && sidebar.current)}
                    aria-current={resultSelected(result) ? "page" : undefined}
                    onClick={() => openResult(result)}
                  >
                    <small {...stylex.attrs(sidebar.detail)}>{resultLabels[result.kind]}</small>
                    {result.title}
                    <span {...stylex.attrs(sidebar.detail)}>{result.detail}</span>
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
