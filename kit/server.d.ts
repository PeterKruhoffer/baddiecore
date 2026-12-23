/** JSON as the CMS sends it. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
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
  Fields extends object = { [name: string]: Json },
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
  [field: string]: Json;
}
/** A shared item as readers see it, or its draft in the editor. */
export interface SharedItem {
  id: string;
  type_id: string;
  name: string;
  fields: { [name: string]: Json };
  media: Media[];
  /** Set in the editor when this draft differs from what is live. */
  unpublished?: boolean;
}
export interface Content {
  page: { id: string; title: string; slug: string; components: Component[]; [field: string]: Json | Component[] };
  template: { id: string; regions: { name: string }[]; [field: string]: Json | { name: string }[] };
  component_types: {
    id: string;
    regions?: { name: string; allowed_component_types: string[]; max_components: number }[];
    [field: string]: Json | undefined;
  }[];
  media: Media[];
  links: { id: string; slug: string; title: string }[];
  /** Every shared item the page reaches. */
  items: SharedItem[];
}
export function fetchPreview(options: {
  cmsUrl: string;
  key: string;
  token: string;
}): Promise<Content | null>;
export function previewHeaders(cmsUrl: string): Record<string, string>;
