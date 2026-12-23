/** JSON as the CMS sends it. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
/**
 * A component on a page; see Content in CONTRACT.md for every field. Name your
 * component's fields to have them checked, as in `Component<{title: string}, "hero">`.
 */
export interface Component<
  Fields extends object = { [name: string]: Json },
  TypeId extends string = string,
> {
  id: string;
  type_id: TypeId;
  region: string;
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
  component_types: { id: string; [field: string]: Json }[];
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
