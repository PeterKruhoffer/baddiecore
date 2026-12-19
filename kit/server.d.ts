/** JSON as the CMS sends it. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
/** A block on a page; see Content in CONTRACT.md for every field. */
export interface Block {
  id: string;
  component_id: string;
  region: string;
  fields: { [name: string]: Json };
}
export interface Content {
  page: { id: string; title: string; slug: string; blocks: Block[]; [field: string]: Json | Block[] };
  template: { id: string; regions: { name: string }[]; [field: string]: Json | { name: string }[] };
  components: { id: string; [field: string]: Json }[];
  media: { id: string; filename: string; alt: string; [field: string]: Json }[];
  links: { id: string; slug: string; title: string }[];
}
export function fetchPreview(options: {
  cmsUrl: string;
  key: string;
  token: string;
}): Promise<Content | null>;
export function previewHeaders(cmsUrl: string): Record<string, string>;
