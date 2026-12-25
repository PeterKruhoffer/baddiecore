import type { Component, Content, Field, Media, PageLink, RegionNames, SharedItem } from "./server.js";

/** What a field is read from: a component, a group entry, a shared item or the page itself. */
export interface FieldSource<Fields extends object = Component["fields"]> {
  fields: Fields;
  path?: string;
  /** Set when the fields belong to the page itself. */
  page?: true;
  /** The definitions of `fields`. An image reads its display size from them. */
  definitions?: Field[];
}
/**
 * The names of the fields that hold a `Value`. With `Component<{title: string}>`, a
 * misspelled field is a type error. A plain `Component` accepts any name.
 */
type NameOf<Fields, Value> = string extends keyof Fields
  ? string
  : {
      [Name in keyof Fields]-?: NonNullable<Fields[Name]> extends Value ? Name : never;
    }[keyof Fields] &
      string;
export type TextField<Fields> = NameOf<Fields, string>;
export type GroupField<Fields> = NameOf<Fields, readonly object[]>;
type Entry<Fields, Name> = string extends keyof Fields
  ? Component["fields"]
  : Name extends keyof Fields
    ? NonNullable<Fields[Name]> extends readonly (infer Value extends object)[]
      ? Value
      : never
    : never;

/** Spread these on the element that shows the field. */
export interface FieldAttributes {
  "data-baddie-field": string;
  "data-baddie-page"?: "";
  hidden?: true;
}
export interface RichTextOptions {
  /** The field's site icons, when it has any. */
  icons?: { id: string; label: string; src: string }[];
  /** The CMS address that links to PDFs and images in the media library load from. */
  cmsUrl?: string;
}
export interface ImageOptions {
  /** `content.media` */
  media: (Pick<Media, "id" | "alt"> & Partial<Pick<Media, "content_type" | "width" | "height">>)[];
  /** The CMS address images load from. */
  cmsUrl: string;
}
/** What your own code says about an `<img>`. It wins over the field's display size. */
export interface OwnImageSize {
  width?: number | string | null;
  height?: number | string | null;
  loading?: string | null;
}
/** Attributes of an `<img>` that loads a WebP copy that suits the screen. */
export interface ImgAttributes {
  src: string;
  srcSet?: string;
  sizes?: string;
  width?: number | string;
  height?: number | string;
  /** Set when the field's display size cuts the image to a shape. */
  style?: { aspectRatio: string; objectFit: "cover" };
}

export interface FileOptions {
  /** `content.media` */
  media: Pick<Media, "id" | "filename" | "content_type" | "size">[];
  /** The CMS address PDFs download from. */
  cmsUrl: string;
}

/** Attributes for a component's root element. */
export function componentAttributes(component: { id: string }): { "data-baddie-component": string };
/**
 * The components in one region, in order: a region of the page, or with `parent`, of that
 * component. Spread `attributes` on the element that holds them and nothing else, and render
 * it even while it is empty, so editors can put something in it. Name a component's regions,
 * as in `Component<{title: string}, "tabs", "panels">`, to have them checked.
 */
export function region<Names extends string = string>(
  content: Pick<Content, "page">,
  name: NoInfer<Names>,
  parent?: { id: string } & RegionNames<Names>,
): { components: Component[]; attributes: { "data-baddie-region": string } };
/** A text or textarea field. */
export function text<Fields extends object>(
  source: FieldSource<Fields>,
  field: TextField<Fields>,
): { value: string; attributes: FieldAttributes };
/** A rich-text field as HTML, with all text escaped. */
export function richText<Fields extends object>(
  source: FieldSource<Fields>,
  field: TextField<Fields>,
  options?: RichTextOptions,
): { html: string; attributes: FieldAttributes };
/**
 * A media field. `src` is undefined while no image is chosen. It leads to the file as it was
 * uploaded, for a tool such as next/image that makes its own copies, and `width` and `height`
 * are that file's. `img` holds the attributes of an `<img>` that loads a smaller copy instead.
 */
export function image<Fields extends object>(
  source: FieldSource<Fields>,
  field: TextField<Fields>,
  options: ImageOptions & OwnImageSize,
): {
  src: string | undefined;
  alt: string;
  width: number | undefined;
  height: number | undefined;
  img: ImgAttributes | undefined;
  attributes: FieldAttributes;
};
/** A file field. `href` is undefined while no PDF is chosen. `size` is in bytes. */
export function file<Fields extends object>(
  source: FieldSource<Fields>,
  field: TextField<Fields>,
  options: FileOptions,
): { href: string | undefined; filename: string; size: number; attributes: FieldAttributes };
/**
 * Where a url or page field leads, or undefined while it is empty or its page is not live.
 * Editors change it in the component's settings, so it has no attributes.
 */
export function href<Fields extends object>(
  source: FieldSource<Fields>,
  field: TextField<Fields>,
  options: {
    /** `content.links` */
    links: readonly PageLink[];
    /** The CMS address PDFs download from. */
    cmsUrl: string;
  },
): string | undefined;

/**
 * The page's own fields, such as its summary and top picture, to pass to the functions here as
 * you would a component. The field `title` is the page title, unless the template has such a
 * field. Name the template's fields to have them checked, as in
 * `pageSource<{summary: string}>(content)`.
 */
export function pageSource<Fields extends object = Component["fields"]>(
  content: Pick<Content, "page">,
): FieldSource<Fields & { title: string }>;
/** The entries of a group field. Pass each one to the functions above as you would a component. */
export function groupEntries<Fields extends object, Name extends GroupField<Fields>>(
  source: FieldSource<Fields>,
  field: Name,
): (FieldSource<Entry<Fields, Name>> & { path: string })[];
/** Attributes for the element that shows a shared item. Fields inside it belong to the item. */
export function sharedItemAttributes(item: { id: string }): { "data-baddie-item": string };
/**
 * The live shared items that an item or items field names, in order. Pass `content.items`.
 * Use each one as you would a component; the field `name` is the item's name. Name the item
 * type's fields to have them checked, as in `sharedItems<{job_title: string}>(…)`.
 */
export function sharedItems<Fields extends object = Component["fields"]>(
  source: { fields: object },
  field: string,
  items: SharedItem[],
): (FieldSource<Fields & { name: string }> & { id: string; media: Media[] })[];
/**
 * What a page's `<head>` holds. `title` is the page's own unless editors wrote one for search
 * engines, and `description` is empty when they wrote none.
 */
export function seo(
  content: Pick<Content<object>, "page" | "media">,
  options: {
    /** The CMS address images load from. */
    cmsUrl: string;
    /** Your site's address, such as `https://example.com`. */
    siteUrl: string;
  },
): {
  title: string;
  description: string;
  canonical: string;
  image: { src: string; alt: string } | null;
};
