import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { createAction } from "../lib/resource";
import type {
  Bootstrap,
  Edit,
  Fields,
  FieldValue,
  Media,
  Page,
  PageSummary,
  Schedule,
  Expiry,
  Template,
} from "../types";
import { WorkQueue } from "./WorkQueue";
import { defaultFields, type LiveAudiences, liveAudiences } from "../lib/fields";
import { formatTime } from "../lib/time";
import { PackageExport, PackageInstall } from "./Packages";
import { common } from "../common.stylex";
import { AudienceBadge } from "./Audience";
import { ErrorAlert } from "./ErrorAlert";
import { FieldInput } from "./FieldInput";
import type { SharedContent } from "./ItemField";
import {
  createFilterChoice,
  createPageFilters,
  PageFilters,
  type PageListData,
} from "./PageFilters";
import {
  createPageSelection,
  PageCheckbox,
  type PageSelection,
  SelectionBar,
} from "./PageSelection";
import { ParentField } from "./ParentField";
import { createFolderRows } from "./Tree";
import {
  buildPageTree,
  freeSegment,
  isBelow,
  joinPath,
  NOT_FOUND_PATH,
  parentPath,
  pathSegment,
  type PageTreeNode,
  sectionPaths,
  segmentFor,
  usualTemplate,
} from "./pageTree";
/** Where this browser last created a page, since an editor mostly works in one section. */
const parentKey = "baddiecore.new-page-parent";
function lastParent() {
  try {
    return localStorage.getItem(parentKey);
  } catch {
    return null;
  }
}
const styles = stylex.create({
  homeHeader: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
    marginBottom: 30,
  },
  newPage: { flexShrink: 0, whiteSpace: "nowrap" },
  headerActions: { display: "flex", gap: 8, flexWrap: "wrap" },
  rowActions: { display: "flex", flexWrap: "wrap", gap: 6 },
  checkbox: { display: "flex", alignItems: "center", gap: 8, fontSize: 13, margin: "12px 0" },
  pageHeading: { fontSize: 28, fontWeight: 650, margin: 0 },
  table: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius-lg)",
    // Not "hidden", which would keep the selection bar from sticking to the top.
    overflow: "clip",
    backgroundColor: "var(--paper)",
  },
  tableHead: {
    fontSize: 11,
    textTransform: "uppercase",
    color: "var(--muted)",
    backgroundColor: "var(--surface)",
    display: { default: "grid", "@media (max-width: 960px)": "none" },
  },
  treeRow: {
    display: "grid",
    gridTemplateColumns: {
      default: "minmax(200px, 2fr) minmax(120px,1fr) 110px 224px",
      "@media (max-width: 960px)": "minmax(0, 1fr) 136px",
    },
    alignItems: "center",
    gap: 12,
    padding: "10px 18px",
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  pageRow: { fontSize: 13, backgroundColor: { default: null, ":hover": "var(--row-hover)" } },
  moreRow: {
    padding: "10px 18px",
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  editor: { display: "block", color: "var(--muted)", overflowWrap: "anywhere" },
  treeList: { margin: 0, padding: 0, listStyleType: "none" },
  treeName: { display: "flex", alignItems: "center", gap: 6, minWidth: 0 },
  noCheckbox: { width: 16, flexShrink: 0 },
  treeToggle: {
    width: 28,
    padding: 3,
    borderWidth: 0,
    backgroundColor: "transparent",
  },
  treePage: {
    cursor: "pointer",
    color: "inherit",
    font: "inherit",
    minWidth: 0,
    padding: 4,
    borderWidth: 0,
    backgroundColor: "transparent",
    textAlign: "left",
    overflowWrap: "anywhere",
  },
  slug: {
    display: "block",
    marginTop: 4,
    color: "var(--muted)",
    fontFamily: "system-ui",
    fontSize: 12,
    lineHeight: "normal",
  },
  virtualFolder: { color: "var(--muted)", fontStyle: "italic" },
  link: {
    font: "inherit",
    color: "var(--ink)",
    padding: 0,
    borderWidth: 0,
    backgroundColor: "transparent",
    textDecorationLine: "underline",
    cursor: "pointer",
  },
  addChild: { padding: "5px 8px", whiteSpace: "nowrap" },
  preview: { fontFamily: "monospace", color: "var(--accent)", overflowWrap: "anywhere" },
  pill: {
    fontSize: 12,
    backgroundColor: "var(--warn-wash)",
    color: "var(--warn-ink)",
    maxWidth: "100%",
    padding: "4px 8px",
    borderRadius: "var(--radius-pill)",
  },
  live: { backgroundColor: "var(--live-wash)", color: "var(--live-ink)" },
  scheduled: { backgroundColor: "var(--wash)", color: "var(--accent)" },
  statusCell: { display: "flex", flexWrap: "wrap", gap: 6 },
  footer: {
    display: "flex",
    justifyContent: "flex-end",
    gap: 8,
    marginTop: 22,
  },
});

