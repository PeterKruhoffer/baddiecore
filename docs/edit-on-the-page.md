# Edit on the page

[Back to README](../README.md)

Editors can work directly on your site, inside the admin: they click a text and type, drag components, and change images. Every edit saves to the draft, and visitors see nothing until someone publishes. Reviewers see submitted pages the same way.

Your site always does the drawing. It needs two things: a **preview route** that shows a draft, and **marks** on what it shows.

## Start from an example

Each app in [`examples`](../examples) is a whole site with both in place. It also has a menu, search engine tags, redirects, a sitemap and a not-found page. [Build your first site](first-site.md) uses the first one; copy another folder in step 2 to use that framework instead.

| Framework | Preview route | Where the headers are set |
| --- | --- | --- |
| [Next.js Pages Router](../examples/next-pages) | `pages/cms-preview.tsx` with `getServerSideProps` | `res.setHeader` |
| [Next.js App Router](../examples/next-app) | `app/cms-preview/page.tsx`, a server component | `headers()` in `next.config.mjs` |
| [TanStack Start](../examples/tanstack-start) | `src/routes/cms-preview.tsx` with a server function | the route's `headers` |
| [Astro](../examples/astro) | `src/pages/cms-preview.astro`, rendered on demand | `Astro.response.headers` |

Copy `.env.example` to `.env` to run one, and set `BADDIE_PREVIEW_URL=http://localhost:3001/cms-preview` on the CMS.

The file that draws the components is `components/Components.tsx` in both Next.js examples, `src/components/Components.tsx` in TanStack Start, and `src/components/Components.astro` in Astro. The first three have a `switch`. Astro has a chain of conditions, and a new component goes before the first one:

```astro
{component.type_id === "quote" ? (
  <figure>
    <Text as="blockquote" source={component} field="text" />
    <Text as="figcaption" source={component} field="person" />
  </figure>
) : component.type_id === "hero" ? (
```

## Add it to a site you have

1. **[Install the kit](kit.md#install).** Use the version that belongs to your CMS.
2. **Add a preview route**, such as `/cms-preview`. On the server it reads `token` from its address, gets the draft with `fetchPreview({cmsUrl, key, token})`, and draws it with your usual components. `fetchPreview` returns null when the token is invalid or expired.
3. **Send the headers** from `previewHeaders(cmsUrl)` with that route. They let the CMS show it in a frame, and keep it out of caches.
4. **Start the bridge** once on the preview route, with `<BaddieBridge>`, or with `startBridge({cmsOrigin})` in another framework.
5. **Show fields with the kit's components**, which [write the marks](kit.md#show-fields). To write them yourself, see [the marks](kit.md#the-marks).
6. **Set `BADDIE_PREVIEW_URL`** on the CMS to the address of the route, and restart the CMS.

Open a page in the admin. It shows on your own site, and you can click a text and type.

The route keeps the token in its address, so it works when browsers block cookies in frames. Components without marks still work; editors change their fields under **Form** or in the component's settings.

## Tell the CMS about your components

A component type has two halves: its fields, which the CMS needs to know, and its looks, which only your site knows. Administrators can create the fields [in the admin](templates.md#add-a-field-to-a-component-type). To keep them with your code instead, set `BADDIE_COMPONENT_API_KEY` on the CMS and send them from your setup or deployment:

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

Then an administrator [allows it in a template](templates.md#allow-a-component-on-a-page), and you draw it in your `Components` file.

- **Choose an ID that you keep**, with your app's name first so that two apps do not collide. It has up to 200 ASCII letters, numbers, underscores or hyphens, and matches the end of the address.
- **Sending it again updates it.** An update that would break a draft fails and changes nothing. A type that uses a built-in renderer cannot be replaced.
- **The PUT replaces the whole definition.** To let other components go inside, send `regions`, a list of `{name, allowed_component_types, max_components}`. Leaving `regions` out removes them, unless a draft uses them. Every type they allow must exist already, or be the type itself.
- **The key can change every such type**, so give it only to code you trust. It cannot read or publish content.
- **Show something for an ID you do not know**, so that a missing component does not disappear without a trace.

The field kinds are `text`, `textarea`, `url`, `richtext`, `media`, `file`, `date`, `select`, `page`, `pages`, `item`, `items`, `boolean`, `number` and `group`. The [contract](../CONTRACT.md#models) has the JSON of each.

## Keep a control working while editors edit

Links and buttons are edited instead of followed. To keep one of your own working, such as a theme switch, put `data-baddie-interactive` on it or around it. Leave it off content and links, because a followed link takes the preview to another page. The page loads again after each save, so keep the control's state in a place that survives that, such as `localStorage`.

## When the page does not show

The editor says why. The CMS opens your preview route itself, and tells a site that is down from a missing route, a sign-in wall, an error, a refused frame and a page without a working bridge. When only the browser can reach your site, as on your own computer, the message says so.

The bridge talks only to the CMS address you give it, and never saves anything. The CMS checks each change and saves it as the editor who is signed in.

## Preview drafts without the kit

**Preview in app** in the page editor opens your preview route with `token` and `slug` in the address. Get the draft from your server:

```sh
curl --fail --silent --show-error --get "$CMS_URL/api/headless/preview" \
  --data-urlencode "token=$TOKEN" \
  -H "Authorization: Bearer $BADDIE_CONTENT_API_KEY"
```

The answer has the same shape as [published content](read-content.md#read-content-without-the-kit). It leaves out hidden components, and shows shared items as they are live.

- A token reads one page for one hour, and shows each later save. After that, or when someone altered it, the answer is 403.
- **A token is useless without the content key**, so a leaked link shows a draft only through your site. You cannot revoke one token, but a new content key ends them all.
- Keep these answers out of shared caches, and tell editors that they look at a draft.
- To let editors browse, keep the token in a cookie, such as with `draftMode()` in Next.js.
- Without `BADDIE_PREVIEW_URL`, the editor shows the token to paste into your app.

Let the CMS frame the route with the header `Content-Security-Policy: frame-ancestors <CMS origin>`.
