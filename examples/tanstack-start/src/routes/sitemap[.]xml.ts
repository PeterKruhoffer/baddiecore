import { createFileRoute } from "@tanstack/react-router";
import { fetchPages, sitemap } from "@baddiecore/kit/server";
import { cms, siteUrl } from "../lib/cms.server";

export const Route = createFileRoute("/sitemap.xml")({
  server: {
    handlers: {
      GET: async () =>
        new Response(sitemap(await fetchPages(cms), siteUrl), {
          headers: { "Content-Type": "application/xml" },
        }),
    },
  },
});
