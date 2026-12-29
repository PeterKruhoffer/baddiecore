export type FieldKind =
  | "text"
  | "textarea"
  | "url"
  | "richtext"
  | "media"
  | "file"
  | "boolean"
  | "number"
  | "date"
  | "select"
  | "page"
  | "pages"
  | "group"
  | "item"
  | "items";
export interface SelectOption {
  value: string;
  label: string;
}
/**
 * A field value: a string for text-like kinds (including media, file, date, select and page IDs),
 * a boolean, a number, a group's entries, or the IDs of pages or shared items. Objects are reserved for per-language values.
 */
export type FieldValue = string | boolean | number | Fields[] | string[];
export type Fields = Record<string, FieldValue>;
/** A server-issued media ID. Only API responses produce one; a media or file field stores it as its value. */
export type MediaId = string & { readonly __brand: "MediaId" };
export interface Media {
  id: MediaId;
  folder?: string;
  filename: string;
  content_type: string;
  size: number;
  alt: string;
  uploaded_by: string;
  /** Unix seconds. */
  created_at: number;
  /** In pixels. Missing for a PDF, and for an image the server has not measured. */
  width?: number;
  height?: number;
  /** Who may open it. Missing means everyone, as for every image. */
  audience?: Audience;
}
export type RichTextFeature =
  | "bold"
  | "italic"
  | "underline"
  | "strike"
  | "heading"
  | "bullet_list"
  | "ordered_list"
  | "blockquote"
  | "link"
  | "table";
