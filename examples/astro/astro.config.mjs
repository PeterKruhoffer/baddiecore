import node from "@astrojs/node";
import { fetchPages } from "@baddiecore/kit/server";
import { defineConfig } from "astro/config";
import { existsSync } from "node:fs";

// Astro itself does not put .env in process.env.
if (existsSync(".env")) process.loadEnvFile();

// Each build writes the published pages as files, so visitors never wait for the CMS. A publish
// shows after the next build: point BADDIE_WEBHOOK_URL on the CMS at your host's deploy hook.
// See docs/headless.md#show-a-publish-on-your-site for the other way.
const pages = await fetchPages({
  cmsUrl: process.env.CMS_URL,
  key: process.env.BADDIE_CONTENT_API_KEY,
});

export default defineConfig({
  // Only the preview route runs on a server; it sets `prerender = false`.
  adapter: node({ mode: "standalone" }),
  // Addresses have no closing slash, as in the CMS.
  trailingSlash: "never",
  // Route aliases.
  redirects: Object.fromEntries(
    pages.flatMap(({ slug, aliases = [] }) => aliases.map((alias) => [alias, slug])),
  ),
});