/** The list of pages with the dialog that makes one, or the work screen when `queue` is given. */
export function PageHome(p: {
  list: PageListData;
  filterChoice: ReturnType<typeof createFilterChoice>;
  queue?: Bootstrap;
  onWebhooks: () => void;
  pages: PageSummary[];
  templates: Template[];
  media: Media[];
  shared: SharedContent;
  onMediaUploaded: () => Promise<void>;
  paths: string[];
  isAdmin: boolean;
  onInstalled: () => Promise<void>;
  onChoose: (id: string) => void;
  onChooseItem: (id: string) => void;
  onReview: (key: string) => void;
  onCreate: (v: Pick<Page, "title" | "slug" | "template_id" | "fields">) => Promise<void>;
  onDuplicate: (
    id: string,
    v: Pick<Page, "title" | "slug"> & { descendants: boolean },
  ) => Promise<void>;
}) {
  let createDialog!: HTMLDialogElement;
  const [parent, setParent] = createSignal("/");
  const [title, setTitle] = createSignal("");
  /** The segment that someone typed. Until then the title gives it. */
  const [typedSegment, setSegment] = createSignal<string>();
  const hasHome = () => p.pages.some((page) => page.slug === "/");
  /** Only the homepage has no segment, and it can only be made while there is none. */
  const needsSegment = () => parent() !== "/" || hasHome();
  const segment = createMemo(() => {
    const suggested = p.pages.length ? segmentFor(title()) : "";
    return typedSegment() ?? (suggested && freeSegment(p.pages, parent(), suggested));
  });
  const [templateId, setTemplateId] = createSignal("");
  /** What was filled in. A field that is missing here still has its default. */
  const [fields, setFields] = createSignal<Record<string, FieldValue | undefined>>({});
  const live = createMemo(() => liveAudiences(p.list));
  const chosenTemplate = createMemo(() => {
    const id = templateId() || usualTemplate(p.pages, parent());
    return p.templates.find((t) => t.id === id) ?? p.templates[0];
  });
  const starts = createMemo(() => defaultFields(chosenTemplate()?.fields ?? []));
  const fieldValue = (name: string) => (name in fields() ? fields()[name] : starts()[name]);
  // A page cannot be saved without its required page fields, so the dialog asks for them.
  const requiredFields = () => chosenTemplate()?.fields?.filter((f) => f.required) ?? [];
  const { busy, error, setError, run } = createAction();
  const [collapsed, setCollapsed] = createSignal(new Set<string>());
  const tree = createMemo(() => buildPageTree(p.pages, p.templates));
  const rows = createFolderRows();
  const filters = createPageFilters(
    () => p.list,
    untrack(() => p.filterChoice),
  );
  const selection = createPageSelection(() => filters.matches());
  /** What the list draws: the tree, or a plain list of the pages that match the filters. */
  const listed = createMemo((): PageTreeNode[] =>
    filters.active()
      ? filters.matches().map((page) => ({
          path: page.slug,
          name: pathSegment(page.slug),
          page,
          children: [],
        }))
      : [tree()],
  );
  const [creating, setCreating] = createSignal(false);
  /** The page that the dialog duplicates. Without one it makes a new page. */
  const [source, setSource] = createSignal<PageSummary>();
  const below = createMemo(() => {
    const page = source();
    return page ? p.pages.filter((other) => isBelow(other.slug, page.slug)).length : 0;
  });
  const openDuplicate = (page: PageSummary) => {
    const parent = parentPath(page.slug);
    openCreate(parent);
    setSegment(freeSegment(p.pages, parent, `${pathSegment(page.slug) || "home"}-copy`));
    setTitle(`${page.title} copy`);
    setSource(page);
  };
  const canWriteNotFound = () =>
    p.paths.includes("/") && !p.pages.some((page) => page.slug === NOT_FOUND_PATH);
  const openNotFound = () => {
    openCreate("/");
    setTitle("Page not found");
    setSegment(pathSegment(NOT_FOUND_PATH));
  };
  const usualParent = () => {
    const last = lastParent();
    return last && sectionPaths(p.pages, p.paths).includes(last) ? last : p.paths[0] || "/";
  };
  /** The server gives a new page the audience of the nearest page above it, and a copy its original's. */
  const startsForMembers = () => {
    const original = source();
    if (original) return original.audience === "members";
    for (let path = parent(); ; path = parentPath(path)) {
      const above = p.pages.find((page) => page.slug === path);
      if (above || path === "/") return above?.audience === "members";
    }
  };
  const openCreate = (path = usualParent()) => {
    setSource(undefined);
    setParent(path);
    setTitle("");
    setSegment();
    setTemplateId("");
    setFields({});
    setError("");
    setCreating(true);
    createDialog.showModal();
  };
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const form = new FormData(e.currentTarget as HTMLFormElement);
    const slug = joinPath(parent(), segment());
    const original = source();
    const template = chosenTemplate();
    const values: Fields = {};
    for (const { name } of template.fields ?? []) {
      const value = fieldValue(name);
      if (value !== undefined) values[name] = value;
    }
    await run(async () => {
      await (original
        ? p.onDuplicate(original.id, { title: title(), slug, descendants: form.has("descendants") })
        : p.onCreate({ title: title(), slug, template_id: template.id, fields: values }));
      if (!original)
        try {
          localStorage.setItem(parentKey, parent());
        } catch {
          // Without storage the dialog starts at the member's first path.
        }
      createDialog.close();
    });
  }
  return (
    <section {...stylex.attrs(common.screen)}>
      <Show
        when={p.queue}
        fallback={
          <>
            <header {...stylex.attrs(styles.homeHeader)}>
              <div>
                <p {...stylex.attrs(common.eyebrow)}>Content</p>
                <h1 {...stylex.attrs(styles.pageHeading)}>Pages</h1>
                <p {...stylex.attrs(common.muted)}>
                  Draft, preview and publish the pages on your site.
                </p>
                <Show when={canWriteNotFound()}>
                  <p {...stylex.attrs(common.muted)}>
                    Visitors who follow a broken link see a plain “Page not found”.{" "}
                    <button {...stylex.attrs(styles.link)} onClick={openNotFound}>
                      Write your own 404 page
                    </button>
                  </p>
                </Show>
              </div>
              <div {...stylex.attrs(styles.headerActions)}>
                <Show when={p.isAdmin}>
                  <PackageInstall onInstalled={p.onInstalled} />
                </Show>
                <button
                  {...stylex.attrs(common.button, common.primary, styles.newPage)}
                  disabled={!p.paths.length}
                  onClick={() => openCreate()}
                >
                  New page
                </button>
              </div>
            </header>
            <PageFilters filters={filters} pages={p.pages} edits={p.list.edits} />
            <div {...stylex.attrs(styles.table)} data-pages>
              <SelectionBar
                selection={selection}
                shown={filters.matches().length}
                pages={p.pages}
                paths={p.paths}
                reviews={p.list.reviews}
                liveAudiences={live()}
                groups={p.list.member_groups.groups}
                isAdmin={p.isAdmin}
                onRefresh={p.onInstalled}
              />
              <div {...stylex.attrs(styles.treeRow, styles.tableHead)}>
                <span>Page</span>
                <span>Status</span>
                <span>Last edited</span>
                <span>Actions</span>
              </div>
              <ul {...stylex.attrs(styles.treeList)} aria-label="Page tree" data-page-list>
                <For
                  each={rows.shown({ path: "", children: listed() })}
                  fallback={
                    <li {...stylex.attrs(styles.moreRow)}>No page matches these filters.</li>
                  }
                >
                  {(node) => (
                    <PageTreeRows
                      filters={filters}
                      selection={selection}
                      node={node}
                      liveAudiences={live()}
                      personalized={p.list.personalized}
                      level={0}
                      isAdmin={p.isAdmin}
                      schedules={p.list.schedules}
                      expiries={p.list.expiries}
                      collapsed={collapsed()}
                      rows={rows}
                      onToggle={(path) => {
                        const next = new Set(collapsed());
                        if (next.has(path)) next.delete(path);
                        else next.add(path);
                        setCollapsed(next);
                      }}
                      onChoose={p.onChoose}
                      onAdd={openCreate}
                      onDuplicate={openDuplicate}
                    />
                  )}
                </For>
                <MoreRows rows={rows} folder={{ path: "", name: "", children: listed() }} />
              </ul>
            </div>
          </>
        }
      >
        {(data) => (
          <WorkQueue
            data={data()}
            onChoose={p.onChoose}
            onChooseItem={p.onChooseItem}
            onReview={p.onReview}
            onWebhooks={p.onWebhooks}
            onRefresh={p.onInstalled}
            onCreate={() => openCreate()}
            canCreate={!!p.paths.length}
          />
        )}
      </Show>
      <dialog
        {...stylex.attrs(common.dialog)}
        aria-labelledby="new-page-heading"
        ref={(element) => {
          createDialog = element;
        }}
        onCancel={(e) => {
          if (busy()) e.preventDefault();
        }}
        onClose={() => {
          // This event comes a moment after closing, when the dialog may be open again.
          if (createDialog.open) return;
          setSource(undefined);
          setCreating(false);
        }}
      >
        <form onSubmit={submit}>
          <h2 id="new-page-heading" {...stylex.attrs(common.heading)}>
            {source() ? `Duplicate ${source()!.title}` : "New page"}
          </h2>
          <Show when={source()}>
            <p {...stylex.attrs(common.muted)}>
              Copies the saved draft with its components. The copy is not published.
            </p>
          </Show>
          <label {...stylex.attrs(common.label)}>
            Title
            <input
              {...stylex.attrs(common.control)}
              name="title"
              required
              autofocus
              value={title()}
              onInput={(e) => setTitle(e.currentTarget.value)}
            />
          </label>
          <Show when={creating()}>
            <ParentField pages={p.pages} paths={p.paths} value={parent()} onChange={setParent} />
          </Show>
          <label {...stylex.attrs(common.label)}>
            URL segment
            <input
              {...stylex.attrs(common.control)}
              name="segment"
              required={needsSegment()}
              pattern="[A-Za-z0-9_\-]+"
              placeholder="about"
              value={segment()}
              onInput={(e) => setSegment(e.currentTarget.value)}
              onBlur={(e) => {
                // Emptied, so the title gives it again.
                if (!e.currentTarget.value && needsSegment()) setSegment();
              }}
            />
          </label>
          <p>
            Path preview:{" "}
            <code {...stylex.attrs(styles.preview)}>{joinPath(parent(), segment())}</code>
          </p>
          <Show when={joinPath(parent(), segment()) === NOT_FOUND_PATH}>
            <p {...stylex.attrs(common.notice)}>
              Once published, visitors see this page at every address that has no page. Menus, lists
              and search engines leave it out.
            </p>
          </Show>
          <Show when={startsForMembers()}>
            <p {...stylex.attrs(common.muted)}>
              {source()
                ? "The original is for members only, so the copy is too."
                : "The page above is for members only, so this one starts that way too."}{" "}
              You can change it on the page.
            </p>
          </Show>
          <Show when={!hasHome() && p.paths.includes("/")}>
            <p {...stylex.attrs(common.muted)}>
              For a homepage, choose / and leave the segment empty.
            </p>
          </Show>
          <Show
            when={!source()}
            fallback={
              <Show when={below()}>
                <label {...stylex.attrs(styles.checkbox)}>
                  <input type="checkbox" name="descendants" />
                  Also duplicate the {below() === 1 ? "page" : `${below()} pages`} below it
                </label>
              </Show>
            }
          >
            <label {...stylex.attrs(common.label)}>
              Template
              <select
                {...stylex.attrs(common.control)}
                name="template_id"
                required
                value={chosenTemplate()?.id ?? ""}
                onChange={(e) => setTemplateId(e.currentTarget.value)}
              >
                <For each={p.templates}>{(t) => <option value={t.id}>{t.name}</option>}</For>
              </select>
            </label>
            <For each={requiredFields()}>
              {(field) => (
                <FieldInput
                  field={field}
                  value={fieldValue(field.name)}
                  pages={p.pages}
                  media={p.media}
                  shared={p.shared}
                  onMediaUploaded={p.onMediaUploaded}
                  onChange={(value) => setFields({ ...fields(), [field.name]: value })}
                />
              )}
            </For>
          </Show>
          {error() && <ErrorAlert message={error()} screen="Pages: new page or duplicate dialog" />}
          <footer {...stylex.attrs(styles.footer)}>
            <button
              {...stylex.attrs(common.button)}
              type="button"
              disabled={busy()}
              onClick={() => createDialog.close()}
            >
              Cancel
            </button>
            <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
              {source()
                ? busy()
                  ? "Duplicating…"
                  : "Duplicate"
                : busy()
                  ? "Creating…"
                  : "Create page"}
            </button>
          </footer>
        </form>
      </dialog>
    </section>
  );
}