export interface RichTextIcon {
  id: string;
  label: string;
  src: string;
}
export interface RichTextConfig {
  features?: RichTextFeature[];
  icons?: RichTextIcon[];
}
export interface Field {
  name: string;
  label: string;
  kind: FieldKind;
  required: boolean;
  richtext?: RichTextConfig;
  /** Choices of a select field. */
  options?: SelectOption[];
  /** Fields of each entry in a group field. Groups cannot nest. */
  fields?: Field[];
  /** The types an item or items field accepts. */
  item_types?: string[];
  /** What a new page, component, shared item or entry starts with: on a date field, `today`. */
  default?: FieldValue;
  /** The templates of the pages offered for a page or pages field; none offers every page. */
  templates?: string[];
  /** How large a media field's image is shown, unless the site's own code says otherwise. */
  display_size?: DisplaySize;
}
/** In CSS pixels. A height cuts the image to that shape. */
export interface DisplaySize {
  width: number;
  height?: number;
}
/** A kind of shared item, such as a teacher or site footer. */
export interface ItemType {
  id: string;
  name: string;
  description: string;
  fields: Field[];
}
/** The draft of content that lives outside pages. Fields hold its ID. */
export interface Item {
  id: string;
  type_id: string;
  name: string;
  fields: Fields;
  revision: number;
  published_revision: number | null;
}
export type NewItem = Pick<Item, "type_id" | "name" | "fields">;
/** An item in a content response, as readers see it. */
export interface PublishedItem {
  id: string;
  type_id: string;
  name: string;
  fields: Fields;
  revision: number;
  definitions: Field[];
  media: Media[];
}
export interface ItemContent {
  item: Item;
  item_type: ItemType;
  media: Media[];
}
export type RendererName = "hero" | "text" | "callout" | "cards" | "external";
export interface ComponentType {
  id: string;
  name: string;
  description: string;
  renderer: RendererName;
  fields: Field[];
  /** Where other components can go inside one of this type. */
  regions?: Region[];
}
export interface Region {
  name: string;
  allowed_component_types: string[];
  max_components: number;
}
export interface Template {
  id: string;
  name: string;
  description: string;
  regions: Region[];
  /** Fields on the page itself, such as a teaser or date, that headless listings filter and sort by. */
  fields?: Field[];
  /** Whether the admin's page tree lists the pages below by date, newest first. */
  newest_first?: boolean;
}
export interface Component {
  id: string;
  type_id: string;
  region: string;
  /** The component whose region this is; missing for a region of the page's template. */
  parent?: string;
  fields: Fields;
  /** Kept in the draft but left out of every publication, with everything inside it. */
  hidden?: boolean;
  /** Who sees it. Missing means everyone who can read the page. */
  shown_to?: ShownTo;
  /** The component this is another version of. A visitor gets the first one shown to them. */
  version_of?: string;
}
/** Who may read a page once it is published. With groups, members of at least one of them. */
export type Audience = "public" | "members" | { groups: string[] };
/** Who sees a component. */
export type ShownTo = "guests" | "members" | { groups: string[] };
/** A group of members, such as students. The site that signs members in knows who is in one. */
export interface MemberGroup {
  id: string;
  name: string;
}
export interface MemberGroups {
  revision: number;
  groups: MemberGroup[];
}
export interface Page {
  id: string;
  title: string;
  slug: string;
  aliases: string[];
  template_id: string;
  components: Component[];
  /** Search and link-preview metadata. Empty title falls back to the page title. */
  seo: Seo;
  /** Values of the template's page fields. */
  fields: Fields;
  audience: Audience;
  revision: number;
  published_revision: number | null;
}
/** A page in the admin's overview, which leaves out what the page holds. */
export type PageSummary = Omit<Page, "components">;
/** Components that contain the words of a search, at most the first 100 of `total`. */
export interface FoundComponents {
  total: number;
  components: { page_id: string; component_id: string; component_type: string; snippet: string }[];
}
export interface Seo {
  title: string;
  description: string;
  image: MediaId | null;
}
export interface Edit {
  page_id: string;
  edited_at: number;
  /** Null for a push from Git, and for a save before this was recorded. */
  edited_by: string | null;
}
export interface Bootstrap {
  previously_published: string[];
  /** The pages whose live version is for members, whatever their drafts say. */
  live_for_members: string[];
  /** The groups of those that are live for certain groups only. */
  live_groups: Record<string, string[]>;
  /** The pages for everyone with components in the draft that only some visitors see. */
  personalized: string[];
  member_groups: MemberGroups;
  pages: PageSummary[];
  /** The latest save of each draft, latest first. */
  edits: Edit[];
  templates: Template[];
  component_types: ComponentType[];
  item_types: ItemType[];
  items: Item[];
  item_reviews: ItemReview[];
  /** Revisions by `templates/<id>`, `component-types/<id>` and `item-types/<id>`. */
  definition_revisions: Record<string, string>;
  access: Access;
  reviews: ReviewSummary[];
  schedules: Schedule[];
  /** When live pages unpublish by themselves, soonest first. */
  expiries: Expiry[];
  /** Newest first. */
  media: Media[];
  /** Whether BADDIE_PREVIEW_URL is set, so the editor frames the app as its canvas. */
  app_preview: boolean;
  /** Where readers see published pages: your frontend, or `/` for the built-in site. */
  site_url: string;
  /** Whether the member has a password here, which they can change under Account. */
  has_password: boolean;
}
export interface Schedule {
  page_id: string;
  revision: number;
  /** Unix seconds. */
  publish_at: number;
  /** The expiry it goes live with; null keeps the expiry the page has then. */
  unpublish_at: number | null;
  scheduled_by: string;
  error: string | null;
}
export interface Expiry {
  page_id: string;
  /** Unix seconds. */
  unpublish_at: number;
  set_by: string;
}
export interface Content {
  page: Page;
  template: Template;
  component_types: ComponentType[];
  /** Metadata of the media the page uses. */
  media: Media[];
  /** Published pages that page fields reference, with their current paths. */
  links: PageLink[];
  /** Live shared items the page reaches. */
  items: PublishedItem[];
}
export interface PageLink {
  id: string;
  slug: string;
  title: string;
  audience: Audience;
}
/** What moving a page would change. Nothing has moved yet. */
export interface MovePlan {
  from: string;
  to: string;
  /** The page and everything below it, by path. */
  pages: {
    id: string;
    title: string;
    revision: number;
    from: string;
    to: string;
    /** Where visitors find the page now, or null when it is not live. */
    live_path: string | null;
    /** Where a live move puts it, or null when it stays. */
    live_to: string | null;
    /** The draft has unpublished changes that a live move leaves there. */
    other_edits: boolean;
    scheduled: boolean;
    in_review: boolean;
  }[];
  /** The pages and shared items that point at the moved pages. */
  dependents: {
    kind: "page" | "item";
    id: string;
    name: string;
    path: string | null;
    /** A page field picks a moved page, so it follows the move. */
    picks_page: boolean;
    /** It holds a moved page's address as text. */
    names_path: boolean;
  }[];
  /** How many more are outside the member's paths. */
  hidden_dependents: number;
}
export type Role = "admin" | "reviewer" | "editor";
export interface Access {
  id: string;
  role: Role;
  paths: string[];
}
export interface Member extends Access {
  name: string;
  groups: string[];
}
export interface Group {
  id: string;
  name: string;
  paths: string[];
  /** The provider's group whose people belong to this one. Missing leaves it to administrators. */
  provider_group?: string;
}
/** A member who signs in through the provider. */
export interface SignedOn {
  id: string;
  /** When the provider last vouched for them (Unix seconds), or null after it refused. */
  confirmed_at: number | null;
}
export interface Organization {
  revision: number;
  members: Member[];
  groups: Group[];
  single_sign_on: SignedOn[];
}
export interface Review {
  id: string;
  submission_id: string;
  content: Content;
  submitted_by: string;
  /** What the submitter tells the reviewer. */
  message: string;
  status: "submitted" | "changes_requested" | "approved";
  feedback: string;
  reviewed_by: string | null;
  /** Requested publication time in Unix seconds. */
  publish_at?: number | null;
  /** Requested expiry in Unix seconds; none keeps the expiry the page has. */
  unpublish_at?: number | null;
}
/** A review in the admin's overview, which leaves out what was submitted. */
export type ReviewSummary = Omit<Review, "content"> & {
  content: { page: Pick<Page, "title" | "slug" | "seo" | "revision"> };
};
export interface ItemReview extends Omit<Review, "content" | "publish_at" | "unpublish_at"> {
  content: ItemContent;
}
/** The live pages that show an item, directly or through other items. */
export interface ItemUses {
  pages: PageLink[];
  /** How many more are outside the member's paths. */
  hidden: number;
  /** Pages that are not live with the item yet, but name it in their draft or schedule. */
  planned: { pages: (PageLink & { publish_at: number | null })[]; hidden: number };
}
/** One publication or review event of a page or item. */
export interface HistoryEvent {
  id: number;
  event:
    | "published"
    | "submitted"
    | "approved"
    | "changes_requested"
    | "unpublished"
    | "expiry_changed"
    | "deleted"
    | "restored";
  revision: number;
  by: string;
  /** Unix seconds. */
  at: number;
  /** How a publication went live, or "schedule" when a page unpublished at its expiry. */
  via: "publish" | "schedule" | "review" | "move" | null;
  /** What a submitter told the reviewer. */
  message: string;
  feedback: string;
  publish_at?: number | null;
  /** The expiry requested, approved, published with or changed to. */
  unpublish_at?: number | null;
}
export interface HistoryEntry extends HistoryEvent {
  page_id: string;
  title: string;
  slug: string;
}
interface Trashed {
  id: string;
  was_live: boolean;
  deleted_by: string;
  /** Unix seconds. */
  deleted_at: number;
}
export interface TrashedPage extends Trashed {
  title: string;
  slug: string;
  audience: Audience;
}
export interface TrashedItem extends Trashed {
  name: string;
  type_id: string;
}
export interface Trash {
  pages: TrashedPage[];
  items: TrashedItem[];
}
/** What restoring a page does: paths in `taken` stop it, and `left_out` cannot come back. */
export interface PageRestore {
  pages: Page[];
  taken: string[];
  left_out: string[];
}
export interface ItemVersion {
  entry: HistoryEvent;
  content: ItemContent;
}
/** A published version: its history entry and the snapshot that went live. */
export interface Version {
  entry: HistoryEntry;
  content: Content;
}
export interface PackageResult {
  created: string[];
  updated: string[];
  unchanged: string[];
  component_types_added: number;
  templates_added: number;
  item_types_added: number;
  items_created: number;
  items_updated: number;
}
/** A short-lived token that lets the consuming app read one page's draft. */
export interface PreviewLink {
  token: string;
  /** Unix seconds. */
  expires_at: number;
  /** The app's preview route with `token` and `slug`, when the server sets one. */
  url: string | null;
}
/** What the CMS server got when it opened the app's preview route itself. */
export interface PreviewCheck {
  /** Null when the site gave no answer. */
  status: number | null;
  /** Why there was no answer, such as `timed out`. */
  error: string | null;
  /** The other origin that the site redirects to. */
  redirect: string | null;
  x_frame_options: string | null;
  content_security_policy: string | null;
}
export interface WebhookDelivery {
  payload: {
    id: string;
    /** Unix seconds. */
    occurred_at: number;
    event:
      | "page.published"
      | "page.unpublished"
      | "component.unpublished"
      | "item.published"
      | "item.unpublished"
      | "review.submitted"
      | "review.approved"
      | "review.changes_requested";
    page_id?: string;
    item_id?: string;
    revision: number | null;
    slug: string | null;
    paths: string[];
    component_id?: string;
    /** What a review event says to people. */
    text?: string;
  };
  attempts: number;
  /** Unix seconds; null once delivered or failed for good. */
  next_attempt_at: number | null;
  delivered_at: number | null;
  error: string | null;
}
/** Whether the connected site has heard about a page's latest live change. */
export interface PageDelivery {
  /** Whether webhooks are on. Without them the CMS tells the site nothing. */
  enabled: boolean;
  delivery: WebhookDelivery | null;
}
/** What a tab of the admin can have open. */
export interface Opened {
  kind: "page" | "item";
  id: string;
}
export interface Person {
  id: string;
  name: string;
}
export interface StoredDraft {
  revision: number;
  /** Unix seconds. Both are null for shared items, whose saves are not recorded. */
  edited_at: number | null;
  edited_by: Person | null;
}
export interface Activity {
  /** The newest entry of each history, which changes when anyone submits, decides or publishes. */
  page_history: number | null;
  item_history: number | null;
  /** What other tabs have open, also this member's own. */
  open: (Opened & { by: Person })[];
  /** The stored draft of what the asking tab has open. */
  draft: StoredDraft | null;
}
/** An agent signed in to /mcp. It acts as one member. */
export interface Agent {
  id: string;
  member_id: string;
  name: string;
  /** Browser sign-in, or a personal token. */
  kind: "sign_in" | "token";
  write: boolean;
  /** Unix seconds, like the other times. */
  created_at: number;
  expires_at: number;
  last_used_at: number | null;
}
export interface Agents {
  /** The address to give an agent; null when BADDIE_MCP is off. */
  url: string | null;
  /** Newest first. Administrators see every member's. */
  agents: Agent[];
}
/** The app asking to sign in, for the approval page. */
export interface AgentClient {
  name: string;
  /** Whether the sign-in returns to an app on this computer. */
  local: boolean;
  host: string | null;
  /** The signed-in member the app would act as. */
  member: string;
}
export interface WebhookLog {
  /** Hears about live content. Null when it is off, like the next one. */
  url: string | null;
  /** Hears about reviews. */
  review_url: string | null;
  /** The latest 50, newest first. */
  deliveries: WebhookDelivery[];
}
