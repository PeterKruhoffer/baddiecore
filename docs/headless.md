# Headless integration

[Back to README](../README.md)

The CMS supports headless delivery alongside its built-in site. Your app needs the CMS's HTTPS URL and a server-side content API key. It gets published pages as JSON and renders them with its own components. Editors still author pages, place components in template regions, and publish or submit for review in `/admin`. Editors can preview drafts in your app before they go live, and webhooks tell your app when published content changes.

## Configure API keys

Set `BADDIE_CONTENT_API_KEY` on the CMS and the consuming app's server. To register custom component definitions remotely, also set a separate `BADDIE_COMPONENT_API_KEY` on the CMS and in your app's trusted setup or deployment process. Generate each key independently with `openssl rand -hex 32`. Never commit keys, put them in browser bundles, pass them in URLs, or print them in logs. Nonempty keys must contain at least 32 non-whitespace ASCII bytes; identical keys fail startup. Missing or empty values disable the corresponding capability. Rotate or revoke a key by changing or removing it and restarting the CMS. There is one installation-wide key per capability, not per-app access control.

Send keys in `Authorization: Bearer <key>`. Content keys cannot register definitions. Registration keys cannot read content, edit pages, publish, or manage membership. These routes do not use editor sessions, and return `Cache-Control: no-store`. Use server-side requests rather than credentialed cross-origin browser calls. HTTPS and proxy rate limits are still required.

## Fetch published content

```sh
# CMS_URL and keys come from server-side configuration.
curl --fail --silent --show-error "$CMS_URL/api/headless/pages" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
curl --fail --silent --show-error "$CMS_URL/api/headless/content?slug=%2Fabout" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

`GET /api/headless/pages` lists published `{id, title, slug, template_id, revision, fields}` records ordered by published path. Use it to discover routes or build navigation; `fields` holds the page fields described below, such as a nav title or sort order. `GET /api/headless/content?slug=/about` returns `{page, template, components, media, links}` from the published snapshot. The page contains ordered blocks with `id`, `component_id`, `region`, and `fields`. Render regions in `template.regions` order and preserve block order within each region. Resolve each block's definition through `component_id`. A `media` field holds a media ID, or is empty; find its `{id, filename, content_type, size, alt}` in `media` and load the image from the public `GET /media/{id}`, which needs no key and may be cached forever. A `page` field holds a page ID; find its current `{id, slug, title}` in `links`, which lists only targets that are published now, and render it as text when it is missing. `page.seo` holds `{title, description, image}` for your own `<head>`; an empty title means use `page.title`, and `image` is a media ID found in `media`. Unpublished paths return 404. Draft changes and definition updates stay invisible until publication. See [CONTRACT.md](../CONTRACT.md#headless-integration) for the API contract.

## List pages by their page fields

Templates can define page fields: fields on the page itself rather than in a block, such as a teaser, date, category, nav title, sort order or hide-in-navigation flag. Administrators add them under System → Templates, and editors fill them in under **Page fields** in the page editor. They use the same field kinds and value shapes as component fields, and appear as `page.fields` in Content.

`GET /api/headless/query` lists published pages filtered, sorted and paged by path, template and page fields, for article lists, teaser grids and menus:

```sh
curl --fail --silent --show-error --get "$CMS_URL/api/headless/query" \
  --data-urlencode "parent=/news" \
  --data-urlencode "field.category=jobs" \
  --data-urlencode "field.date.gte=2026-01-01" \
  --data-urlencode "sort=-field.date" \
  --data-urlencode "fields=teaser,date,image" \
  --data-urlencode "limit=10" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

```json
{
  "pages": [
    {"id": "…", "title": "New rules for remote work", "slug": "/news/remote-work",
     "template_id": "article", "revision": 4,
     "fields": {"teaser": "What changes in 2027", "date": "2026-11-30", "image": "…"}}
  ],
  "total": 37, "offset": 0, "limit": 10,
  "media": [{"id": "…", "filename": "office.jpg", "alt": "An open office", "…": "…"}],
  "links": []
}
```

