# Headless integration

[Back to README](../README.md)

The CMS delivers published pages to your own app. Your app needs the CMS's HTTPS URL and a server-side content API key. It gets published pages as JSON and renders them with its own components. Editors still author pages, place components in template regions, and publish or submit for review in `/admin`. Editors can preview drafts in your app before they go live, and webhooks tell your app when published content changes.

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

`GET /api/headless/pages` lists published `{id, title, slug, template_id, revision, fields}` records ordered by published path. Use it to discover routes or build navigation; `fields` holds the page fields described below, such as a nav title or sort order. `GET /api/headless/content?slug=/about` returns `{page, template, component_types, media, links, items}` from the published snapshot. The page contains ordered components with `id`, `type_id`, `region`, and `fields`. Render regions in `template.regions` order and preserve component order within each region. Resolve each component's definition through `type_id`. A `media` field holds a media ID, or is empty; find its `{id, filename, content_type, size, alt}` in `media` and load the image from the public `GET /media/{id}`, which needs no key and may be cached forever. A `page` field holds a page ID; find its current `{id, slug, title}` in `links`, which lists only targets that are published now, and render it as text when it is missing. `page.seo` holds `{title, description, image}` for your own `<head>`; an empty title means use `page.title`, and `image` is a media ID found in `media`. A path with no live page returns 404. When the path is an old address or a route alias of a live page, the 404 body also has `moved_to`, the page's current path; answer the visitor with a permanent redirect to it, and keep the query string. Draft changes and definition updates stay invisible until publication. See [CONTRACT.md](../CONTRACT.md#headless-integration) for the API contract.

## Show the 404 page

Editors write the [404 page](editing.md#write-the-404-page) at `/404`. When a path has no content, first look for `moved_to` in the 404 answer: the path is then an old address, and the visitor should be redirected there. Without it, request `GET /api/headless/content?slug=/404`, render it like any page and answer with status 404. That request returns 404 itself until editors publish the page, so keep a plain message as the last resort:

```js
let content = await read(path); // {moved_to} for an old address, null for any other 404
if (content?.moved_to) return redirect(content.moved_to, 301);
const status = content ? 200 : 404;
content ??= await read("/404");
```

The route list and the query endpoint leave the page out. When a [webhook](#refresh-your-app-when-content-changes) names the path `/404`, refresh every missing page that your app has cached.

## Keep pages off the CMS's own address

Baddiecore has a small built-in site that shows published pages at the CMS's address, for installations without an app of their own. **Setting `BADDIE_PREVIEW_URL` turns it off**, because your app is then the site:

- Page paths, route aliases, `/sitemap.xml` and `/api/content` answer 404, and `/` leads to `/admin`.
- **View site** in the admin opens the origin of `BADDIE_PREVIEW_URL`, so host the preview route on your site's own address.
- The headless API works as before, and `/media/` stays public, because visitors' browsers load images and PDFs from there.

An app that reads content without a preview route leaves the built-in site on.

## List pages by their page fields

Templates can define page fields: fields on the page itself rather than in a component, such as a teaser, date, category, nav title, sort order or hide-in-navigation flag. Administrators add them under System → Templates, and editors fill them in under **Page fields** in the page editor. They use the same field kinds and value shapes as component fields, and appear as `page.fields` in Content.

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
  "links": [],
  "items": []
}
```

`parent` keeps direct children and `under` keeps descendants at any depth. `template` and `field.<name>` filters may repeat to allow several values; different parameters must all match. Add `.gt`, `.gte`, `.lt` or `.lte` to a field name for ranges, which suits numbers and `YYYY-MM-DD` dates. `sort` takes `title`, `slug` or `field.<name>`, comma-separated, with `-` for descending; unset values sort last. `fields` picks which page fields to return. `limit` (up to 100, default 20) and `offset` page through `total` matches. The images and PDFs that the returned fields use, the pages they link to and the shared items they name come back in `media`, `links` and `items`, as in Content. A page that leaves a field unset, or whose template lacks it, counts as an empty value or `false`, so `field.hide_in_nav=false` also keeps pages without that field. The [contract](../CONTRACT.md#headless-integration) lists every rule.

## Use shared items

Shared items are content that lives outside pages, such as teachers, locations, categories or a site footer. Administrators define item types under System → Item types; editors write the items under **Shared content**. A field of kind `item` holds one item ID and a field of kind `items` holds an ordered list of them.

Content carries every live item the page reaches in `items`, including items that other items reference. Each has `{id, type_id, name, fields, revision, definitions, media}`. Look up the IDs from a field in that list, and leave out any that are missing: those items are not live. `definitions` holds the field definitions the item was published with. Publishing an item changes all pages that use it at once, without publishing the pages again.

Listings filter by item ID, which gives you category and location pages:

```sh
curl --fail --silent --show-error --get "$CMS_URL/api/headless/query" \
  --data-urlencode "under=/news" \
  --data-urlencode "field.category=employment-law-91d7f620" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

Load content that belongs to the whole site by ID, and list items by type:

- `GET /api/headless/items/{id}` returns `{item, related, links}`, or 404 when the item is not live. Use it for a header or footer.
- `GET /api/headless/items?type=teacher&sort=name` lists items with the same `field.<name>` filters, `sort`, `fields`, `limit` and `offset` as the page query.

`related` holds the live items that the returned ones reference.

## Preview drafts in your app

Editors choose **Preview in app** in the page editor. The CMS saves pending edits and issues a token that lets your app read that page's current draft for one hour. Set `BADDIE_PREVIEW_URL` to your app's preview route, such as `https://app.example/api/preview`, and the editor gets an **Open preview** link to it with `token` and `slug` query parameters added. Without it, the editor sees the token to paste into your app. Preview needs `BADDIE_CONTENT_API_KEY`.

Your preview route fetches the draft from its server with the content key, then renders it like published content:

```sh
curl --fail --silent --show-error --get "$CMS_URL/api/headless/preview" \
  --data-urlencode "token=$TOKEN" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

The response is the same Content JSON as `/api/headless/content`, built from the saved draft the way publishing will build it, with hidden components left out and `links` pointing at the current publications of linked pages. Fetching again with the same token shows later saves. Expired or altered tokens return 403. A token alone reads nothing: the request also needs the content key, so a token that leaks through browser history or a shared link is useless without your app's server. Each token names one page and cannot be revoked early, except by rotating the content key, which revokes all of them. Shared items appear as they are live, because a link you share should show what publishing this page would give. Keep preview responses out of shared caches, and show editors that they are looking at a draft. A frontend framework's draft mode, such as Next.js `draftMode()`, can hold the token in a cookie while the editor browses.

## Edit on the page

When `BADDIE_PREVIEW_URL` is set, the page editor opens on your app's own rendering of the draft, and editors work on it directly:

- They click text and type. Rich text gets a small formatting toolbar.
- They drag a component by its name in the toolbar on the component. A line shows where it lands. It can go to any region that allows it and has room, empty or not, also inside another component.
- They click the box in an empty region to add a component there.
- They change an image or a PDF, move a component up or down, add or remove one, and open its settings from the same toolbar. Settings hold the fields that are not text on the page, such as a color choice stored in a select field.
- Every edit saves to the draft by itself, about half a second after the last change. Visitors see nothing until someone publishes. While a required field is empty the draft is not saved, and the editor says which field is missing.

Reviewers see submissions the same way: **Reviews** opens your preview route with a token for the version that was submitted, or for a live page with a submitted shared item on it. They only read, so links do nothing, while tabs and menus work. Your app needs nothing more for this than the marks below and the kit of the same version as the CMS.

After each save the CMS loads your page again in a hidden frame and swaps it in when it is ready, so your app always does the rendering. It waits while someone types or drags. **Form** shows the same draft as fields.

Your app needs two things, whatever framework it uses:

1. A **preview route**, such as `/cms-preview`, set as `BADDIE_PREVIEW_URL`. On the server it reads the `token` query parameter, fetches the draft as above, and renders the page with your usual components. Its response must let the CMS frame it, with `Content-Security-Policy: frame-ancestors <CMS origin>`, and stay out of caches. The route keeps the token in its own URL, so it works even when the CMS and your app are on different sites and browsers block cookies in frames.
2. **Marks on what you render**, and the bridge script started once on the preview route. The kit's components write the marks for you; see [Show fields with the kit](#show-fields-with-the-kit). To write them yourself, `data-baddie-component="<component id>"` goes on each component's root element, and `data-baddie-field="<field name>"` on each element that shows a text, textarea, rich-text, media or file field. `data-baddie-region="<region name>"` goes on the element that holds a region's components; without it editors cannot drop into that region while it is empty. An element marked with a field must hold that field and nothing else. For a field of a group entry, use `<group>/<index>/<field>`, such as `cards/0/title`. Components without marked fields still work; editors change those fields in the component's settings.

The bridge is browser JavaScript built on `postMessage`. It talks only to the CMS origin you give it and ignores other windows. It never saves anything: the CMS checks each change and saves it as the signed-in editor. Links and buttons inside the preview are edited instead of followed.

To keep a control of your own working while editors work on the page, such as a theme switch, put `data-baddie-interactive` on it or on an element around it. Clicks inside that element go to your app and select nothing. Leave it off content and links: a followed link takes the preview to another page. The CMS loads the page again after each save, so keep the control's state somewhere that survives a reload, such as `localStorage`.

The [`kit`](../kit) folder holds the bridge and thin adapters. Install it into your app, for example with `npm install --install-links <path to this repository>/kit`, or copy the folder:

| Module | Use |
| --- | --- |
| `@baddiecore/kit/server` | `fetchPreview({cmsUrl, key, token})` returns the draft, or null for an invalid or expired token. `previewHeaders(cmsUrl)` returns the framing and cache headers. Server code only. |
| `@baddiecore/kit/rich-text` | `richTextHtml(value, {icons, cmsUrl})` turns a rich-text field into HTML with all text escaped. |
| `@baddiecore/kit/fields` | `text`, `richText`, `image`, `file`, `groupEntries`, `region` and `componentAttributes`: plain functions to build your own components with, in any framework. |
| `@baddiecore/kit/react` | `<BaddieComponent>`, `<Region>`, `<BaddieBridge>`, `<SharedItem>`, `<Text>`, `<RichText>`, `<Image>` and `<File>` for Next.js and TanStack Start. |
| `@baddiecore/kit/<name>.astro` | The same eight components for Astro, one file each, such as `@baddiecore/kit/Text.astro`. |
| `@baddiecore/kit/bridge` | `startBridge({cmsOrigin})` for any other framework. Bundle it with your app: it loads the rich-text editor (Tiptap) as a separate file, and only on preview pages. |

Each reference app in [`examples`](../examples) is a preview route plus a `Components` file that renders regions in order, with components inside components, and wraps each one:

| Framework | Preview route | Where the headers are set |
| --- | --- | --- |
| [Next.js Pages Router](../examples/next-pages) | `pages/cms-preview.jsx` with `getServerSideProps` | `res.setHeader` |
| [Next.js App Router](../examples/next-app) | `app/cms-preview/page.jsx`, a server component | `headers()` in `next.config.mjs` |
| [TanStack Start](../examples/tanstack-start) | `src/routes/cms-preview.tsx` with a server function | the route's `headers` |
| [Astro](../examples/astro) | `src/pages/cms-preview.astro`, rendered on demand | `Astro.response.headers` |

Run one with `CMS_URL` and `BADDIE_CONTENT_API_KEY` set, then set `BADDIE_PREVIEW_URL=http://localhost:3000/cms-preview` (or the app's port) on the CMS. Reuse `Components` on your published routes; the marks do nothing there. If a wrapping `div` breaks your layout, spread `componentAttributes(component)` on the component's own root element instead.

## Show fields with the kit

`Text`, `RichText`, `Image` and `File` show one field each and let editors change it on the page. `source` is what the field belongs to: a component, a group entry or a shared item. They work the same on published pages, where the marks do nothing:

```jsx
import { BaddieComponent, File, Image, RichText, Text } from "@baddiecore/kit/react";

function Hero({ component, content, cmsUrl }) {
  return (
    <BaddieComponent component={component}>
      <Text as="h1" className="title" source={component} field="title" />
      <RichText source={component} field="body" cmsUrl={cmsUrl} />
      <Image source={component} field="photo" media={content.media} cmsUrl={cmsUrl} />
      <File source={component} field="brochure" media={content.media} cmsUrl={cmsUrl} />
    </BaddieComponent>
  );
}
```

`as` picks the element or component to render, a `span` for `Text` and a `div` for `RichText` by default. Every other prop goes to that element, so `<Text as="a" href="/book" …>` is a link whose label is edited on the page. `Image` takes its alt text from the media library; pass `alt` to replace it. `File` is a link that downloads the PDF and shows its filename; give it children to show something else. `cmsUrl` is the public address of the CMS, because visitors' browsers load images and PDFs from there. **Pass it to `RichText` too**, or links to PDFs point at your app instead of the CMS. Pass `RichText` the field's `icons` when it has any.

**An empty field is hidden from visitors and shown to editors**, as its label or as a box to put an image in.

For a group field, `groupEntries` turns each entry into a `source` of its own:

```jsx
import { groupEntries } from "@baddiecore/kit/fields";

groupEntries(component, "cards").map((card) => (
  <li key={card.path}>
    <Text as="h3" source={card} field="title" />
  </li>
))
```

In TypeScript, name your component's fields and a misspelled one, or one that does not hold text, is a type error. A plain `Component` accepts any name.

```tsx
import type { Component } from "@baddiecore/kit/server";

type Hero = Component<{ title: string; body?: string; photo?: string; brochure?: string }, "hero">;
```

### Components inside components

`Region` renders the components in one region, in order, with the function you give it. Use it for each of the page's regions, and in every component that has regions of its own, with that component as `parent`:

```jsx
import { BaddieComponent, Region, Text } from "@baddiecore/kit/react";

function Components({ content, region, parent }) {
  return (
    <Region content={content} name={region} parent={parent}>
      {(component) => (
        <BaddieComponent component={component}>
          {component.type_id === "accordion-section" ? (
            <details>
              <summary><Text source={component} field="title" /></summary>
              <Components content={content} region="content" parent={component} />
            </details>
          ) : (
            <YourComponent component={component} />
          )}
        </BaddieComponent>
      )}
    </Region>
  );
}

content.template.regions.map(({ name }) => (
  <Components key={name} content={content} region={name} />
))
```

`Region` is a `div`, or what `as` says, with `data-baddie-region="<region name>"`. The mark is what lets editors add to an empty region or drop something in it, so render the region while it is empty too, and put nothing else inside the element. In TypeScript, name a component's regions to have them checked: `Component<{ title: string }, "accordion-section", "content">`.

In the JSON, `page.components` stays one flat list. A nested component names its container in `parent`, and `region` is then a region of that container:

```json
[
  { "id": "a1", "type_id": "accordion", "region": "main", "fields": { "title": "Questions" } },
  { "id": "s1", "type_id": "accordion-section", "region": "sections", "parent": "a1", "fields": { "title": "Prices" } },
  { "id": "t1", "type_id": "text", "region": "content", "parent": "s1", "fields": { "title": "What it costs" } }
]
```

**Update your app before you add regions to a component type.** An app that filters components by `region` alone shows a nested one on the page itself when the names match, and leaves it out when they do not.

Some content starts out of sight, such as a closed accordion or the second tab. When an editor selects something in it, or drags over it, it has to show. The bridge opens `<details>` by itself. For tabs and carousels that run on your own state, listen for `baddie-reveal`, which the bridge fires on the component's element and which bubbles:

```js
panel.addEventListener("baddie-reveal", () => showTab(index));
```

A tab's label and its panel can both carry the tab's `componentAttributes`, so clicking the label selects the tab.

### Build your own components

The components above are thin wrappers around the functions in `@baddiecore/kit/fields`. When they do not fit, or your framework has none, use the functions. Each returns what to show and the `attributes` to spread on the element that shows it:

| Function | Returns |
| --- | --- |
| `text(source, field)` | `{value, attributes}` |
| `richText(source, field, {icons, cmsUrl})` | `{html, attributes}`, with all text escaped |
| `image(source, field, {media, cmsUrl})` | `{src, alt, attributes}`; `src` is undefined while no image is chosen |
| `file(source, field, {media, cmsUrl})` | `{href, filename, size, attributes}`, with `size` in bytes; `href` is undefined while no PDF is chosen |
| `groupEntries(source, field)` | A group's entries, each usable as a `source` above |
| `region(content, name, parent)` | `{components, attributes}`: the components in a region of the page, or of the component `parent`, instead of `Region`'s `div` |
| `componentAttributes(component)` | The attributes for a component's root element, instead of `BaddieComponent`'s `div` |
| `sharedItems(source, field, content.items)` | The live shared items a field names, each usable as a `source` above, with `id` and `media` |
| `sharedItemAttributes(item)` | The attributes for the element that shows a shared item, instead of `SharedItem`'s `div` |

For example, a picture that uses Next.js image optimization, with the CMS host allowed in `images.remotePatterns`:

```jsx
import NextImage from "next/image";
import { image } from "@baddiecore/kit/fields";

function Photo({ source, field, media, cmsUrl }) {
  const { src, alt, attributes } = image(source, field, { media, cmsUrl });
  if (!src) return <span {...attributes} />;
  return <NextImage src={src} alt={alt} width={1200} height={800} {...attributes} />;
}
```

Or a heading in Svelte: `<h1 {...title.attributes}>{title.value}</h1>`, with `title` from `text(component, "title")`.

### Edit shared items on the page

Wrap each shared item in `SharedItem`, and show its fields with the same kit components. The field `name` is the item's name:

```jsx
{sharedItems(component, "teachers", content.items).map((teacher) => (
  <SharedItem key={teacher.id} item={teacher}>
    <Text as="h3" source={teacher} field="name" />
    <Text as="p" source={teacher} field="job_title" />
  </SharedItem>
))}
```

`SharedItem` is a `div` with `data-baddie-item="<item id>"`. Put that attribute on your own element if the `div` is in the way. It also works outside every component, such as in a footer.

Edits save to the item's own draft, and a toolbar tells the editor that the content is shared. Publishing the page does not publish the item.

The editor opens your preview route with a token that shows item drafts, marked `unpublished: true` when they differ from what is live. If your app loads items separately, such as a footer, pass that token on: `GET /api/headless/items/{id}?token=<token>`. Otherwise editors see the live footer and not their changes to it.

## Rich text

A rich-text field holds a JSON document, or plain text if it was last saved before the field was rich text. Do not print the value as it is. `RichText` and `richText` above handle both and accept only site paths and http(s) links. For rich text outside a component, such as a page field, call `richTextHtml(value, {cmsUrl})` from `@baddiecore/kit/rich-text`.

Links to files in the media library are stored as CMS paths, such as `/media/<id>/price-list.pdf`. The kit puts `cmsUrl` before them. If you render rich text yourself, or show a URL field that may hold such a path, do the same.

See [rich-text configuration](editing.md#configure-rich-text) for the document format, if you want to render it yourself.

## Refresh your app when content changes

Set `BADDIE_WEBHOOK_URL` to an endpoint in your app and `BADDIE_WEBHOOK_SECRET` to a random value of at least 32 characters, such as `openssl rand -hex 32`, on the CMS, and give the same secret to your app. Set both or neither. The CMS then POSTs JSON whenever a page's live content changes: on publish, approval, scheduled publication, unpublishing a page or a component, a page reaching its [expiry](editing.md#expiry), and deleting a published page. It also does so when a shared item is published, unpublished or deleted while live.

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

`event` is `page.published`, `page.unpublished` or `component.unpublished`; the last adds `component_id`. `paths` lists every path whose content changed, including the old path after a move and any aliases, so purge or rebuild each of them. After unpublishing, `slug` and `revision` are null.

Shared items send `item.published` and `item.unpublished` with `item_id` instead of `page_id`. `paths` then lists the live pages that use the item. The CMS cannot know which of your listings or layouts show it, so refresh those on every item event, for example by tagging their cache entries with the item type.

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

Answer with any 2xx status within 10 seconds; do slow work such as a full rebuild after responding. Redirects count as failures. Failed deliveries retry for three days, at most ten minutes apart, keeping the same `id`. Deliveries can repeat, arrive late, or arrive out of order after a retry, so treat each one as a signal to refetch the listed paths from the API, and use `id` to skip duplicates. Administrators see the latest 50 deliveries, with failures and the next retry, under **Webhooks** in `/admin`; the server log also records each failed attempt. Sending never holds up editors: the CMS records each event with its change and sends it afterwards, from whichever server instance claims it first.

### Tell a chat about reviews

Set `BADDIE_REVIEW_WEBHOOK_URL` to have the CMS post each submission and decision, so that reviewers and editors hear about them without looking in the admin. It is a separate address, so your site never rebuilds for a review.

For Microsoft Teams, open the channel's **Workflows**, choose the template that posts to a channel when a webhook request is received, and use the address it gives you. The CMS sends a card that says who did what, with the message or feedback and a button to the admin. Set `BADDIE_ORIGIN` too, or the button is left out. Anyone with the address can post to the channel, so treat it as a password.

For another receiver, read the event as JSON:

```json
{
  "id": "7d0f3c52-8a7e-4b1c-9d55-0c2f1e6a9b34",
  "occurred_at": 1765450000,
  "event": "review.submitted",
  "page_id": "about",
  "revision": 8,
  "slug": "/about",
  "paths": [],
  "title": "About us",
  "by": "anna",
  "submitted_by": "anna",
  "message": "New opening hours",
  "publish_at": null,
  "text": "Anna submitted “About us” for review.\nNew opening hours\nhttps://cms.example.com/admin"
}
```

`event` is `review.submitted`, `review.approved` or `review.changes_requested`. Shared items have `item_id` instead of `page_id`, and no `slug`. The body also holds `type` and `attachments`, the card for Teams. Retries and the log under **Webhooks** work as for your site, and requests are signed when `BADDIE_WEBHOOK_SECRET` is set.

### Rebuild a site that reads content when it builds

A site that fetches its content at build time needs no endpoint of its own. Set `BADDIE_WEBHOOK_URL` to your host's deploy hook, such as one from Vercel, and each event starts a build. The host ignores the signature, but the CMS still needs `BADDIE_WEBHOOK_SECRET`. Anyone with a deploy hook's address can start builds, and administrators see the address under **Webhooks**.

Let the build fail when a request to the CMS fails. The host then keeps the version it has, so visitors never notice that the CMS is down. The preview route still has to run on demand.

## Register your app's component types

Choose a stable component type ID, such as `shop-product-promo`, and keep it in your app's renderer map. Registration sends only the field schema, never JavaScript or HTML. The CMS supports `text`, `textarea`, `url`, `richtext`, `media`, `file`, `date`, `select` and `page` string fields, `boolean` and `number` fields, and `group` fields whose value is a list of entries with their own fields. See the Field and FieldValue models in [CONTRACT.md](../CONTRACT.md#models) for each value's JSON shape. Rich-text strings contain Tiptap JSON; see [rich-text configuration and rendering](editing.md#configure-rich-text) for supported nodes, marks, and site icons.

```sh
curl --fail --silent --show-error -X PUT \
  "$CMS_URL/api/headless/component-types/shop-product-promo" \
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

The PUT creates the definition with 201 or updates it with 200. IDs must match the path and contain 1–200 ASCII letters, numbers, underscores or hyphens. Repeated registration preserves IDs and existing page components. Updates that invalidate existing drafts fail without changing the definition. Registration cannot replace component types using built-in renderers. Use app-prefixed IDs to avoid collisions between apps. The registration key can update any external definition in the installation, so give it only to trusted schema-maintenance code.

Send `regions`, a list of `{name, allowed_component_types, max_components}`, when other components can go inside this one. Every allowed type must be registered already, or be the type itself. A PUT replaces the whole definition, so leaving `regions` out removes them, unless a draft uses them.

An administrator then opens System → Templates and allows the component type in the desired regions. Editors can add instances and edit their fields through the usual page editor. The CMS shows a labelled content preview, including empty fields, rather than running remote code or reproducing your app's visual design. In your app, map `shop-product-promo` to your own component and pass the component's `fields` as its data. Escape text and validate links there too. Handle unknown IDs explicitly so a missing renderer does not silently erase content.

## Limits

The headless API does not provide embedded external renderers or a full SDK; the kit covers fetching drafts, and showing and editing components in your app. Listings sort strings by code point, not by language, so Danish titles starting with Æ, Ø or Å sort in code point order (Å before Æ); sort by a number field when order matters. There is one webhook endpoint per installation, with no per-event filtering or manual redelivery; a delivery that exhausts its retries stays failed in the log, so rebuild by hand if one shows there. Published content is not private. Without `BADDIE_PREVIEW_URL`, `/api/content` and the built-in site show it to anyone. Headless API keys control the integration endpoints, not confidentiality of published pages.

Headless consumers receive [route aliases](editing.md#route-aliases) in published Page JSON and must implement redirects on their own frontend host.
