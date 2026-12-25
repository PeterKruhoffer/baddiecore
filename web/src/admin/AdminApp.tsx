import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { createRequest } from "../lib/resource";
import { api, ApiError } from "../lib/api";
import { setDiagnosticsContext } from "../lib/diagnostics";
import type {
  Bootstrap,
  ComponentType,
  Edit,
  Fields,
  ItemType,
  Media,
  Page,
  PageSummary,
  Schedule,
  Expiry,
  Template,
} from "../types";
import { Icon } from "./Icon";
import { WorkQueue } from "./WorkQueue";
import "./desk.css";
import { formatTime } from "../lib/time";
import { Login } from "./Login";
import { PageEditor } from "./PageEditor";
import { DefinitionEditor } from "./DefinitionEditor";
import { ContentSidebar } from "./ContentSidebar";
import { OrganizationEditor } from "./OrganizationEditor";
import { AccountEditor } from "./AccountEditor";
import { Notices } from "./Notices";
import { Reviews } from "./Reviews";
import { type AnyReview, isItemReview, reviewKey } from "../lib/reviews";
import { PackageExport, PackageInstall } from "./Packages";
import { MediaLibrary } from "./MediaLibrary";
import { Webhooks } from "./Webhooks";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { FieldInput } from "./FieldInput";
import type { SharedContent } from "./ItemField";
import { SharedContentScreen } from "./SharedContent";
import { Trash } from "./Trash";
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
import type { DefinitionKind } from "./contentSearch";
import {
  buildPageTree,
  createFolderRows,
  freeSegment,
  isBelow,
  joinPath,
  NOT_FOUND_PATH,
  pageParentPaths,
  parentPath,
  pathSegment,
  type PageTreeNode,
} from "./pageTree";
const styles = stylex.create({
  opening: { padding: 24 },
  shell: {
    display: { default: "grid", "@media (max-width: 720px)": "block" },
    height: "100vh",
  },
  topbar: {
    color: "var(--rail-on-ink)",
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 16,
  },
  role: {
    color: "var(--rail-ink)",
    fontSize: 13,
    textTransform: "capitalize",
    display: "flex",
    alignItems: "center",
    gap: 12,
    padding: "12px 10px",
  },
  navigationToggle: {
    display: { default: "none", "@media (max-width: 720px)": "block" },
    color: "var(--ink)",
  },
  navigationClosed: { display: { default: "flex", "@media (max-width: 720px)": "none" } },
  sidebar: {
    display: "flex",
    flexDirection: "column",
    overflowY: "auto",
  },
  brand: {
    display: "flex",
    gap: 10,
    alignItems: "center",
    color: "inherit",
    textDecoration: "none",
    padding: 0,
    fontWeight: 600,
  },
  sidebarFoot: {
    marginTop: "auto",
    display: "grid",
    gap: 8,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    paddingTop: 15,
  },
  footLink: { color: "var(--muted)", textDecoration: "none", padding: 7 },
  workspace: { minWidth: 0, overflow: "auto" },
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
    borderRadius: "var(--radius)",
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
  state: { padding: "15vh 10vw" },
});
/** Creates the definition, or updates the one at `revision`. */
function saveDefinition(
  kind: DefinitionKind,
  value: Template | ComponentType | ItemType,
  revision?: string,
): Promise<Template | ComponentType | ItemType> {
  const isNew = revision === undefined;
  switch (kind) {
    case "templates":
      return isNew
        ? api.createTemplate(value as Template)
        : api.updateTemplate(value as Template, revision);
    case "component-types":
      return isNew
        ? api.createComponentType(value as ComponentType)
        : api.updateComponentType(value as ComponentType, revision);
    case "item-types":
      return isNew
        ? api.createItemType(value as ItemType)
        : api.updateItemType(value as ItemType, revision);
  }
}
const deleteDefinition: Record<DefinitionKind, (id: string) => Promise<void>> = {
  templates: api.deleteTemplate,
  "component-types": api.deleteComponentType,
  "item-types": api.deleteItemType,
};
/** Reads a page when it opens. `children` get it, and a way to replace it after a save. */
function OpenedPage(p: {
  id: string;
  children: (page: () => Page, set: (page: Page) => void) => JSX.Element;
}) {
  const request = createRequest(() => api.page(untrack(() => p.id)));
  return (
    <Show
      when={request.value()}
      fallback={
        <Show
          when={request.error()}
          fallback={
            <p {...stylex.attrs(common.muted, styles.opening)} role="status">
              Opening page…
            </p>
          }
        >
          <div {...stylex.attrs(styles.opening)}>
            <ErrorAlert
              message={`Could not open this page: ${(request.error() as Error).message}`}
              screen="Open page"
            />
            <button {...stylex.attrs(common.button)} onClick={() => void request.refetch()}>
              Retry
            </button>
          </div>
        </Show>
      }
    >
      {(page) => p.children(page, (saved) => request.update(() => saved))}
    </Show>
  );
}
export function AdminApp() {
  const request = createRequest(() => api.overview());
  const authConfig = createRequest(api.authConfig);
  const passwords = () => authConfig.value()?.method === "password";
  const data = () => (request.error() ? undefined : request.value());
  const refetch = request.refetch;
  type Section =
    | "queue"
    | "pages"
    | "media"
    | "items"
    | DefinitionKind
    | "reviews"
    | "organization"
    | "webhooks"
    | "trash"
    | "account";
  const [section, setSection] = createSignal<Section>("queue");
  const [pageId, setPageId] = createSignal<string>();
  const [componentId, setComponentId] = createSignal<string>();
  const [definitionId, setDefinitionId] = createSignal<string>();
  const [itemId, setItemId] = createSignal<string>();
  const [reviewId, setReviewId] = createSignal<string>();
  /** The submission on screen in Reviews. */
  const [reading, setReading] = createSignal<string>();
  const [navigation, setNavigation] = createSignal(0);
  const [dirty, setDirty] = createSignal(false);
  const [loggedOut, setLoggedOut] = createSignal(false);
  const [navigationOpen, setNavigationOpen] = createSignal(false);
  const filterChoice = createFilterChoice();
  const guard = () => !dirty() || confirm("Discard your unsaved changes?");
  /** Opens a page, or the list of them. Returns false when the member chose to stay. */
  function choose(id?: string, selectedComponent?: string) {
    if (!guard()) return false;
    setSection("pages");
    setPageId(id);
    setComponentId(selectedComponent);
    setDefinitionId();
    setItemId();
    setNavigation(navigation() + 1);
    setDirty(false);
    setNavigationOpen(false);
    return true;
  }
  function changeSection(next: Section, selectedDefinition?: string, selectedItem?: string) {
    if (!guard()) return false;
    setSection(next);
    setPageId();
    setComponentId();
    setDefinitionId(selectedDefinition);
    setItemId(selectedItem);
    setNavigation(navigation() + 1);
    setDirty(false);
    setNavigationOpen(false);
    return true;
  }
  /** Counts loads of the workspace, so that a slow one never replaces a newer one. */
  let loads = 0;
  async function refresh() {
    loads++;
    await refetch();
  }
  /**
   * Loads what others may have changed while this member works. A failure changes nothing,
   * and definitions and media stay as they were, since a form may be open on them.
   */
  async function refreshReviews() {
    const load = ++loads;
    const next = await api.overview();
    if (load !== loads) return;
    request.update((current) => ({
      ...next,
      templates: current.templates,
      component_types: current.component_types,
      item_types: current.item_types,
      definition_revisions: current.definition_revisions,
      media: current.media,
    }));
  }
  function openReview(key?: string) {
    if (!changeSection("reviews")) return false;
    setReviewId(key);
    return true;
  }
  /** Where a notice about a review leads: a decision to make, or the draft that was decided on. */
  function openNews(review: AnyReview) {
    if (review.status === "submitted") return openReview(reviewKey(review));
    return isItemReview(review) ? openItem(review.id) : choose(review.id);
  }
  const openItem = (id?: string) => changeSection("items", undefined, id);
  const shared: SharedContent = {
    get items() {
      return data()?.items ?? [];
    },
    get types() {
      return data()?.item_types ?? [];
    },
    refresh,
    open: openItem,
  };
  const pendingReviews = () =>
    [...(data()?.reviews ?? []), ...(data()?.item_reviews ?? [])].filter(
      (r) => r.status === "submitted",
    ).length;
  const page = () => data()?.pages.find((p) => p.id === pageId());
  setDiagnosticsContext(() => ({
    Role: data()?.access.role,
    Section: section(),
    "Page ID": page()?.id,
    "Page path": page()?.slug,
    "Page revision": page() && String(page()!.revision),
    "Definition ID": definitionId(),
    "Item ID": itemId(),
    "Unsaved changes": dirty() ? "yes" : "no",
  }));
  if (typeof window !== "undefined")
    window.onbeforeunload = () => (dirty() ? "Unsaved changes" : undefined);
  return (
    <Show
      when={
        !loggedOut() &&
        !(request.error() instanceof ApiError && (request.error() as ApiError).status === 401)
      }
      fallback={<Login onSuccess={() => window.location.reload()} />}
    >
      <div {...stylex.attrs(styles.shell)} id="desk" data-screen={pageId() ? "editor" : section()}>
        <header {...stylex.attrs(styles.topbar)}>
          <a
            {...stylex.attrs(styles.brand)}
            href="/admin"
            onClick={(e) => {
              if (!guard()) e.preventDefault();
            }}
          >
            <Icon name="brand" />
            <span>Baddiecore</span>
          </a>
          <button
            {...stylex.attrs(common.button, styles.navigationToggle)}
            aria-expanded={navigationOpen() ? "true" : "false"}
            aria-controls="workspace-navigation"
            onClick={() => setNavigationOpen(!navigationOpen())}
          >
            {navigationOpen() ? "Close navigation" : "Navigation"}
          </button>
        </header>
        <aside
          id="workspace-navigation"
          {...stylex.attrs(styles.sidebar, !navigationOpen() && styles.navigationClosed)}
        >
          <ContentSidebar
            pages={data()?.pages ?? []}
            componentTypes={data()?.component_types ?? []}
            templates={data()?.templates ?? []}
            items={shared.items}
            itemTypes={shared.types}
            canManageDefinitions={data()?.access.role === "admin"}
            selectedSection={section()}
            selectedPageId={pageId()}
            selectedComponentId={componentId()}
            selectedDefinitionId={definitionId()}
            selectedItemId={itemId()}
            onNavigatePage={choose}
            onNavigateItem={openItem}
            onNavigateDefinition={(kind, id) => changeSection(kind, id)}
          >
            <button
              aria-current={section() === "queue" ? "page" : undefined}
              onClick={() => changeSection("queue")}
            >
              <Icon name="queue" />
              Work queue
            </button>
            <button
              aria-current={section() === "pages" && !pageId() ? "page" : undefined}
              onClick={() => choose()}
            >
              <Icon name="pages" />
              All pages <span>{data()?.pages.length}</span>
            </button>
            <button
              aria-current={section() === "items" ? "page" : undefined}
              onClick={() => openItem()}
            >
              <Icon name="shared" />
              Shared content <span>{shared.items.length}</span>
            </button>
            <button
              aria-current={section() === "reviews" ? "page" : undefined}
              onClick={() => openReview()}
            >
              <Icon name="review" />
              Reviews <span>{pendingReviews()} pending</span>
            </button>
            <button
              aria-current={section() === "media" ? "page" : undefined}
              onClick={() => changeSection("media")}
            >
              <Icon name="media" />
              Media <span>{data()?.media.length ?? 0}</span>
            </button>
            <Show when={data()?.access.role === "admin"}>
              <button
                aria-current={section() === "trash" ? "page" : undefined}
                onClick={() => changeSection("trash")}
              >
                <Icon name="trash" />
                Trash
              </button>
              <button
                aria-current={section() === "organization" ? "page" : undefined}
                onClick={() => changeSection("organization")}
              >
                <Icon name="people" />
                Organization
              </button>
              <button
                aria-current={section() === "webhooks" ? "page" : undefined}
                onClick={() => changeSection("webhooks")}
              >
                <Icon name="hook" />
                Webhooks
              </button>
            </Show>
          </ContentSidebar>
          <div {...stylex.attrs(styles.sidebarFoot)}>
            <span {...stylex.attrs(styles.role)}>
              <b>{data()?.access.id.slice(0, 1).toUpperCase()}</b>
              {data()?.access.role === "admin" ? "Administrator" : data()?.access.role}
            </span>
            <a {...stylex.attrs(styles.footLink)} href={data()?.site_url ?? "/"} target="_blank">
              <Icon name="globe" />
              View site ↗
            </a>
            <button
              aria-current={section() === "account" ? "page" : undefined}
              onClick={() => changeSection("account")}
            >
              <Icon name="account" />
              Account
            </button>
            <button
              onClick={async () => {
                if (!guard()) return;
                try {
                  const result = await api.logout();
                  setDirty(false);
                  setLoggedOut(true);
                  if (result?.redirect_url) window.location.assign(result.redirect_url);
                } catch {
                  await refetch();
                }
              }}
            >
              <Icon name="out" />
              Sign out
            </button>
          </div>
        </aside>
        <div {...stylex.attrs(styles.workspace)} id="canvas">
          <Show when={request.loading() && !data()}>
            <div>Opening workspace…</div>
          </Show>
          <Show
            when={
              request.error() &&
              !(request.error() instanceof ApiError && (request.error() as ApiError).status === 401)
            }
          >
            <div {...stylex.attrs(styles.state)}>
              <h1>Could not open workspace</h1>
              <ErrorAlert
                message={
                  request.error() instanceof Error
                    ? (request.error() as Error).message
                    : "Request failed"
                }
                screen="Opening workspace"
              />
              <button {...stylex.attrs(common.button)} onClick={() => void refetch()}>
                Try again
              </button>
            </div>
          </Show>
          <Show when={!request.error() && data()}>
            {(loaded) => (
              <Notices
                data={loaded()}
                reading={reading()}
                onChange={refreshReviews}
                onOpen={openNews}
              />
            )}
          </Show>
          <Show when={!request.error() && data()}>
            {(dataAccessor) => {
              const d = () => dataAccessor();
              return (
                <Show
                  when={
                    section() !== "organization" &&
                    section() !== "account" &&
                    section() !== "webhooks" &&
                    section() !== "trash"
                  }
                  fallback={
                    <Show
                      when={section() !== "trash"}
                      fallback={
                        <Show when={d().access.role === "admin"}>
                          <Trash
                            itemTypes={d().item_types}
                            onRefresh={refresh}
                            onOpenPage={choose}
                            onOpenItem={openItem}
                          />
                        </Show>
                      }
                    >
                      <Show
                        when={section() !== "webhooks"}
                        fallback={
                          <Show when={d().access.role === "admin"}>
                            <Webhooks />
                          </Show>
                        }
                      >
                        <Show
                          when={section() === "organization"}
                          fallback={
                            <AccountEditor
                              id={d().access.id}
                              isAdmin={d().access.role === "admin"}
                              passwords={passwords()}
                            />
                          }
                        >
                          <Show when={d().access.role === "admin"}>
                            <OrganizationEditor
                              passwords={passwords()}
                              onDirty={setDirty}
                              onRefresh={refresh}
                            />
                          </Show>
                        </Show>
                      </Show>
                    </Show>
                  }
                >
                  <Show
                    when={section() !== "media" && section() !== "items"}
                    fallback={
                      <Show
                        when={section() === "items"}
                        fallback={
                          <MediaLibrary
                            media={d().media}
                            isAdmin={d().access.role === "admin"}
                            onRefresh={refresh}
                          />
                        }
                      >
                        <For each={[navigation()]}>
                          {() => (
                            <SharedContentScreen
                              data={d()}
                              shared={shared}
                              itemId={itemId()}
                              onRefresh={refresh}
                              onOpenPage={choose}
                              onClose={() => setItemId()}
                              onDirty={setDirty}
                            />
                          )}
                        </For>
                      </Show>
                    }
                  >
                    <Show
                      when={section() !== "reviews"}
                      fallback={
                        <For each={[navigation()]}>
                          {() => (
                            <Reviews
                              data={d()}
                              initial={reviewId()}
                              onRefresh={refresh}
                              onRead={setReading}
                              onOpen={choose}
                              onOpenItem={openItem}
                            />
                          )}
                        </For>
                      }
                    >
                      <Show
                        when={section() === "pages" || section() === "queue"}
                        fallback={
                          <Show when={d().access.role === "admin"}>
                            <For each={[navigation()]}>
                              {() => (
                                <DefinitionEditor
                                  kind={section() as DefinitionKind}
                                  initialId={definitionId()}
                                  templates={d().templates}
                                  componentTypes={d().component_types}
                                  itemTypes={d().item_types}
                                  onDirty={setDirty}
                                  onSave={async (value, isNew) => {
                                    const kind = section() as DefinitionKind;
                                    const revision =
                                      d().definition_revisions[`${kind}/${value.id}`] ?? "";
                                    const result = await saveDefinition(
                                      kind,
                                      value,
                                      isNew ? undefined : revision,
                                    );
                                    await refresh();
                                    setDefinitionId(result.id);
                                    return result;
                                  }}
                                  onDelete={async (id) => {
                                    await deleteDefinition[section() as DefinitionKind](id);
                                    setDefinitionId();
                                    await refresh();
                                  }}
                                />
                              )}
                            </For>
                          </Show>
                        }
                      >
                        <Show
                          when={page() && pageId()}
                          fallback={
                            <PageHome
                              queue={section() === "queue" ? d() : undefined}
                              onWebhooks={() => changeSection("webhooks")}
                              list={d()}
                              filterChoice={filterChoice}
                              pages={d().pages}
                              templates={d().templates}
                              media={d().media}
                              shared={shared}
                              onMediaUploaded={refresh}
                              paths={d().access.role === "editor" ? d().access.paths : ["/"]}
                              isAdmin={d().access.role === "admin"}
                              onInstalled={refresh}
                              onChoose={choose}
                              onChooseItem={openItem}
                              onReview={openReview}
                              onCreate={async (value) => {
                                const created = await api.createPage(value);
                                await refresh();
                                choose(created.id);
                              }}
                              onDuplicate={async (id, value) => {
                                const copy = await api.duplicatePage(id, value);
                                await refresh();
                                choose(copy.id);
                              }}
                            />
                          }
                        >
                          {(id) => (
                            <For each={[`${id()}:${navigation()}`]}>
                              {() => (
                                <OpenedPage id={id()}>
                                  {(opened, setOpened) => (
                                    <PageEditor
                                      page={opened()}
                                      previouslyPublished={d().previously_published.includes(id())}
                                      initialComponentId={componentId()}
                                      pages={d().pages}
                                      templates={d().templates}
                                      componentTypes={d().component_types}
                                      media={d().media}
                                      shared={shared}
                                      onMediaUploaded={refresh}
                                      isAdmin={d().access.role === "admin"}
                                      paths={
                                        d().access.role === "editor" ? d().access.paths : ["/"]
                                      }
                                      review={d().reviews.find((r) => r.id === pageId())}
                                      schedule={d().schedules.find((s) => s.page_id === pageId())}
                                      canCancelSchedule={d().access.role !== "editor"}
                                      expiry={d().expiries.find((e) => e.page_id === pageId())}
                                      onChangeExpiry={async (value, unpublishAt) => {
                                        await (unpublishAt === undefined
                                          ? api.removeExpiry(value.id)
                                          : api.setExpiry(value.id, unpublishAt));
                                        await refresh();
                                      }}
                                      onSchedule={async (value, publishAt, unpublishAt) => {
                                        await api.schedule(value, publishAt, unpublishAt);
                                        await refresh();
                                        return value;
                                      }}
                                      onCancelSchedule={async (value) => {
                                        await api.cancelSchedule(value.id);
                                        await refresh();
                                      }}
                                      onSubmit={async (value, message, publishAt, unpublishAt) => {
                                        await api.submit(value, message, publishAt, unpublishAt);
                                        await refresh();
                                        return value;
                                      }}
                                      onPreview={(value, edit) => api.preview(value.id, edit)}
                                      onCheckPreview={(value) => api.checkPreview(value.id)}
                                      appPreview={d().app_preview}
                                      connected={d().site_url !== "/"}
                                      onDelivery={() => api.pageDelivery(id())}
                                      onWebhooks={
                                        d().access.role === "admin"
                                          ? () => changeSection("webhooks")
                                          : undefined
                                      }
                                      onDirty={setDirty}
                                      onMoved={async (value) => {
                                        setOpened(value);
                                        await refresh();
                                      }}
                                      onSave={async (value) => {
                                        const result = await api.savePage(value);
                                        setOpened(result);
                                        await refresh();
                                        return result;
                                      }}
                                      onAutosave={async (value) => {
                                        const saved = await api.savePage(value);
                                        setOpened(saved);
                                        request.update((current) => ({
                                          ...current,
                                          pages: current.pages.map((p) =>
                                            p.id === saved.id ? saved : p,
                                          ),
                                          edits: [
                                            {
                                              page_id: saved.id,
                                              edited_at: Math.floor(Date.now() / 1000),
                                              edited_by: current.access.id,
                                            },
                                            ...current.edits.filter((e) => e.page_id !== saved.id),
                                          ],
                                        }));
                                        return saved;
                                      }}
                                      onSaveItem={async (value) => {
                                        const saved = await api.saveItem(value);
                                        request.update((current) => ({
                                          ...current,
                                          items: current.items.map((i) =>
                                            i.id === saved.id ? saved : i,
                                          ),
                                        }));
                                        return saved;
                                      }}
                                      onPublish={async (value, unpublishAt) => {
                                        const result = await api.publish(value, unpublishAt);
                                        await refresh();
                                        return result;
                                      }}
                                      onUnpublish={async (value) => {
                                        const result = await api.unpublish(value.id);
                                        await refresh();
                                        return result;
                                      }}
                                      onUnpublishComponent={async (value, componentId) => {
                                        const result = await api.unpublishComponent(
                                          value,
                                          componentId,
                                        );
                                        await refresh();
                                        return result;
                                      }}
                                      onDelete={async (value) => {
                                        await api.deletePage(value.id);
                                        setPageId();
                                        setDirty(false);
                                        await refresh();
                                      }}
                                    />
                                  )}
                                </OpenedPage>
                              )}
                            </For>
                          )}
                        </Show>
                      </Show>
                    </Show>
                  </Show>
                </Show>
              );
            }}
          </Show>
        </div>
      </div>
    </Show>
  );
}
function PageHome(p: {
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
  const [segment, setSegment] = createSignal("");
  const [title, setTitle] = createSignal("");
  const [templateId, setTemplateId] = createSignal("");
  const [fields, setFields] = createSignal<Fields>({});
  const chosenTemplate = () => p.templates.find((t) => t.id === templateId()) ?? p.templates[0];
  // A page cannot be saved without its required page fields, so the dialog asks for them.
  const requiredFields = () => chosenTemplate()?.fields?.filter((f) => f.required) ?? [];
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [collapsed, setCollapsed] = createSignal(new Set<string>());
  const tree = createMemo(() => buildPageTree(p.pages));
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
  /** Every path can be a parent, so the menu is filled only while its dialog is open. */
  const parents = createMemo(() =>
    creating()
      ? [...new Set([...pageParentPaths(p.pages), ...p.paths, ...p.paths.map(parentPath)])].sort()
      : [],
  );
  const everyParent = createMemo(() =>
    [...new Set([...pageParentPaths(p.pages), ...p.paths])].sort(),
  );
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
  const openCreate = (path = p.paths[0] || "/") => {
    setSource(undefined);
    setTitle("");
    setParent(path);
    setSegment("");
    setTemplateId("");
    setFields({});
    setError("");
    setCreating(true);
    createDialog.showModal();
  };
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy()) return;
    setBusy(true);
    setError("");
    const form = new FormData(e.currentTarget as HTMLFormElement);
    const slug = joinPath(String(form.get("parent")), String(form.get("segment")));
    const original = source();
    try {
      await (original
        ? p.onDuplicate(original.id, { title: title(), slug, descendants: form.has("descendants") })
        : p.onCreate({
            title: title(),
            slug,
            template_id: String(form.get("template_id")),
            fields: fields(),
          }));
      createDialog.close();
    } catch (e) {
      setError(
        e instanceof Error ? e.message : `Could not ${original ? "duplicate" : "create"} page`,
      );
    } finally {
      setBusy(false);
    }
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
                parents={everyParent()}
                reviews={p.list.reviews}
                isAdmin={p.isAdmin}
                onRefresh={p.onInstalled}
              />
              <div {...stylex.attrs(styles.treeRow, styles.tableHead)}>
                <span>Page</span>
                <span>Status</span>
                <span>Last edited</span>
                <span>Actions</span>
              </div>
              <ul {...stylex.attrs(styles.treeList)} aria-label="Page tree">
                <For
                  each={rows.shown({ path: "", name: "", children: listed() })}
                  fallback={
                    <li {...stylex.attrs(styles.moreRow)}>No page matches these filters.</li>
                  }
                >
                  {(node) => (
                    <PageTreeRows
                      filters={filters}
                      selection={selection}
                      node={node}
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
          createDialog.querySelector("form")?.reset();
          setSegment("");
          setTitle("");
          setParent("/");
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
          <label {...stylex.attrs(common.label)}>
            Parent
            <select
              {...stylex.attrs(common.control)}
              name="parent"
              value={parent()}
              onChange={(e) => setParent(e.currentTarget.value)}
            >
              <For each={parents()}>{(path) => <option value={path}>{path}</option>}</For>
            </select>
          </label>
          <label {...stylex.attrs(common.label)}>
            URL segment
            <input
              {...stylex.attrs(common.control)}
              name="segment"
              required={parent() !== "/" || p.pages.some((page) => page.slug === "/")}
              pattern="[A-Za-z0-9_\-]+"
              placeholder="about"
              value={segment()}
              onInput={(e) => setSegment(e.currentTarget.value)}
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
          <Show when={!p.pages.some((page) => page.slug === "/")}>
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
                onChange={(e) => {
                  setTemplateId(e.currentTarget.value);
                  setFields({});
                }}
              >
                <For each={p.templates}>{(t) => <option value={t.id}>{t.name}</option>}</For>
              </select>
            </label>
            <For each={requiredFields().map((field) => field.name)}>
              {(name) => {
                const field = untrack(() => requiredFields().find((f) => f.name === name)!);
                return (
                  <FieldInput
                    field={field}
                    value={fields()[name]}
                    pages={p.pages}
                    media={p.media}
                    shared={p.shared}
                    onMediaUploaded={p.onMediaUploaded}
                    onChange={(value) => {
                      const next = { ...fields() };
                      if (value === undefined) delete next[name];
                      else next[name] = value;
                      setFields(next);
                    }}
                  />
                );
              }}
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
      <div {...stylex.attrs(styles.treeRow)}>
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
                <strong>{page().title}</strong> <code>{page().slug}</code>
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
