/** JSON as the CMS sends it. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
/**
 * A block on a page; see Content in CONTRACT.md for every field. Name your
 * component's fields to have them checked, as in `Block<{title: string}, "hero">`.
 */
export interface Block<
  Fields extends object = { [name: string]: Json },
  ComponentId extends string = string,
> {
  id: string;
  component_id: ComponentId;
  region: string;
  fields: Fields;
}
export interface Media {
  id: string;
  filename: string;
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
  page: { id: string; title: string; slug: string; blocks: Block[]; [field: string]: Json | Block[] };
  template: { id: string; regions: { name: string }[]; [field: string]: Json | { name: string }[] };
  components: { id: string; [field: string]: Json }[];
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
