export function richTextHtml(
  value: string | undefined,
  options?: {
    /** The field's site icons. */
    icons?: { id: string; label: string; src: string }[];
    /** The CMS address that links to PDFs and images in the media library load from. */
    cmsUrl?: string;
  },
): string;