`parent` keeps direct children and `under` keeps descendants at any depth. `template` and `field.<name>` filters may repeat to allow several values; different parameters must all match. Add `.gt`, `.gte`, `.lt` or `.lte` to a field name for ranges, which suits numbers and `YYYY-MM-DD` dates. `sort` takes `title`, `slug` or `field.<name>`, comma-separated, with `-` for descending; unset values sort last. `fields` picks which page fields to return. `limit` (up to 100, default 20) and `offset` page through `total` matches. Media and page links named by the returned fields come back in `media` and `links`, as in Content. A page that leaves a field unset, or whose template lacks it, counts as an empty value or `false`, so `field.hide_in_nav=false` also keeps pages without that field. The [contract](../CONTRACT.md#headless-integration) lists every rule.

## Preview drafts in your app

Editors choose **Preview in app** in the page editor. The CMS saves pending edits and issues a token that lets your app read that page's current draft for one hour. Set `BADDIE_PREVIEW_URL` to your app's preview route, such as `https://app.example/api/preview`, and the editor gets an **Open preview** link to it with `token` and `slug` query parameters added. Without it, the editor sees the token to paste into your app. Preview needs `BADDIE_CONTENT_API_KEY`.

Your preview route fetches the draft from its server with the content key, then renders it like published content:

```sh
curl --fail --silent --show-error --get "$CMS_URL/api/headless/preview" \
  --data-urlencode "token=$TOKEN" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

The response is the same Content JSON as `/api/headless/content`, built from the saved draft the way publishing will build it, with hidden blocks left out and `links` pointing at the current publications of linked pages. Fetching again with the same token shows later saves. Expired or altered tokens return 403. A token alone reads nothing: the request also needs the content key, so a token that leaks through browser history or a shared link is useless without your app's server. Each token names one page and cannot be revoked early, except by rotating the content key, which revokes all of them. Keep preview responses out of shared caches, and show editors that they are looking at a draft. A frontend framework's draft mode, such as Next.js `draftMode()`, can hold the token in a cookie while the editor browses.

## Edit on the page

When `BADDIE_PREVIEW_URL` is set, the page editor opens on your app's own rendering of the draft, and editors work on it directly:

- They click text and type. Rich text gets a small formatting toolbar.
- They change an image, move, add or remove a block, and open a block's settings from a toolbar on the block. Settings hold the fields that are not text on the page, such as a color choice stored in a select field.
- Every edit saves to the draft by itself, about half a second after the last change. Visitors see nothing until someone publishes. While a required field is empty the draft is not saved, and the editor says which field is missing.

After each save the CMS loads your page again in a hidden frame and swaps it in when it is ready, so your app always does the rendering. It waits while someone is typing. **Form** shows the same draft as fields.

Your app needs two things, whatever framework it uses:

1. A **preview route**, such as `/cms-preview`, set as `BADDIE_PREVIEW_URL`. On the server it reads the `token` query parameter, fetches the draft as above, and renders the page with your usual components. Its response must let the CMS frame it, with `Content-Security-Policy: frame-ancestors <CMS origin>`, and stay out of caches. The route keeps the token in its own URL, so it works even when the CMS and your app are on different sites and browsers block cookies in frames.
2. **Marks on what you render**, and the bridge script started once on the preview route. `data-baddie-block="<block id>"` goes on each block's root element, and `data-baddie-field="<field name>"` on each element that shows a text, textarea, rich-text or media field. The marked element must hold that field and nothing else. For a field of a group item, use `<group>/<index>/<field>`, such as `cards/0/title`. Blocks without marked fields still work; editors change those fields in the block's settings.

The bridge is browser JavaScript built on `postMessage`. It talks only to the CMS origin you give it and ignores other windows. It never saves anything: the CMS checks each change and saves it as the signed-in editor. Links and buttons inside the preview are edited instead of followed.

The [`kit`](../kit) folder holds the bridge and thin adapters. Install it into your app, for example with `npm install --install-links <path to this repository>/kit`, or copy the folder:

| Module | Use |
| --- | --- |
| `@baddiecore/kit/server` | `fetchPreview({cmsUrl, key, token})` returns the draft, or null for an invalid or expired token. `previewHeaders(cmsUrl)` returns the framing and cache headers. Server code only. |
| `@baddiecore/kit/rich-text` | `richTextHtml(value, {icons})` turns a rich-text field into HTML with all text escaped. |
| `@baddiecore/kit/react` | `<BaddieBlock block={block}>` and `<BaddieBridge cmsOrigin={cmsUrl} />` for Next.js and TanStack Start. |
| `@baddiecore/kit/BaddieBlock.astro`, `@baddiecore/kit/BaddieBridge.astro` | The same pair for Astro. |
| `@baddiecore/kit/bridge` | `startBridge({cmsOrigin})` for any other framework. Bundle it with your app: it loads the rich-text editor (Tiptap) as a separate file, and only on preview pages. |

Each reference app in [`examples`](../examples) is a preview route plus a `Blocks` component that renders regions in order and wraps each block:

| Framework | Preview route | Where the headers are set |
| --- | --- | --- |
| [Next.js Pages Router](../examples/next-pages) | `pages/cms-preview.jsx` with `getServerSideProps` | `res.setHeader` |
| [Next.js App Router](../examples/next-app) | `app/cms-preview/page.jsx`, a server component | `headers()` in `next.config.mjs` |
| [TanStack Start](../examples/tanstack-start) | `src/routes/cms-preview.tsx` with a server function | the route's `headers` |
| [Astro](../examples/astro) | `src/pages/cms-preview.astro`, rendered on demand | `Astro.response.headers` |

Run one with `CMS_URL` and `BADDIE_CONTENT_API_KEY` set, then set `BADDIE_PREVIEW_URL=http://localhost:3000/cms-preview` (or the app's port) on the CMS. Reuse the `Blocks` component on your published routes; the marks do nothing there. If a wrapping `div` breaks your layout, put `data-baddie-block` on the block's own root element instead.

## Rich text

A rich-text field holds a JSON document, or plain text if it was last saved before the field was rich text. Do not print the value as it is. Pass it to `richTextHtml` from `@baddiecore/kit/rich-text`, which handles both and accepts only site paths and http(s) links:

```jsx
<div data-baddie-field="body" dangerouslySetInnerHTML={{ __html: richTextHtml(body) }} />
```

See [rich-text configuration](editing.md#configure-rich-text) for the document format, if you want to render it yourself.

## Refresh your app when content changes

Set `BADDIE_WEBHOOK_URL` to an endpoint in your app and `BADDIE_WEBHOOK_SECRET` to a random value of at least 32 characters, such as `openssl rand -hex 32`, on the CMS, and give the same secret to your app. Set both or neither. The CMS then POSTs JSON whenever a page's live content changes: on publish, approval, scheduled publication, unpublishing a page or a block, and deleting a published page.

```json
{
  "id": "2f6c0b9e-1d3a-4c55-9f0e-6a1b2c3d4e5f",
  "occurred_at": 1765450000,
  "event": "page.published",
  "page_id": "about",
  "revision": 7,
  "slug": "/about-us",
  "paths": ["/about", "/about-us"]
}
```

`event` is `page.published`, `page.unpublished` or `block.unpublished`; the last adds `block_id`. `paths` lists every path whose content changed, including the old path after a move and any aliases, so purge or rebuild each of them. After unpublishing, `slug` and `revision` are null.

Verify every request before acting on it. The signature is HMAC-SHA256 of `{timestamp}.{body}` with your secret, sent as `X-Baddiecore-Signature: sha256=<hex>` next to `X-Baddiecore-Timestamp`. Hash the raw body bytes before parsing them, and reject old timestamps to stop replays:

```js
import { createHmac, timingSafeEqual } from "node:crypto";

export async function POST(request) {
  const body = await request.text();
  const timestamp = request.headers.get("x-baddiecore-timestamp") ?? "";
  const signature = request.headers.get("x-baddiecore-signature") ?? "";
  const expected = "sha256=" + createHmac("sha256", process.env.BADDIE_WEBHOOK_SECRET)
    .update(`${timestamp}.${body}`).digest("hex");
  const fresh = Math.abs(Date.now() / 1000 - Number(timestamp)) < 300;
  if (!fresh || signature.length !== expected.length ||
      !timingSafeEqual(Buffer.from(signature), Buffer.from(expected)))
    return new Response("invalid signature", { status: 401 });
  const event = JSON.parse(body);
  for (const path of event.paths) await revalidate(path);
  return new Response(null, { status: 204 });
}
```

Answer with any 2xx status within 10 seconds; do slow work such as a full rebuild after responding. Redirects count as failures. Failed deliveries retry for about three hours with growing gaps, keeping the same `id`. Deliveries can repeat, arrive late, or arrive out of order after a retry, so treat each one as a signal to refetch the listed paths from the API, and use `id` to skip duplicates. Administrators see the latest 50 deliveries, with failures and the next retry, under **Webhooks** in `/admin`; the server log also records each failed attempt. Sending never holds up editors: the CMS records each event with its change and sends it afterwards, from whichever server instance claims it first.

## Register your app's components

Choose a stable component ID, such as `shop-product-promo`, and keep it in your app's renderer map. Registration sends only the field schema, never JavaScript or HTML. The CMS supports `text`, `textarea`, `url`, `richtext`, `media`, `date`, `select` and `page` string fields, `boolean` and `number` fields, and `group` fields whose value is a list of items with their own fields. See the Field and FieldValue models in [CONTRACT.md](../CONTRACT.md#models) for each value's JSON shape. Rich-text strings contain Tiptap JSON; see [rich-text configuration and rendering](editing.md#configure-rich-text) for supported nodes, marks, and site icons.

```sh
curl --fail --silent --show-error -X PUT \
  "$CMS_URL/api/headless/components/shop-product-promo" \
  -H "Authorization: Bearer $BADDIE_COMPONENT_API_KEY" \
  -H 'Content-Type: application/json' \
  --data '{
    "id": "shop-product-promo",
    "name": "Product promotion",
    "description": "Rendered by the shop frontend",
    "renderer": "external",
    "fields": [
      {"name":"headline","label":"Headline","kind":"text","required":true},
      {"name":"product_url","label":"Product URL","kind":"url","required":false}
    ]
  }'
```

The PUT creates the definition with 201 or updates it with 200. IDs must match the path and contain 1–200 ASCII letters, numbers, underscores or hyphens. Repeated registration preserves IDs and existing page blocks. Updates that invalidate existing drafts fail without changing the definition. Registration cannot replace components using built-in renderers. Use app-prefixed IDs to avoid collisions between apps. The registration key can update any external definition in the installation, so give it only to trusted schema-maintenance code.

An administrator then opens System → Templates and allows the component in the desired regions. Editors can add instances and edit their fields through the usual page editor. The CMS shows a labelled content preview, including empty fields, rather than running remote code or reproducing your app's visual design. In your app, map `shop-product-promo` to your own component and pass the block's `fields` as its data. Escape text and validate links there too. Handle unknown IDs explicitly so a missing renderer does not silently erase content.

## Limits

The headless API does not provide embedded external renderers or a full SDK; the kit covers fetching drafts and selecting blocks in your app. Listings sort strings by code point, not by language, so Danish titles starting with Æ, Ø or Å sort in code point order (Å before Æ); sort by a number field when order matters. There is one webhook endpoint per installation, with no per-event filtering or manual redelivery; a delivery that exhausts its retries stays failed in the log, so rebuild by hand if one shows there. Published content is not private. The existing `/api/content` endpoint and built-in public site remain unauthenticated. Headless API keys control the integration endpoints, not confidentiality of published pages.

Headless consumers receive [route aliases](editing.md#route-aliases) in published Page JSON and must implement redirects on their own frontend host.
