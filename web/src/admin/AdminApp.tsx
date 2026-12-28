import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import { render, type JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { createAction, createRequest, errorMessage } from "../lib/resource";
import { api, ApiError } from "../lib/api";
import { setDiagnosticsContext } from "../lib/diagnostics";
import type {
  Bootstrap,
  ComponentType,
  Edit,
  Fields,
  FieldValue,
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
import { defaultFields, type LiveAudiences, liveAudiences } from "../lib/fields";
import { isPersonalized } from "../lib/visitors";
import { formatTime } from "../lib/time";
import { Login } from "./Login";
import { PageEditor } from "./PageEditor";
import { DefinitionEditor } from "./DefinitionEditor";
import { ContentSidebar } from "./ContentSidebar";
import { OrganizationEditor } from "./OrganizationEditor";
import { AccountEditor } from "./AccountEditor";
import { createNotices, Notices } from "./Notices";
import { Reviews } from "./Reviews";
import { toDo, workQueue } from "../lib/queue";
import { allReviews, type AnyReview, isItemReview, reviewKey } from "../lib/reviews";
import { PackageExport, PackageInstall } from "./Packages";
import { MediaLibrary } from "./MediaLibrary";
import { Webhooks } from "./Webhooks";
import { common } from "../common.stylex";
import { AudienceBadge } from "./Audience";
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
import { ParentField } from "./ParentField";
import { SitePagesProvider } from "./PagePicker";
import { sidebar } from "./sidebar.stylex";
import { SidebarLink } from "./SidebarLink";
import { createFolderRows } from "./Tree";
import { createAddress, type Place, placeAt, screenNames } from "./address";
import type { DefinitionKind } from "./contentSearch";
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
  opening: { padding: 24 },
  shell: {
    display: { default: "grid", "@media (max-width: 720px)": "block" },
    gridTemplateColumns: "238px minmax(0, 1fr)",
    gridTemplateRows: "76px minmax(0, 1fr)",
    height: { default: "100vh", "@media (max-width: 720px)": "auto" },
    minHeight: "100dvh",
    fontFamily: "Inter, system-ui, sans-serif",
    color: "var(--ink)",
    accentColor: "var(--accent)",
    backgroundColor: "var(--canvas)",
  },
  // Shown only while it has the keyboard focus.
  skip: {
    position: "fixed",
    top: { default: -100, ":focus": 8 },
    left: 8,
    zIndex: 10,
    padding: "10px 16px",
    fontWeight: 600,
    textDecoration: "none",
    backgroundColor: "var(--fill)",
    color: "var(--on-fill)",
  },
  topbar: {
    gridColumn: 1,
    padding: { default: "18px 23px", "@media (max-width: 720px)": "12px 16px" },
    color: "var(--rail-on-ink)",
    backgroundColor: "var(--rail)",
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 16,
  },
  role: {
    display: "flex",
    alignItems: "center",
    justifyContent: "start",
    gap: 11,
    padding: "10px 12px",
    fontSize: 13,
    fontWeight: 500,
    textTransform: "capitalize",
    color: "var(--rail-ink)",
  },
  initial: {
    display: "grid",
    placeItems: "center",
    width: 30,
    height: 30,
    lineHeight: 1,
    color: "var(--on-mark)",
    backgroundColor: "var(--ink)",
  },
  navigationToggle: {
    display: { default: "none", "@media (max-width: 720px)": "block" },
    fontSize: 12,
    color: "var(--ink)",
  },
  navigationClosed: { display: { default: "flex", "@media (max-width: 720px)": "none" } },
  sidebar: {
    "--muted": "var(--rail-muted)",
    "--line": "var(--rail-line)",
    "--focus-offset": "-2px",
    display: "flex",
    flexDirection: "column",
    padding: "0 14px 20px",
    backgroundColor: "var(--rail)",
    scrollbarWidth: "thin",
    scrollbarColor: "var(--line) transparent",
    // On a narrow screen the whole window scrolls, and rows that stay in view need its scrolling.
    overflowY: { default: "auto", "@media (max-width: 720px)": "visible" },
  },
  brand: { color: "inherit", textDecoration: "none" },
  logo: { stroke: "var(--rail)" },
  sidebarFoot: {
    marginTop: 22,
    display: "grid",
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    paddingTop: 10,
  },
  workspace: {
    gridColumn: 2,
    gridRow: "1 / 3",
    minWidth: 0,
    overflow: "auto",
    scrollbarWidth: "thin",
  },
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
  toDo: {
    marginLeft: "auto",
    padding: "2px 6px",
    fontSize: 11,
    fontWeight: 600,
    backgroundColor: "var(--fill)",
    color: "var(--on-fill)",
  },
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
  let canvas!: HTMLDivElement;
  const request = createRequest(async () => {
    const loaded = await api.overview();
    // Only now, because the sign-in screen reads the address it was sent to.
    address.show(place());
    return loaded;
  });
  const authConfig = createRequest(api.authConfig);
  const passwords = () => authConfig.value()?.method === "password";
  const data = () => (request.error() ? undefined : request.value());
  const refetch = request.refetch;
  const live = createMemo(() => {
    const loaded = data();
    return loaded ? liveAudiences(loaded) : {};
  });
  const [place, setPlace] = createSignal(placeAt(location));
  const section = () => place().section;
  const opened = (...sections: Place["section"][]) =>
    sections.includes(section()) ? place().id : undefined;
  const pageId = () => opened("pages");
  const itemId = () => opened("items");
  const definitionId = () => opened("templates", "component-types", "item-types");
  const componentId = () => place().component;
  /** The submission on screen in Reviews. */
  const [reading, setReading] = createSignal<string>();
  const notices = createNotices(data, reading);
  const [navigation, setNavigation] = createSignal(0);
  const [dirty, setDirty] = createSignal(false);
  const [loggedOut, setLoggedOut] = createSignal(false);
  const [navigationOpen, setNavigationOpen] = createSignal(false);
  const filterChoice = createFilterChoice();
  const guard = () => !dirty() || confirm("Discard your unsaved changes?");
  /** Shows `next`, also in the address once there is a workspace. */
  function goTo(next: Place) {
    setPlace(next);
    if (untrack(data)) address.show(next);
  }
  /** Leaves the screen for `place`, unless there are unsaved changes that the member keeps. */
  function open(place: Place) {
    if (!guard()) return false;
    goTo(place);
    setNavigation(untrack(navigation) + 1);
    setDirty(false);
    setNavigationOpen(false);
    return true;
  }
  /** Counts loads of the workspace, so that a slow one never replaces a newer one. */
  let loads = 0;
  /** After a delete, goes from what was deleted to its list, unless the member already left it. */
  const leave = ({ section: deleted, id }: Place) => {
    if (section() === deleted && place().id === id) goTo({ section: deleted });
  };
  /** Opens a page, or the list of them. Returns false when the member chose to stay. */
  const choose = (id?: string, component?: string) => open({ section: "pages", id, component });
  const changeSection = (section: Place["section"], id?: string) => open({ section, id });
  const address = createAddress(open);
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
  const openReview = (key?: string) => changeSection("reviews", key);
  /** The submission on screen, whose address leads back to it. */
  function read(review?: AnyReview) {
    setReading(review?.submission_id);
    if (review && untrack(section) === "reviews")
      goTo({ section: "reviews", id: reviewKey(review) });
  }
  /** Where a notice about a review leads: a decision to make, or the draft that was decided on. */
  function openNews(review: AnyReview) {
    if (review.status === "submitted") return openReview(reviewKey(review));
    return isItemReview(review) ? openItem(review.id) : choose(review.id);
  }
  const openItem = (id?: string) => changeSection("items", id);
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
  const waitingForMe = createMemo(() => {
    const loaded = data();
    return loaded ? toDo(workQueue(loaded)) : 0;
  });
  const page = () => data()?.pages.find((p) => p.id === pageId());
  const itemName = () => shared.items.find((item) => item.id === itemId())?.name;
  const definitionName = () => {
    const lists: Partial<Record<Place["section"], { id: string; name: string }[]>> = {
      templates: data()?.templates,
      "component-types": data()?.component_types,
      "item-types": data()?.item_types,
    };
    return lists[section()]?.find((definition) => definition.id === definitionId())?.name;
  };
  const reviewed = () =>
    allReviews(data()!).some((review) => reviewKey(review) === opened("reviews"));
  /**
   * Whether the address names something that is not there. The server leaves out what a member may
   * not see, so this cannot tell that apart from what was deleted, and neither does the message.
   */
  const missing = () => {
    if (!data()) return false;
    const managed = [
      "templates",
      "component-types",
      "item-types",
      "organization",
      "webhooks",
      "trash",
    ];
    return (
      (managed.includes(section()) && data()?.access.role !== "admin") ||
      (pageId() !== undefined && !page()) ||
      (itemId() !== undefined && itemName() === undefined) ||
      (opened("reviews") !== undefined && !reviewed()) ||
      (definitionId() !== undefined && definitionName() === undefined)
    );
  };
  const title = () => {
    if (!data()) return "Baddiecore";
    const name = missing()
      ? "Not found"
      : page()?.title || itemName() || definitionName() || screenNames[section()];
    // Counts the notices for someone who works in another tab.
    const news = notices.open().length;
    return `${news ? `(${news}) ` : ""}${name} · Baddiecore`;
  };
  // The title that index.html has stands outside what this component draws.
  const tab = document.querySelector("title")!;
  tab.textContent = "";
  render(() => <>{title()}</>, tab);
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
      // Opens the same address again, without the error of an earlier attempt.
      fallback={
        <Login
          onSuccess={() =>
            new URLSearchParams(location.search).has("auth_error")
              ? location.assign("/admin")
              : location.reload()
          }
          switchAccount={loggedOut()}
        />
      }
    >
      <SitePagesProvider data={data()}>
        <div {...stylex.attrs(styles.shell)} id="desk">
          <a
            {...stylex.attrs(styles.skip)}
            href="#canvas"
            onClick={(e) => {
              // Moves the focus only, so that the address stays that of the screen.
              e.preventDefault();
              canvas.focus();
            }}
          >
            Skip to content
          </a>
          <header {...stylex.attrs(styles.topbar)}>
            <a
              {...stylex.attrs(common.wordmark, styles.brand)}
              href="/admin"
              onClick={(e) => {
                if (!guard()) e.preventDefault();
              }}
            >
              <Icon name="brand" style={[common.logo, styles.logo]} />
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
              liveAudiences={live()}
              personalized={data()?.personalized ?? []}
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
              <SidebarLink
                icon="queue"
                current={section() === "queue"}
                onClick={() => changeSection("queue")}
              >
                Work queue
                <Show when={waitingForMe()}>
                  {(count) => <strong {...stylex.attrs(styles.toDo)}>{count()} to do</strong>}
                </Show>
              </SidebarLink>
              <SidebarLink
                icon="pages"
                current={section() === "pages" && !pageId()}
                onClick={() => choose()}
              >
                All pages <span {...stylex.attrs(sidebar.count)}>{data()?.pages.length}</span>
              </SidebarLink>
              <SidebarLink icon="shared" current={section() === "items"} onClick={() => openItem()}>
                Shared content <span {...stylex.attrs(sidebar.count)}>{shared.items.length}</span>
              </SidebarLink>
              <SidebarLink
                icon="review"
                current={section() === "reviews"}
                onClick={() => openReview()}
              >
                Reviews <span {...stylex.attrs(sidebar.count)}>{pendingReviews()} pending</span>
              </SidebarLink>
              <SidebarLink
                icon="media"
                current={section() === "media"}
                onClick={() => changeSection("media")}
              >
                Media <span {...stylex.attrs(sidebar.count)}>{data()?.media.length ?? 0}</span>
              </SidebarLink>
              <Show when={data()?.access.role === "admin"}>
                <SidebarLink
                  icon="trash"
                  current={section() === "trash"}
                  onClick={() => changeSection("trash")}
                >
                  Trash
                </SidebarLink>
                <SidebarLink
                  icon="people"
                  current={section() === "organization"}
                  onClick={() => changeSection("organization")}
                >
                  Organization
                </SidebarLink>
                <SidebarLink
                  icon="hook"
                  current={section() === "webhooks"}
                  onClick={() => changeSection("webhooks")}
                >
                  Webhooks
                </SidebarLink>
              </Show>
            </ContentSidebar>
            <div {...stylex.attrs(styles.sidebarFoot)}>
              <span {...stylex.attrs(styles.role)}>
                <b {...stylex.attrs(styles.initial)}>
                  {data()?.access.id.slice(0, 1).toUpperCase()}
                </b>
                {data()?.access.role === "admin" ? "Administrator" : data()?.access.role}
              </span>
              <a {...stylex.attrs(sidebar.link)} href={data()?.site_url ?? "/"} target="_blank">
                <Icon name="globe" />
                View site ↗
              </a>
              <SidebarLink
                icon="account"
                current={section() === "account"}
                onClick={() => changeSection("account")}
              >
                Account
              </SidebarLink>
              <SidebarLink
                icon="out"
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
                Sign out
              </SidebarLink>
            </div>
          </aside>
          <div
            ref={(element) => {
              canvas = element;
            }}
            {...stylex.attrs(styles.workspace)}
            id="canvas"
            tabindex={-1}
          >
            <Show when={request.loading() && !data()}>
              <div>Opening workspace…</div>
            </Show>
            <Show
              when={
                request.error() &&
                !(
                  request.error() instanceof ApiError &&
                  (request.error() as ApiError).status === 401
                )
              }
            >
              <div {...stylex.attrs(styles.state)}>
                <h1>Could not open workspace</h1>
                <ErrorAlert message={errorMessage(request.error())} screen="Opening workspace" />
                <button {...stylex.attrs(common.button)} onClick={() => void refetch()}>
                  Try again
                </button>
              </div>
            </Show>
            <Show when={missing()}>
              <div {...stylex.attrs(styles.state)}>
                <h1>Nothing to open here</h1>
                <p>
                  The address may be wrong, someone may have deleted the content, or you may not
                  have access to it. If you expected to see it, ask an administrator.
                </p>
                <button {...stylex.attrs(common.button)} onClick={() => changeSection("queue")}>
                  Go to Work queue
                </button>
              </div>
            </Show>
            <Show when={!request.error() && data()}>
              <Notices notices={notices} onChange={refreshReviews} onOpen={openNews} />
            </Show>
            <Show when={!request.error() && !missing() && data()}>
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
                                hasPassword={d().has_password}
                              />
                            }
                          >
                            <Show when={d().access.role === "admin"}>
                              <OrganizationEditor
                                passwords={passwords()}
                                singleSignOn={!!authConfig.value()?.single_sign_on}
                                memberGroups={d().member_groups}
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
                              canOpenFiles={d().access.role !== "editor"}
                              memberGroups={d().member_groups.groups}
                              folder={place().folder}
                              onFolder={(folder) => open({ section: "media", folder })}
                              onChange={(change) =>
                                request.update((now) => ({ ...now, media: change(now.media) }))
                              }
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
                                onClose={() => goTo({ section: "items" })}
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
                                initial={opened("reviews")}
                                onRefresh={refresh}
                                onRead={read}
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
                                      if (section() === kind)
                                        goTo({ section: kind, id: result.id });
                                      return result;
                                    }}
                                    onDelete={async (id) => {
                                      const kind = section() as DefinitionKind;
                                      await deleteDefinition[kind](id);
                                      leave({ section: kind, id });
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
                                        previouslyPublished={d().previously_published.includes(
                                          id(),
                                        )}
                                        liveAudience={live()[id()]}
                                        memberGroups={d().member_groups.groups}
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
                                        onSubmit={async (
                                          value,
                                          message,
                                          publishAt,
                                          unpublishAt,
                                        ) => {
                                          await api.submit(value, message, publishAt, unpublishAt);
                                          await refresh();
                                          return value;
                                        }}
                                        onPreview={(value, as) => api.preview(value.id, as)}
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
                                            personalized: current.personalized
                                              .filter((id) => id !== saved.id)
                                              .concat(
                                                saved.audience === "public" &&
                                                  isPersonalized(saved.components)
                                                  ? saved.id
                                                  : [],
                                              ),
                                            edits: [
                                              {
                                                page_id: saved.id,
                                                edited_at: Math.floor(Date.now() / 1000),
                                                edited_by: current.access.id,
                                              },
                                              ...current.edits.filter(
                                                (e) => e.page_id !== saved.id,
                                              ),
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
                                          leave({ section: "pages", id: value.id });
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
      </SitePagesProvider>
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
