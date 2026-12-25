/** JSON as the CMS sends it. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
/** Field values by name, when you have not named the fields yourself. */
export type AnyFields = { [name: string]: Json };
declare const regionNames: unique symbol;
/** Carries the names of a component's regions in its type. Nothing exists at run time. */
export interface RegionNames<Names extends string> {
  readonly [regionNames]?: Names;
}
/**
 * A component on a page; see Content in CONTRACT.md for every field. Name your
 * component's fields to have them checked, as in `Component<{title: string}, "hero">`,
 * and its regions, as in `Component<{title: string}, "tabs", "panels">`.
 */
export interface Component<
  Fields extends object = AnyFields,
  TypeId extends string = string,
  Regions extends string = string,
> extends RegionNames<Regions> {
  id: string;
  type_id: TypeId;
  region: string;
  /** The ID of the component this one is inside, if any. `region` is then one of its regions. */
  parent?: string;
  fields: Fields;
}
/** An image or PDF from the media library. */
export interface Media {
  id: string;
  filename: string;
  /** What the file is, such as `image/png` or `application/pdf`. */
  content_type: string;
  /** In bytes. */
  size: number;
  /** Describes an image. Empty for a PDF. */
  alt: string;
  /** In pixels. Missing for a PDF, and for an image published before the CMS measured it. */
  width?: number;
  height?: number;
  [field: string]: Json | undefined;
}
/** A field's definition, as an administrator made it. */
export interface Field {
  name: string;
  label: string;
  kind: string;
  required: boolean;
  richtext?: { features: string[]; icons: { id: string; label: string; src: string }[] };
  options?: { value: string; label: string }[];
  /** The fields of each entry in a group field. */
  fields?: Field[];
  item_types?: string[];
  /** How large a media field's image is shown, in CSS pixels. A height cuts it to that shape. */
  display_size?: { width: number; height?: number };
}
/** A shared item as readers see it, or its draft in the editor. */
export interface SharedItem<Fields extends object = AnyFields> {
  id: string;
  type_id: string;
  name: string;
  fields: Fields;
  revision: number;
  definitions: Field[];
  media: Media[];
  /** Set in the editor when this draft differs from what is live. */
  unpublished?: boolean;
}
/** What a page field leads to: the current address and title of a live page. */
export interface PageLink {
  id: string;
  slug: string;
  title: string;
}
/** A live page without its components. */
export interface PageSummary<PageFields extends object = AnyFields> extends PageLink {
  /** Other paths that redirect to `slug`. Left out when there are none. */
  aliases?: string[];
  template_id: string;
  revision: number;
  /** The page fields, by name. An empty field may be missing. */
  fields: PageFields;
}
/** A page with everything it shows. Name its page fields to have them checked. */
export interface Content<PageFields extends object = AnyFields> {
  page: PageSummary<PageFields> & {
    aliases: string[];
    components: Component[];
    /** Read these with `seo` from `@baddiecore/kit/fields`. */
    seo: { title: string; description: string; image: string | null };
    published_revision: number | null;
  };
  template: {
    id: string;
    name: string;
    regions: { name: string; allowed_component_types: string[]; max_components: number }[];
    fields?: Field[];
  };
  component_types: {
    id: string;
    name: string;
    fields: Field[];
    regions?: { name: string; allowed_component_types: string[]; max_components: number }[];
  }[];
  media: Media[];
  /** The live pages that page fields name. */
  links: PageLink[];
  /** Every shared item the page reaches. */
  items: SharedItem[];
}

