# Read content

[Back to README](../README.md)

Your site reads published pages from the CMS over HTTPS, with a key that stays on your server, and draws them with its own components. New to this? [Build your first site](first-site.md) takes you there step by step.

## Configure API keys

Set `BADDIE_CONTENT_API_KEY` to the same value on the CMS and on your site's server. Make it with `openssl rand -hex 32`.

**Never let a key reach a browser, a Git repository, an address or a log.** Call the CMS from your server only.

To change a key, set a new one on both and restart the CMS. Without a key, the CMS answers nothing here. There is one key for the whole installation. The key for [component types](edit-on-the-page.md#tell-the-cms-about-your-components) has to be another one.

## Read pages with the kit

[Install the kit](kit.md#install), and call it on the server:

```ts
import { fetchItem, fetchPage, queryPages } from "@baddiecore/kit/server";

const cms = { cmsUrl: process.env.CMS_URL!, key: process.env.BADDIE_CONTENT_API_KEY! };

// A page with its components, or null when no page is live there.
const content = await fetchPage({ ...cms, slug: "/about" });

// The ten latest articles about jobs or law. Name the page fields to have them checked.
const news = await queryPages<{ teaser?: string; date?: string }>({
  ...cms,
  parent: "/news",
  where: { category: ["jobs", "law"], date: { gte: "2026-01-01" } },
  sort: "-field.date",
  limit: 10,
});

// A shared item by its ID, or null when it is not live.
const footer = await fetchItem<{ address?: string }>({ ...cms, id: "footer-91d7f620" });
```

**A failure throws, and a missing page is null.** A wrong key, a CMS that is down or a request that takes longer than 15 seconds throws. Your site then shows its error page or fails its build, instead of telling visitors that the page does not exist.

The kit page lists [every function that reads](kit.md#functions-that-read), and how to [show what you read](kit.md#show-fields).

## Redirect old addresses

A page can have [other addresses](organize-pages.md#give-a-page-another-address), and gets one when it moves. `fetchPage` finds the page by those too. When `content.page.slug` is not the address you asked for, redirect to it and keep the query string.

Send `Cache-Control: no-cache` with a permanent redirect, because an editor can move the page back.

## Write the page's head

`seo` turns what editors wrote under **Search and sharing** into a title, description, canonical address and image:

```ts
import { seo } from "@baddiecore/kit/fields";

const { title, description, canonical, image } = seo(content, {
  cmsUrl: cms.cmsUrl,
  siteUrl: "https://example.com",
});
```

`title` falls back to the page's own title. `description` is empty and `image` is null when the page has none.

## Show the 404 page

Editors write the [404 page](organize-pages.md#write-the-page-for-a-wrong-address) at `/404`. When a path has no page, show that one with status 404. Look for an old address first, or visitors with an old link see the 404 page instead of the page that moved:

```ts
let content = await fetchPage({ ...cms, slug: path });
if (content && content.page.slug !== path) return redirect(content.page.slug); // an old address
const status = content ? 200 : 404;
content ??= await fetchPage({ ...cms, slug: "/404" });
```

There is nothing at `/404` until editors publish it, so keep a plain message as the last resort. Lists of pages leave it out. When a [webhook](show-new-content.md#receive-the-webhook) names `/404`, refresh every missing page that you have cached.

## List pages by their page fields

Page fields belong to the page itself, such as a teaser, a date, a category or a sort order. Administrators [add them to a template](templates.md#allow-a-component-on-a-page). Use them for article lists, teasers and menus, with `queryPages` or directly:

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

| Parameter | What it does |
| --- | --- |
| `parent` | Pages directly below a path |
| `under` | Pages below a path at any depth |
| `template`, `field.<name>` | Pages with this value. Repeat one to allow several values |
| `field.<name>.gt`, `.gte`, `.lt`, `.lte` | A range, for numbers and dates as `YYYY-MM-DD` |
| `id` | These pages, up to 100, in the order you ask |
| `sort` | `title`, `slug` or `field.<name>`, separated by commas, with `-` for the highest first. Empty values come last |
| `fields` | The page fields to return |
| `limit`, `offset` | Up to 100 at a time, 20 if you do not say |

Different parameters must all match. A page without a value counts as empty or `false`, so `field.hide_in_nav=false` also keeps pages that lack the field. The [contract](../CONTRACT.md#headless-integration) lists every rule.

**Text sorts by character code, not by language**, so Å comes before Æ. Sort by a number field when the order matters.

A `page` field holds the ID of a page, and a `pages` field an ordered list of them. Look each one up in `links` for its path and title, and leave out any that are missing, because those are not live. For teasers with more than a title, ask for the chosen pages with one `id` each, and name the `fields` you need.

## Use shared items

[Shared items](shared-content.md) live outside pages, such as teachers, categories or a footer. An `item` field holds the ID of one, and an `items` field an ordered list.

- **On a page:** the page comes with every live item it uses, in `items`, and the items those use. Look up the IDs there, and leave out any that are missing. The kit does this with [`sharedItems`](kit.md#shared-items).
- **For the whole site**, such as a footer: `fetchItem`, or `GET /api/headless/items/{id}`. It answers `{item, related, links}`, or 404 when the item is not live. `related` holds the items that it uses.
- **A list of items**, such as all teachers: `queryItems`, or `GET /api/headless/items?type=teacher&sort=name`. It takes the same filters as pages.
- **A page for a category or location:** list pages by the item's ID, such as `field.category=employment-law-91d7f620`.

Publishing an item changes every page that uses it at once.

## Read content without the kit

Send the key as `Authorization: Bearer <key>`:

```sh
curl --fail --silent --show-error "$CMS_URL/api/headless/pages" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
curl --fail --silent --show-error "$CMS_URL/api/headless/content?slug=%2Fabout" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

The first lists every live page with its path, other addresses and page fields. The second answers one page as `{page, template, component_types, media, links, items}`. To draw it:

1. Go through `template.regions` in order, and show the components of each region in the order of `page.components`. A component with a `parent` [belongs inside that one](kit.md#components-inside-components).
2. Choose your own component by `type_id`. `component_types` has its definition.
3. For an image or PDF, find the ID in `media`, and load `GET /media/{id}` from the CMS. That address needs no key and never changes.
4. For a `page` field, find the ID in `links`. Show plain text when it is missing.
5. Show rich text with [`richTextHtml`](kit.md#rich-text), or draw the [document](kit.md#the-format-of-rich-text) yourself. Escape all text and check links.
6. Fill your `<head>` from `page.seo`. An empty title means the page's own title.

A path without a live page answers 404. When it is an old address, the body has `moved_to`, the path to redirect to. The [contract](../CONTRACT.md#headless-integration) has every route and model.

## Turn off the built-in site

Without a site of your own, the CMS shows published pages at its own address. **Setting `BADDIE_PREVIEW_URL` turns that off**, because your site then shows the pages:

- Page paths, other addresses, `/sitemap.xml` and `/api/content` answer 404, and `/` leads to `/admin`.
- **View site** in the admin opens the origin of `BADDIE_PREVIEW_URL`, so host the preview route on your site's own address.
- `/media/` stays public, because visitors' browsers load images and PDFs from there.

A site that reads content without a preview route leaves the built-in site on. Published pages are then open to anyone there too.
