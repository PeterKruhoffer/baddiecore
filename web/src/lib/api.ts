import type {
  Activity,
  AgentClient,
  Agents,
  Audience,
  Bootstrap,
  ComponentType,
  Content,
  FoundComponents,
  HistoryEntry,
  HistoryEvent,
  Item,
  ItemContent,
  ItemReview,
  ItemType,
  ItemUses,
  ItemVersion,
  Media,
  MemberGroups,
  MediaId,
  NewItem,
  MovePlan,
  Opened,
  Organization,
  PackageResult,
  Page,
  PageRestore,
  PageDelivery,
  PreviewCheck,
  PreviewLink,
  Review,
  ReviewSummary,
  Schedule,
  Expiry,
  Template,
  Trash,
  Version,
  WebhookLog,
} from "../types";
import { recordRequest, redactPath } from "./diagnostics";
import { previewQuery, type Visitor } from "./visitors";
export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
    super(message);
  }
}
/** What an editor reads when the draft they save is no longer the latest. */
export const STALE =
  "Not saved: someone else saved a newer version after you opened this. Copy any text you want to keep, then reload your browser to continue from their version.";
async function failure(response: Response) {
  let message = `Request failed (${response.status})`;
  try {
    message = (await response.json()).error || message;
  } catch {}
  if (message === "stale revision") message = STALE;
  return new ApiError(message, response.status);
}
/** Fetches and records the outcome for diagnostics; throws an ApiError on a non-2xx response. */
async function send(url: string, init?: RequestInit) {
  const at = new Date();
  const method = init?.method ?? "GET";
  const path = redactPath(url);
  try {
    const response = await fetch(url, { credentials: "same-origin", ...init });
    const error = response.ok ? undefined : await failure(response);
    recordRequest(
      {
        at,
        method,
        path,
        status: response.status,
        ms: Date.now() - at.getTime(),
        error: error?.message,
        requestId: response.headers.get("X-Request-Id") ?? undefined,
      },
      response.headers.get("X-Baddiecore-Version"),
    );
    if (error) throw error;
    return response;
  } catch (e) {
    if (e instanceof ApiError) throw e;
    const error = e instanceof Error ? e.message : String(e);
    recordRequest({
      at,
      method,
      path,
      status: "network error",
      ms: Date.now() - at.getTime(),
      error,
    });
    throw e;
  }
}
async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await send(url, {
    ...init,
    headers: { "Content-Type": "application/json", ...init?.headers },
  });
  return response.status === 204 ? (undefined as T) : response.json();
}
/** Resolves a media or file field's stored value to its library item, if any. */
export const findMedia = (media: Media[], value: string | undefined) =>
  value ? media.find((item) => item.id === value) : undefined;
export const mediaUrl = (id: MediaId) => `/media/${encodeURIComponent(id)}`;
/** The field kind that accepts this library item: `file` for PDFs, `media` for images. */
export const mediaKind = (item: Media) =>
  item.content_type === "application/pdf" ? ("file" as const) : ("media" as const);
/** A PDF's public address. It ends in the filename, which browsers save it under. */
export const fileUrl = (item: Media) => `${mediaUrl(item.id)}/${encodeURIComponent(item.filename)}`;
/** Where people who work in the admin open a file, also one for members. */
export const ownFileUrl = (item: Media) =>
  item.audience
    ? `/api/admin/media/${encodeURIComponent(item.id)}/file`
    : mediaKind(item) === "file"
      ? fileUrl(item)
      : mediaUrl(item.id);
const pageUrl = (id: string) => `/api/admin/pages/${encodeURIComponent(id)}`;
const itemUrl = (id: string) => `/api/admin/items/${encodeURIComponent(id)}`;
const trashUrl = (kind: "pages" | "items", id: string) =>
  `/api/admin/trash/${kind}/${encodeURIComponent(id)}`;
export type BatchAction =
  | { action: "publish" | "unpublish" | "submit" | "delete" }
  | { action: "move"; parent: string };
