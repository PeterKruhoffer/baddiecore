// How this site reads the CMS. Import it in server code only, because it holds the content key.
import { queryPages, type Cms } from "@baddiecore/kit/server";

export const cms: Cms = { cmsUrl: process.env.CMS_URL!, key: process.env.BADDIE_CONTENT_API_KEY! };

/** The address visitors use, for canonical links and the sitemap. */
export const siteUrl = process.env.SITE_URL || "http://localhost:3001";

export type Menu = { slug: string; label: string }[];

/**
 * The pages directly under the front page. Give their template the page fields `nav_title`,
 * `nav_order` and `hide_in_nav`, and editors decide what the menu shows. All three are optional.
 */
export async function fetchMenu(): Promise<Menu> {
  const { pages } = await queryPages<{ nav_title?: string }>({
    ...cms,
    parent: "/",
    where: { hide_in_nav: false },
    sort: ["field.nav_order", "title"],
    fields: ["nav_title"],
    limit: 100,
  });
  return pages.map(({ slug, title, fields }) => ({ slug, label: fields.nav_title || title }));
}