/** How to reach the CMS. */
export interface Cms {
  /** The CMS address, such as `https://cms.example`. */
  cmsUrl: string;
  /** `BADDIE_CONTENT_API_KEY` */
  key: string;
  /**
   * More options for `fetch`, such as Next.js's `{next: {tags: ["cms"]}}`. A request gives up
   * after 15 seconds unless you pass a `signal` of your own.
   */
  init?: RequestInit;
}
type Value = string | number | boolean;
type Range = { gt?: Value; gte?: Value; lt?: Value; lte?: Value };
export interface QueryOptions {
  /**
   * Field values to keep, by field name: a value, a list of accepted values, or a range such
   * as `{gte: "2026-01-01"}`. `undefined` and an empty list leave the field out of the filter.
   */
  where?: { [field: string]: Value | readonly Value[] | Range | undefined };
  /** The fields to return. Leave it out for all of them. */
  fields?: readonly string[];
  /** 1 to 100. The CMS returns 20 when you leave it out. */
  limit?: number;
  offset?: number;
}
type Sorted<Key extends string> = Key | `-${Key}`;
export interface PageQuery extends QueryOptions {
  /** Keeps the pages directly under this path. */
  parent?: string;
  /** Keeps the pages at any depth under this path. */
  under?: string;
  template?: string | readonly string[];
  /** Put `-` first for descending. By path when you leave it out. */
  sort?: PageSort | readonly PageSort[];
}
export type PageSort = Sorted<"title" | "slug" | `field.${string}`>;
export interface ItemQuery extends QueryOptions {
  type?: string | readonly string[];
  /** Put `-` first for descending. By ID when you leave it out. */
  sort?: ItemSort | readonly ItemSort[];
  /** The preview route's token. Editors then see drafts. */
  token?: string;
}
export type ItemSort = Sorted<"name" | `field.${string}`>;
interface Paged {
  /** How many matches there are in all. */
  total: number;
  offset: number;
  limit: number;
}
export interface PageList<PageFields extends object = AnyFields> extends Paged {
  pages: PageSummary<PageFields>[];
  /** The images and PDFs that the returned fields name. */
  media: Media[];
  links: PageLink[];
  items: SharedItem[];
}
/** What the returned items lead to. */
interface Reached {
  /** The live items they name, also through other items. */
  related: SharedItem[];
  links: PageLink[];
}
export interface ItemList<Fields extends object = AnyFields> extends Paged, Reached {
  items: SharedItem<Fields>[];
}
export interface ItemContent<Fields extends object = AnyFields> extends Reached {
  item: SharedItem<Fields>;
}

/**
 * The live page at `slug`, or null when there is none. `slug` can be a route alias. The
 * page's own `slug` then differs, and your app redirects there.
 */
export function fetchPage<PageFields extends object = AnyFields>(
  options: Cms & { slug: string },
): Promise<Content<PageFields> | null>;
/** Every live page without its components, by path: for static routes and a sitemap. */
export function fetchPages<PageFields extends object = AnyFields>(
  options: Cms,
): Promise<PageSummary<PageFields>[]>;
/** Live pages filtered, sorted and paged by path, template and page fields: for menus and lists. */
export function queryPages<PageFields extends object = AnyFields>(
  options: Cms & PageQuery,
): Promise<PageList<PageFields>>;
/**
 * One shared item, or null when it is not live: for content outside pages, such as a footer.
 * Pass the preview route's `token`, and editors see its draft.
 */
export function fetchItem<Fields extends object = AnyFields>(
  options: Cms & { id: string; token?: string },
): Promise<ItemContent<Fields> | null>;
/** Live shared items filtered, sorted and paged by type and fields. */
export function queryItems<Fields extends object = AnyFields>(
  options: Cms & ItemQuery,
): Promise<ItemList<Fields>>;
/** The draft a preview token names, or null when the token is invalid or expired. */
export function fetchPreview<PageFields extends object = AnyFields>(options: {
  cmsUrl: string;
  key: string;
  token: string;
}): Promise<Content<PageFields> | null>;
/** Headers that keep a draft out of caches and let only the CMS frame it. */
export function previewHeaders(cmsUrl: string): Record<string, string>;
/** The XML of a sitemap. `siteUrl` is your site's address, such as `https://example.com`. */
export function sitemap(pages: readonly { slug: string }[], siteUrl: string): string;
