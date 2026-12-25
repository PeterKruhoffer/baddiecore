import { fetchPages } from "@baddiecore/kit/server";
import { cms, siteUrl } from "../lib/cms";

export const dynamic = "force-dynamic";

export default async function sitemap() {
  const pages = await fetchPages(cms);
  return pages.map(({ slug }) => ({ url: siteUrl.replace(/\/$/, "") + slug }));
}
