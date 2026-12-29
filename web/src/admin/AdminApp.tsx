import { createMemo, createSignal, For, Show, untrack } from "solid-js";
import { render, type JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { createActivity } from "../lib/activity";
import { createRequest, errorMessage } from "../lib/resource";
import { api, ApiError } from "../lib/api";
import { setDiagnosticsContext } from "../lib/diagnostics";
import type { ComponentType, ItemType, Opened, Page, Template } from "../types";
import { Icon } from "./Icon";
import "./desk.css";
import { liveAudiences } from "../lib/fields";
import { isPersonalized } from "../lib/visitors";
import { Login } from "./Login";
import { PageEditor } from "./PageEditor";
import { DefinitionEditor } from "./DefinitionEditor";
import { ContentSidebar } from "./ContentSidebar";
import { OrganizationEditor } from "./OrganizationEditor";
import { AccountEditor } from "./AccountEditor";
import { createNotices, Notices } from "./Notices";
import type { Elsewhere } from "./OpenElsewhere";
import { Reviews } from "./Reviews";
import { toDo, workQueue } from "../lib/queue";
import { allReviews, type AnyReview, isItemReview, reviewKey } from "../lib/reviews";
import { MediaLibrary } from "./MediaLibrary";
import { Webhooks } from "./Webhooks";
import { common } from "../common.stylex";
import { PageHome } from "./PageHome";
import { ErrorAlert } from "./ErrorAlert";
import type { SharedContent } from "./ItemField";
import { SharedContentScreen } from "./SharedContent";
import { Trash } from "./Trash";
import { createFilterChoice } from "./PageFilters";
import { SitePagesProvider } from "./PagePicker";
import { sidebar } from "./sidebar.stylex";
import { SidebarLink } from "./SidebarLink";
import { createAddress, type Place, placeAt, screenNames } from "./address";
import type { DefinitionKind } from "./contentSearch";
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
  toDo: {
    marginLeft: "auto",
    padding: "2px 6px",
    fontSize: 11,
    fontWeight: 600,
    backgroundColor: "var(--fill)",
    color: "var(--on-fill)",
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
/** What others need to know about: only pages and shared items show who has them open. */
const openedAt = ({ section, id }: Place): Opened | undefined =>
  id === undefined || (section !== "pages" && section !== "items")
    ? undefined
    : { kind: section === "pages" ? "page" : "item", id };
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
  const activity = createActivity(openedAt(untrack(place)), refreshReviews);
  const [navigation, setNavigation] = createSignal(0);
  const [dirty, setDirty] = createSignal(false);
  const [loggedOut, setLoggedOut] = createSignal(false);
  const [navigationOpen, setNavigationOpen] = createSignal(false);
  const filterChoice = createFilterChoice();
  const guard = () => !dirty() || confirm("Discard your unsaved changes?");
  /** Shows `next`, also in the address once there is a workspace. */
  function goTo(next: Place) {
    setPlace(next);
    activity.show(openedAt(next));
    if (untrack(data)) address.show(next);
  }
  /** Leaves the screen for `place`, unless there are unsaved changes that the member keeps. */
  function open(place: Place) {
    if (!guard()) return false;
    openAnew(place);
    setNavigationOpen(false);
    return true;
  }
  /** Shows `place` from what the server has, without what was typed there. */
  function openAnew(place: Place) {
    goTo(place);
    setNavigation(untrack(navigation) + 1);
    setDirty(false);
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
  /** Who else has this open, and the draft that they may have saved. */
  const elsewhere = (opened: Opened): Elsewhere => ({
    people: activity.people(opened),
    draft: activity.draft(opened),
    me: data()?.access.id ?? "",
    async onLoad() {
      if (!guard()) return;
      await refreshReviews();
      openAnew(untrack(place));
    },
  });
  /** Hears at once who saved a newer version when a save is refused, and not at the next round. */
  async function saving<T>(save: Promise<T>) {
    try {
      return await save;
    } catch (e) {
      void activity.ask();
      throw e;
    }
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
              peopleOn={(id) =>
                activity
                  .people({ kind: "page", id })
                  .filter((person) => person.id !== data()?.access.id)
              }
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
                    await activity.leave();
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
              <Notices notices={notices} activity={activity} onOpen={openNews} />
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
                                elsewhere={elsewhere({ kind: "item", id: itemId() ?? "" })}
                                onSave={(item) => saving(api.saveItem(item))}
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
                                        elsewhere={elsewhere({ kind: "page", id: id() })}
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
                                          const result = await saving(api.savePage(value));
                                          setOpened(result);
                                          await refresh();
                                          return result;
                                        }}
                                        onAutosave={async (value) => {
                                          const saved = await saving(api.savePage(value));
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