export const api = {
  /**
   * Says what this tab has open and hears what others do, or nothing when the server does not
   * answer. Asking often leaves no trace in diagnostics.
   */
  activity: (tab: string, open: Opened | undefined): Promise<Activity | undefined> =>
    fetch("/api/admin/activity", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tab, open: open ?? null }),
      // Reaches the server also when the tab is closing.
      keepalive: true,
      // A connection that died while the computer slept would otherwise hold up the next one.
      signal: AbortSignal.timeout(10_000),
    })
      .then((response) => (response.ok ? response.json() : undefined))
      .catch(() => undefined),
  authConfig: () =>
    request<{ method: "password" | "redirect"; label?: string; single_sign_on?: string }>(
      "/api/auth/config",
    ),
  login: (username: string, password: string) =>
    request<void>("/api/login", {
      method: "POST",
      body: JSON.stringify({ username, password }),
    }),
  changePassword: (current_password: string, password: string) =>
    request<void>("/api/account/password", {
      method: "POST",
      body: JSON.stringify({ current_password, password }),
    }),
  setMemberPassword: (id: string, password: string) =>
    request<void>(`/api/admin/members/${encodeURIComponent(id)}/password`, {
      method: "PUT",
      body: JSON.stringify({ password }),
    }),
  logout: () => request<{ redirect_url: string } | undefined>("/api/logout", { method: "POST" }),
  overview: () => request<Bootstrap>("/api/admin/overview"),
  page: (id: string) => request<Page>(pageUrl(id)),
  searchComponents: (query: string) =>
    request<FoundComponents>(`/api/admin/search?query=${encodeURIComponent(query)}`),
  organization: () => request<Organization>("/api/admin/organization"),
  saveMemberGroups: (value: MemberGroups) =>
    request<MemberGroups>("/api/admin/member-groups", {
      method: "PUT",
      body: JSON.stringify(value),
    }),
  saveOrganization: (value: Organization) =>
    request<Organization>("/api/admin/organization", {
      method: "PUT",
      body: JSON.stringify(value),
    }),
  submit: (page: Page, message: string, publish_at?: number, unpublish_at?: number) =>
    request<Review>(`${pageUrl(page.id)}/submit`, {
      method: "POST",
      body: JSON.stringify({ revision: page.revision, message, publish_at, unpublish_at }),
    }),
  submission: (id: string) => request<Review>(`/api/admin/reviews/${encodeURIComponent(id)}`),
  review: (review: ReviewSummary, approve: boolean, feedback: string) =>
    request<Review>(`/api/admin/reviews/${encodeURIComponent(review.id)}`, {
      method: "POST",
      body: JSON.stringify({
        revision: review.content.page.revision,
        submission_id: review.submission_id,
        approve,
        feedback,
      }),
    }),
  history: (id: string) => request<HistoryEntry[]>(`${pageUrl(id)}/history`),
  version: (id: string, entry: number) => request<Version>(`${pageUrl(id)}/history/${entry}`),
  content: (slug: string) => request<Content>(`/api/content?slug=${encodeURIComponent(slug)}`),
  createPage: (value: Pick<Page, "title" | "slug" | "template_id" | "fields">) =>
    request<Page>("/api/admin/pages", {
      method: "POST",
      body: JSON.stringify(value),
    }),
  /** With `descendants`, also copies the pages below it. Returns the copy of the page itself. */
  duplicatePage: (id: string, value: Pick<Page, "title" | "slug"> & { descendants: boolean }) =>
    request<Page>(`${pageUrl(id)}/duplicate`, {
      method: "POST",
      body: JSON.stringify(value),
    }),
  savePage: (page: Page) =>
    request<Page>(pageUrl(page.id), {
      method: "PUT",
      // The server keeps who sees a component when that is missing, so everyone is null.
      body: JSON.stringify({
        ...page,
        components: page.components.map((c) => ({ ...c, shown_to: c.shown_to ?? null })),
      }),
    }),
  planMove: (id: string, to: string) =>
    request<MovePlan>(`${pageUrl(id)}/move?to=${encodeURIComponent(to)}`),
  /** Carries out `plan`, unless a page was added, moved or deleted there since. With `live`, visitors see it at once. */
  movePage: (id: string, plan: MovePlan, live: boolean) =>
    request<Page>(`${pageUrl(id)}/move`, {
      method: "POST",
      body: JSON.stringify({
        to: plan.to,
        pages: plan.pages.map(({ id, from }) => ({ id, from })),
        live,
      }),
    }),
  publish: (page: Page, unpublish_at?: number) =>
    request<Page>(`${pageUrl(page.id)}/publish`, {
      method: "POST",
      body: JSON.stringify({ revision: page.revision, unpublish_at }),
    }),
  unpublish: (id: string) => request<Page>(`${pageUrl(id)}/unpublish`, { method: "POST" }),
  unpublishComponent: (page: Page, componentId: string) =>
    request<Page>(`${pageUrl(page.id)}/components/${encodeURIComponent(componentId)}/unpublish`, {
      method: "POST",
      body: JSON.stringify({ revision: page.revision }),
    }),
  /**
   * The draft in the connected app, as a visitor gets it, or as the site says when there is none.
   * With `edit`, it has every version and drafts of shared items. Never share that one.
   */
  preview: (id: string, as?: Visitor | "edit") =>
    request<PreviewLink>(
      `${pageUrl(id)}/preview${as === "edit" ? "?edit=true" : previewQuery(as)}`,
      { method: "POST" },
    ),
  /** Changes all of `pages` or none. An error names every page that stood in the way. */
  batch: (action: BatchAction, pages: Pick<Page, "id" | "revision">[]) =>
    request<string[]>("/api/admin/batch", {
      method: "POST",
      body: JSON.stringify({
        ...action,
        pages: pages.map(({ id, revision }) => ({ id, revision })),
      }),
    }),
  /** What readers see now. */
  livePage: (id: string) => request<Content>(`${pageUrl(id)}/live`),
  liveItem: (id: string) => request<ItemContent>(`${itemUrl(id)}/live`),
  /** What readers see now, in the connected app. */
  previewLive: (id: string, visitor?: Visitor) =>
    request<PreviewLink>(`${pageUrl(id)}/preview${previewQuery(visitor, { live: "true" })}`, {
      method: "POST",
    }),
  /** One publication from the page's history, in the connected app. */
  previewVersion: (id: string, entry: number) =>
    request<PreviewLink>(`${pageUrl(id)}/history/${entry}/preview`, {
      method: "POST",
    }),
  /** Exactly the submitted version, in the connected app. */
  previewReview: (review: Review, visitor?: Visitor) =>
    request<PreviewLink>(
      `/api/admin/reviews/${encodeURIComponent(review.id)}/preview${previewQuery(visitor)}`,
      { method: "POST", body: JSON.stringify({ submission_id: review.submission_id }) },
    ),
  /** A live page with the submitted version of a shared item on it, in the connected app. */
  previewItemReview: (review: ItemReview, page_id: string, visitor?: Visitor) =>
    request<PreviewLink>(`${itemUrl(review.id)}/review/preview${previewQuery(visitor)}`, {
      method: "POST",
      body: JSON.stringify({ submission_id: review.submission_id, page_id }),
    }),
  /** Has the CMS open the app's preview itself, to find out why it does not show. */
  checkPreview: (id: string) =>
    request<PreviewCheck>(`${pageUrl(id)}/preview/check`, {
      method: "POST",
    }),
  createItem: (value: NewItem) =>
    request<Item>("/api/admin/items", { method: "POST", body: JSON.stringify(value) }),
  saveItem: (item: Item) =>
    request<Item>(itemUrl(item.id), { method: "PUT", body: JSON.stringify(item) }),
  deleteItem: (id: string) => request<void>(itemUrl(id), { method: "DELETE" }),
  publishItem: (item: Item) =>
    request<Item>(`${itemUrl(item.id)}/publish`, {
      method: "POST",
      body: JSON.stringify({ revision: item.revision }),
    }),
  unpublishItem: (id: string) => request<Item>(`${itemUrl(id)}/unpublish`, { method: "POST" }),
  submitItem: (item: Item, message: string) =>
    request<ItemReview>(`${itemUrl(item.id)}/submit`, {
      method: "POST",
      body: JSON.stringify({ revision: item.revision, message }),
    }),
  reviewItem: (review: ItemReview, approve: boolean, feedback: string) =>
    request<ItemReview>(`${itemUrl(review.id)}/review`, {
      method: "POST",
      body: JSON.stringify({
        revision: review.content.item.revision,
        submission_id: review.submission_id,
        approve,
        feedback,
      }),
    }),
  itemUses: (id: string) => request<ItemUses>(`${itemUrl(id)}/uses`),
  itemHistory: (id: string) => request<HistoryEvent[]>(`${itemUrl(id)}/history`),
  itemVersion: (id: string, entry: number) =>
    request<ItemVersion>(`${itemUrl(id)}/history/${entry}`),
  createItemType: (value: Omit<ItemType, "id">) =>
    request<ItemType>("/api/admin/item-types", { method: "POST", body: JSON.stringify(value) }),
  updateItemType: (value: ItemType, revision: string) =>
    request<ItemType>(`/api/admin/item-types/${encodeURIComponent(value.id)}`, {
      method: "PUT",
      headers: { "If-Match": revision },
      body: JSON.stringify(value),
    }),
  deleteItemType: (id: string) =>
    request<void>(`/api/admin/item-types/${encodeURIComponent(id)}`, { method: "DELETE" }),
  webhooks: () => request<WebhookLog>("/api/admin/webhooks"),
  pageDelivery: (id: string) => request<PageDelivery>(`${pageUrl(id)}/delivery`),
  agents: () => request<Agents>("/api/admin/agents"),
  createAgentToken: (value: { name: string; write: boolean; days: number }) =>
    request<{ id: string; token: string; expires_at: number }>("/api/admin/agents", {
      method: "POST",
      body: JSON.stringify(value),
    }),
  removeAgent: (id: string) =>
    request<void>(`/api/admin/agents/${encodeURIComponent(id)}`, { method: "DELETE" }),
  agentClient: (client_id: string, redirect_uri: string) =>
    request<AgentClient>(
      `/api/admin/agents/client?${new URLSearchParams({ client_id, redirect_uri })}`,
    ),
  /** `query` is what the app sent to the approval page. */
  approveAgent: (query: Record<string, string>, write: boolean) =>
    request<{ redirect_url: string }>("/api/admin/agents/approve", {
      method: "POST",
      body: JSON.stringify({ ...query, approve: true, write }),
    }),
  schedule: (page: Page, publish_at: number, unpublish_at?: number) =>
    request<Schedule>(`${pageUrl(page.id)}/schedule`, {
      method: "PUT",
      body: JSON.stringify({ revision: page.revision, publish_at, unpublish_at }),
    }),
  cancelSchedule: (id: string) => request<void>(`${pageUrl(id)}/schedule`, { method: "DELETE" }),
  setExpiry: (id: string, unpublish_at: number) =>
    request<Expiry>(`${pageUrl(id)}/expiry`, {
      method: "PUT",
      body: JSON.stringify({ unpublish_at }),
    }),
  removeExpiry: (id: string) => request<void>(`${pageUrl(id)}/expiry`, { method: "DELETE" }),
  deletePage: (id: string) => request<void>(pageUrl(id), { method: "DELETE" }),
  trash: () => request<Trash>("/api/admin/trash"),
  checkPageRestore: (id: string, slug: string, descendants: boolean) =>
    request<PageRestore>(
      `${trashUrl("pages", id)}?${new URLSearchParams({ slug, descendants: String(descendants) })}`,
    ),
  /** `left_out` is what the check said and the person saw. The server refuses if it has changed. */
  restorePage: (id: string, slug: string, descendants: boolean, left_out: string[]) =>
    request<PageRestore>(`${trashUrl("pages", id)}/restore`, {
      method: "POST",
      body: JSON.stringify({ slug, descendants, left_out }),
    }),
  purgePage: (id: string) => request<void>(trashUrl("pages", id), { method: "DELETE" }),
  checkItemRestore: (id: string) =>
    request<{ item: Item; left_out: string[] }>(trashUrl("items", id)),
  restoreItem: (id: string) =>
    request<{ item: Item; left_out: string[] }>(`${trashUrl("items", id)}/restore`, {
      method: "POST",
    }),
  purgeItem: (id: string) => request<void>(trashUrl("items", id), { method: "DELETE" }),
  createTemplate: (value: Omit<Template, "id">) =>
    request<Template>("/api/admin/templates", {
      method: "POST",
      body: JSON.stringify(value),
    }),
  updateTemplate: (value: Template, revision: string) =>
    request<Template>(`/api/admin/templates/${encodeURIComponent(value.id)}`, {
      method: "PUT",
      headers: { "If-Match": revision },
      body: JSON.stringify(value),
    }),
  deleteTemplate: (id: string) =>
    request<void>(`/api/admin/templates/${encodeURIComponent(id)}`, { method: "DELETE" }),
  deleteComponentType: (id: string) =>
    request<void>(`/api/admin/component-types/${encodeURIComponent(id)}`, { method: "DELETE" }),
  createComponentType: (value: Omit<ComponentType, "id">) =>
    request<ComponentType>("/api/admin/component-types", {
      method: "POST",
      body: JSON.stringify(value),
    }),
  exportPackage: async (path: string) => {
    const response = await send(`/api/admin/package?path=${encodeURIComponent(path)}`);
    const disposition = response.headers.get("Content-Disposition") ?? "";
    const filename = /filename="([^"]+)"/.exec(disposition)?.[1] ?? "baddiecore-package.zip";
    return { blob: await response.blob(), filename };
  },
  installPackage: (file: Blob) =>
    request<PackageResult>("/api/admin/package", {
      method: "POST",
      headers: { "Content-Type": "application/zip" },
      body: file,
    }),
  /** The server checks the bytes; the browser's Content-Type is not trusted. */
  uploadMedia: (file: File, folder: string) =>
    request<Media>(`/api/admin/media?${new URLSearchParams({ filename: file.name, folder })}`, {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream" },
      body: file,
    }),
  /** `kept` names the files that the member may not move. */
  moveMedia: (media: MediaId[], folder: string) =>
    request<{ moved: MediaId[]; kept: MediaId[] }>("/api/admin/media/move", {
      method: "POST",
      body: JSON.stringify({ media, folder }),
    }),
  updateMedia: (id: MediaId, edit: { alt: string } | { audience: Audience }) =>
    request<Media>(`/api/admin/media/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(edit),
    }),
  deleteMedia: (id: MediaId) =>
    request<void>(`/api/admin/media/${encodeURIComponent(id)}`, { method: "DELETE" }),
  updateComponentType: (value: ComponentType, revision: string) =>
    request<ComponentType>(`/api/admin/component-types/${encodeURIComponent(value.id)}`, {
      method: "PUT",
      headers: { "If-Match": revision },
      body: JSON.stringify(value),
    }),
};
