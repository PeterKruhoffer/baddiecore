// Reads content from the CMS on your app's server. Uses only web-standard fetch, URL
// and headers, so it runs in Node, edge runtimes, Deno and Bun. Never import this module
// into browser code: it handles the content key.

import { base } from "./rich-text.js";

/** The CMS's answer. Throws unless it succeeded or has one of the `missing` statuses. */
async function request({ cmsUrl, key, init }, path, params, missing = []) {
  if (!cmsUrl || !key) throw new Error("Baddiecore: cmsUrl and key are required");
  const response = await fetch(`${base(cmsUrl)}/api/headless/${path}?${params}`, {
    signal: AbortSignal.timeout(15_000),
    ...init,
    headers: { ...init?.headers, Authorization: `Bearer ${key}` },
  });
  if (response.ok || missing.includes(response.status)) return response;
  // Without the parameters, because one of them can be a preview token.
  const reason = await response.text().catch(() => "");
  throw new Error(`Baddiecore answered ${response.status} for ${path}: ${reason.slice(0, 300)}`);
}

/** The JSON at `path`, or null for a `missing` status. */
async function read(cms, path, params, missing) {
  const response = await request(cms, path, params, missing);
  if (response.ok) return response.json();
  await response.body?.cancel();
  return null;
}

/** A listing's options as the query parameters that CONTRACT.md describes. */
function query({ where = {}, sort, fields, ...rest }) {
  const params = new URLSearchParams();
  const add = (name, values) => {
    for (const value of [values].flat()) if (value !== undefined) params.append(name, value);
  };
  for (const [name, value] of Object.entries(rest)) add(name, value);
  for (const [name, value] of Object.entries(where)) {
    if (value === null || typeof value !== "object" || Array.isArray(value))
      add(`field.${name}`, value ?? undefined);
    else for (const [op, bound] of Object.entries(value)) add(`field.${name}.${op}`, bound);
  }
  if (sort !== undefined) params.set("sort", [sort].flat().join(","));
  if (fields !== undefined) params.set("fields", fields.join(","));
  return params;
}

/** The live page at `slug`, or null. For a route alias, the page's own `slug` differs. */
export async function fetchPage({ cmsUrl, key, init, slug }) {
  const cms = { cmsUrl, key, init };
  let path = slug;
  // More than two reads, because the page can move again between them.
  for (let reads = 0; reads < 4; reads++) {
    const params = new URLSearchParams({ slug: path });
    // 400 is an address that no page can have, such as /favicon.ico.
    const response = await request(cms, "content", params, [400, 404]);
    if (response.ok) return response.json();
    const { moved_to } = await response.json();
    if (!moved_to) return null;
    path = moved_to;
  }
  throw new Error(`Baddiecore: the page at ${slug} kept moving while it was read`);
}

/** Every live page without its components, by path. */
export function fetchPages({ cmsUrl, key, init }) {
  return read({ cmsUrl, key, init }, "pages", "");
}

/** Live pages filtered, sorted and paged by path, template and page fields. */
export function queryPages({ cmsUrl, key, init, ...options }) {
  return read({ cmsUrl, key, init }, "query", query(options));
}

/** One live shared item, or null. */
export function fetchItem({ cmsUrl, key, init, id, token }) {
  return read({ cmsUrl, key, init }, `items/${encodeURIComponent(id)}`, query({ token }), [404]);
}

/** Live shared items filtered, sorted and paged by type and fields. */
export function queryItems({ cmsUrl, key, init, ...options }) {
  return read({ cmsUrl, key, init }, "items", query(options));
}

/** The draft a preview token names, or null when the token is invalid or expired. */
export function fetchPreview({ cmsUrl, key, token }) {
  const params = new URLSearchParams({ token });
  return read({ cmsUrl, key, init: { cache: "no-store" } }, "preview", params, [403, 404]);
}

/**
 * Headers for a preview response: keep the draft out of caches, and let only
 * the CMS frame the page.
 */
export function previewHeaders(cmsUrl) {
  return {
    "Cache-Control": "private, no-store",
    "Content-Security-Policy": `frame-ancestors ${new URL(cmsUrl).origin}`,
  };
}

/** A sitemap of `pages`, from `fetchPages`. */
export function sitemap(pages, siteUrl) {
  const urls = pages.map(({ slug }) => `<url><loc>${base(siteUrl)}${slug}</loc></url>`);
  return `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${urls.join("")}</urlset>`;
}
