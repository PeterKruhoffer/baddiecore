// Server-side helpers for an app's preview route. They use only web-standard
// fetch, URL and headers, so they run in Node, edge runtimes, Deno and Bun.
// Never import this module into browser code: it handles the content key.

/**
 * Fetches the draft a preview token names, or null when the token is invalid or expired.
 * @param {{ cmsUrl: string, key: string, token: string }} options
 */
export async function fetchPreview({ cmsUrl, key, token }) {
  const url = new URL("/api/headless/preview", cmsUrl);
  url.searchParams.set("token", token);
  const response = await fetch(url, {
    headers: { Authorization: `Bearer ${key}` },
    cache: "no-store",
  });
  if (response.status === 403) return null;
  if (!response.ok) throw new Error(`Baddiecore preview returned ${response.status}`);
  return newNames(await response.json());
}

/** Content from a CMS that still says block and component, in today's names. */
function newNames({ components: component_types, ...content }) {
  const { blocks, ...page } = content.page;
  if (!blocks) return { component_types, ...content };
  const components = blocks.map(({ component_id: type_id, ...block }) => ({ ...block, type_id }));
  const regions = content.template.regions.map(({ allowed_components, ...region }) => ({
    ...region,
    allowed_component_types: allowed_components,
  }));
  return {
    ...content,
    page: { ...page, components },
    template: { ...content.template, regions },
    component_types,
  };
}

/**
 * Headers for a preview response: keep the draft out of caches, and let only
 * the CMS frame the page.
 * @param {string} cmsUrl
 */
export function previewHeaders(cmsUrl) {
  return {
    "Cache-Control": "private, no-store",
    "Content-Security-Policy": `frame-ancestors ${new URL(cmsUrl).origin}`,
  };
}