function LastEdited(p: { page: PageSummary; edit?: Edit }) {
  return (
    <span
      title={p.edit ? `${formatTime(p.edit.edited_at)}, revision ${p.page.revision}` : undefined}
    >
      <Show when={p.edit} fallback={`Revision ${p.page.revision}`}>
        {(edit) => (
          <>
            {new Date(edit().edited_at * 1000).toLocaleDateString(undefined, {
              dateStyle: "medium",
            })}
            <small {...stylex.attrs(styles.editor)}>{edit().edited_by}</small>
          </>
        )}
      </Show>
    </span>
  );
}

function MoreRows(p: { rows: ReturnType<typeof createFolderRows>; folder: PageTreeNode }) {
  return (
    <Show when={p.rows.left(p.folder)}>
      <li {...stylex.attrs(styles.moreRow)}>
        <button
          {...stylex.attrs(common.button)}
          aria-label={`Show ${p.rows.next(p.folder)} more pages in ${p.folder.path || "this list"}`}
          onClick={() => p.rows.showMore(p.folder)}
        >
          Show {p.rows.next(p.folder)} more of {p.rows.left(p.folder)}
        </button>
      </li>
    </Show>
  );
}

function PageTreeRows(p: {
  filters: ReturnType<typeof createPageFilters>;
  selection: PageSelection;
  node: PageTreeNode;
  liveAudiences: LiveAudiences;
  personalized: string[];
  level: number;
  isAdmin: boolean;
  schedules: Schedule[];
  expiries: Expiry[];
  collapsed: Set<string>;
  rows: ReturnType<typeof createFolderRows>;
  onToggle: (path: string) => void;
  onChoose: (id: string) => void;
  onAdd: (path: string) => void;
  onDuplicate: (page: PageSummary) => void;
}) {
  const open = () => !p.collapsed.has(p.node.path);
  return (
    <li>
      <div {...stylex.attrs(styles.treeRow, styles.pageRow)}>
        <div {...stylex.attrs(styles.treeName)} style={{ "padding-left": `${p.level * 18}px` }}>
          <Show when={p.node.page} fallback={<span {...stylex.attrs(styles.noCheckbox)} />}>
            {(page) => <PageCheckbox selection={p.selection} page={page()} />}
          </Show>
          <Show
            when={p.node.children.length}
            fallback={<span {...stylex.attrs(styles.treeToggle)} aria-hidden="true" />}
          >
            <button
              {...stylex.attrs(common.button, styles.treeToggle)}
              aria-label={`${open() ? "Collapse" : "Expand"} ${p.node.path}`}
              aria-expanded={open() ? "true" : "false"}
              onClick={() => p.onToggle(p.node.path)}
            >
              {open() ? "▾" : "▸"}
            </button>
          </Show>
          <Show
            when={p.node.page}
            fallback={<span {...stylex.attrs(styles.virtualFolder)}>{p.node.name}</span>}
          >
            {(page) => (
              <button
                {...stylex.attrs(styles.treePage)}
                aria-label={page().title}
                aria-description={page().slug}
                onClick={() => p.onChoose(page().id)}
              >
                <strong>{page().title}</strong>{" "}
                <code {...stylex.attrs(styles.slug)}>{page().slug}</code>
              </button>
            )}
          </Show>
          <Show when={p.node.path === NOT_FOUND_PATH}>
            <span
              {...stylex.attrs(styles.pill, styles.scheduled)}
              title="Visitors see this page at every address that has no page"
            >
              404 page
            </span>
          </Show>
        </div>
        <Show when={p.node.page} fallback={<span>Folder</span>}>
          {(page) => (
            <span {...stylex.attrs(styles.statusCell)}>
              <span
                {...stylex.attrs(
                  styles.pill,
                  p.filters.status(page()).key === "published" && styles.live,
                )}
                data-status={p.filters.status(page()).key}
              >
                {p.filters.status(page()).label}
              </span>
              <AudienceBadge
                page={page()}
                live={p.liveAudiences[page().id]}
                personalized={p.personalized.includes(page().id)}
              />
              <Show when={p.schedules.find((s) => s.page_id === page().id)}>
                {(schedule) => (
                  <span
                    {...stylex.attrs(styles.pill, styles.scheduled)}
                    data-status={schedule().error ? "failed" : "scheduled"}
                  >
                    {schedule().error
                      ? "Schedule failed"
                      : `Scheduled ${formatTime(schedule().publish_at)}`}
                  </span>
                )}
              </Show>
              <Show when={p.expiries.find((e) => e.page_id === page().id)}>
                {(expiry) => (
                  <span {...stylex.attrs(styles.pill, styles.scheduled)} data-status="scheduled">
                    Expires {formatTime(expiry().unpublish_at)}
                  </span>
                )}
              </Show>
            </span>
          )}
        </Show>
        <Show when={p.node.page} fallback={<span>—</span>}>
          {(page) => <LastEdited page={page()} edit={p.filters.edits().get(page().id)} />}
        </Show>
        <span {...stylex.attrs(styles.rowActions)}>
          <button
            {...stylex.attrs(common.button, styles.addChild)}
            onClick={() => p.onAdd(p.node.path)}
          >
            + Child
          </button>
          <Show when={p.node.page}>
            {(page) => (
              <button
                {...stylex.attrs(common.button, styles.addChild)}
                aria-label={`Duplicate ${page().slug}`}
                onClick={() => p.onDuplicate(page())}
              >
                Duplicate
              </button>
            )}
          </Show>
          <Show when={p.isAdmin}>
            <PackageExport path={p.node.path} />
          </Show>
        </span>
      </div>
      <Show when={open() && p.node.children.length}>
        <ul {...stylex.attrs(styles.treeList)}>
          <For each={p.rows.shown(p.node)}>
            {(child) => <PageTreeRows {...p} node={child} level={p.level + 1} />}
          </For>
          <MoreRows rows={p.rows} folder={p.node} />
        </ul>
      </Show>
    </li>
  );
}
