import type { Block, Media } from "./server";

/** A block, or one item of a group field from `items`. */
export interface FieldSource<Fields extends object = Block["fields"]> {
  fields: Fields;
  path?: string;
}
/**
 * The names of the fields that hold a `Value`. With `Block<{title: string}>`, a
 * misspelled field is a type error. A plain `Block` accepts any name.
 */
type NameOf<Fields, Value> = string extends keyof Fields
  ? string
  : {
      [Name in keyof Fields]-?: NonNullable<Fields[Name]> extends Value ? Name : never;
    }[keyof Fields] &
      string;
export type TextField<Fields> = NameOf<Fields, string>;
export type GroupField<Fields> = NameOf<Fields, readonly object[]>;
type Item<Fields, Name> = string extends keyof Fields
  ? Block["fields"]
  : Name extends keyof Fields
    ? NonNullable<Fields[Name]> extends readonly (infer Value extends object)[]
      ? Value
      : never
    : never;

/** Spread these on the element that shows the field. */
export interface FieldAttributes {
  "data-baddie-field": string;
  hidden?: true;
}
export interface RichTextOptions {
  /** The field's site icons, when it has any. */
  icons?: { id: string; label: string; src: string }[];
}
export interface ImageOptions {
  /** `content.media` */
  media: Pick<Media, "id" | "alt">[];
  /** The CMS address images load from. */
  cmsUrl: string;
}

/** Attributes for a block's root element. */
export function blockAttributes(block: { id: string }): { "data-baddie-block": string };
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
/** A media field. `src` is undefined while no image is chosen. */
export function image<Fields extends object>(
  source: FieldSource<Fields>,
  field: TextField<Fields>,
  options: ImageOptions,
): { src: string | undefined; alt: string; attributes: FieldAttributes };
/** The items of a group field. Pass each one to the functions above as you would a block. */
export function items<Fields extends object, Name extends GroupField<Fields>>(
  block: FieldSource<Fields>,
  field: Name,
): (FieldSource<Item<Fields, Name>> & { path: string })[];
