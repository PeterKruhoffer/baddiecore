import { fetchPages, sitemap } from "@baddiecore/kit/server";
import { cms, siteUrl } from "../lib/cms";

export const GET = async () =>
  new Response(sitemap(await fetchPages(cms), siteUrl), {
    headers: { "Content-Type": "application/xml" },
  });
