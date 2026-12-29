# Show new content on your site

[Back to README](../README.md)

Your site can read content **on each request**, or **when it builds**. That decides how soon visitors see a publish, and what happens while the CMS is down.

**Read on each request when many people publish, or when the site has thousands of pages**, and run the app close to the CMS. **Rebuild when you publish a few times a day at most**, or when the site has to stay up without the CMS. The Next.js and TanStack Start examples do the first, and the Astro example the second.

## Compare the two

| | Read on each request | Rebuild |
| --- | --- | --- |
| A publish shows | On the next page load | After a build. With 500 pages the Astro example built in 6 seconds, and your host adds its own install and deploy time |
| A moved page's old address redirects | At once | After a build |
| While the CMS is down | Your pages fail | Visitors notice nothing. A build fails, and your host keeps the site it has |
| The CMS answers | Two requests per page view: the page and the menu | Two requests per page in each build |
| A page takes | 4 to 8 ms to render, plus twice the travel time between your app and the CMS when they are apart | About 1 ms, or less from a CDN |
| You pay for | A server that always runs | A build for every publish, however small, and a server or function for the preview route |

Those times are from the examples on a machine with two processor cores, with the CMS on the same machine.

There is a way in between: [keep each page until it changes](#keep-pages-in-nextjs-until-they-change). Visitors then rarely wait for the CMS, and a publish still shows within seconds.

## Start a build on each publish

Set `BADDIE_WEBHOOK_URL` on the CMS to your host's deploy hook, such as one from Vercel, and `BADDIE_WEBHOOK_SECRET` to a random value. Each publish then starts a build. The host ignores the signature, but the CMS needs the secret. Anyone with a deploy hook's address can start builds, and administrators see the address under **Webhooks**.

The kit throws when the CMS cannot be reached, so the build fails and your host keeps the version it has. If you build on your own server, build into a new folder and switch to it when the build succeeds, because a build that fails halfway leaves its folder incomplete. The preview route still has to run on demand.

## Switch an example to the other way

**Astro, on each request.** In `astro.config.mjs`, set `output: "server"` and remove `fetchPages` and `redirects`. Delete `src/fetch.ts`. In `src/pages/[...path].astro`, remove `getStaticPaths` and send the redirects yourself:

```ts
const slug = `/${Astro.params.path ?? ""}`;
const content = await fetchPage({ ...cms, slug });
if (!content) return new Response(null, { status: 404 });
// A route alias. Browsers must not keep the redirect, because an editor can move the page back.
if (content.page.slug !== slug)
  return new Response(null, {
    status: 301,
    headers: { Location: content.page.slug + Astro.url.search, "Cache-Control": "no-cache" },
  });
```

**Next.js Pages Router, when it builds.** In `pages/[[...path]].tsx`, rename `getServerSideProps` to `getStaticProps`, use the types `GetStaticProps` and `InferGetStaticPropsType`, remove the redirect, and list the pages:

```ts
export const getStaticPaths: GetStaticPaths = async () => ({
  paths: (await fetchPages(cms)).map(({ slug }) => slug),
  fallback: false,
});
```

Redirects then belong in `next.config.mjs`:

```js
import { fetchPages } from "@baddiecore/kit/server";

export default {
  async redirects() {
    const cms = { cmsUrl: process.env.CMS_URL, key: process.env.BADDIE_CONTENT_API_KEY };
    return (await fetchPages(cms)).flatMap(({ slug, aliases = [] }) =>
      aliases.map((source) => ({ source, destination: slug, permanent: false })),
    );
  },
};
```

`permanent: false` matters: browsers keep a permanent redirect, and after an editor moved a page back they would go back and forth between its two addresses.

**Next.js App Router: keep reading on each request.** Next.js stores what `fetch` returned in `.next/cache` and uses it again in the next build, so a rebuilt site can show the content from before the publish.

## Keep pages in Next.js until they change

Next.js can keep what it read, and drop it when the CMS sends a [webhook](#receive-the-webhook). Set `BADDIE_WEBHOOK_URL` on the CMS to `https://<your site>/api/cms-webhook`, and give both the same `BADDIE_WEBHOOK_SECRET`. This suits a site that runs as one server. With several, each keeps its own copy and the webhook reaches only one of them, unless they share a [cache handler](https://nextjs.org/docs/app/api-reference/config/next-config-js/incrementalCacheHandlerPath).

**While the CMS is down, pages that someone has opened keep working.** Other pages fail until it is back.

**App Router.** Give every read a tag in `lib/cms.ts`:

```ts
export const cms: Cms = {
  cmsUrl: process.env.CMS_URL!,
  key: process.env.BADDIE_CONTENT_API_KEY!,
  init: { next: { tags: ["cms"], revalidate: 3600 } },
};
```

In `app/api/cms-webhook/route.ts`, use the handler from [the webhook section](#receive-the-webhook), and replace the lines that read the event with one that drops everything, menus and lists too:

```ts
revalidateTag("cms", { expire: 0 }); // from "next/cache"
```

`revalidate` is the longest a page stays old, in seconds, if a webhook gets lost.

**Pages Router.** In `pages/[[...path]].tsx`, replace `getServerSideProps` with these, and use the type `InferGetStaticPropsType`:

```ts
export const getStaticPaths: GetStaticPaths = () => ({ paths: [], fallback: "blocking" });

export const getStaticProps = (async ({ params }) => {
  const slug = `/${[params?.path ?? []].flat().join("/")}`;
  const [content, menu] = await Promise.all([fetchPage({ ...cms, slug }), fetchMenu()]);
  if (!content) return { notFound: true, revalidate: 60 };
  if (content.page.slug !== slug)
    return { redirect: { destination: content.page.slug, permanent: false }, revalidate: 60 };
  const { cmsUrl } = cms;
  const head = seo(content, { cmsUrl, siteUrl });
  return { props: { content, cmsUrl, menu, head }, revalidate: 60 };
}) satisfies GetStaticProps<Props>;
```

Then add `pages/api/cms-webhook.ts`:

```ts
import { createHmac, timingSafeEqual } from "node:crypto";
import type { NextApiRequest, NextApiResponse } from "next";

// The signature covers the body exactly as it was sent.
export const config = { api: { bodyParser: false } };

export default async function handler(request: NextApiRequest, response: NextApiResponse) {
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(chunk);
  const body = Buffer.concat(chunks).toString();
  const timestamp = String(request.headers["x-baddiecore-timestamp"]);
  const signature = Buffer.from(String(request.headers["x-baddiecore-signature"]));
  const digest = createHmac("sha256", process.env.BADDIE_WEBHOOK_SECRET!).update(`${timestamp}.${body}`);
  const expected = Buffer.from(`sha256=${digest.digest("hex")}`);
  const fresh = Math.abs(Date.now() / 1000 - Number(timestamp)) < 300;
  if (!fresh || signature.length !== expected.length || !timingSafeEqual(signature, expected))
    return response.status(401).end();
  await Promise.all(JSON.parse(body).paths.map((path: string) => response.revalidate(path)));
  response.status(204).end();
}
```

The webhook names the pages that changed, so those update at once, also after a move or an unpublish. **Menus and lists on other pages can stay old for a minute**, until `revalidate` has passed and someone opens the page. An alias redirects without the query, such as campaign tags, because a kept page cannot see it.

## Receive the webhook

Set `BADDIE_WEBHOOK_URL` to an endpoint in your app and `BADDIE_WEBHOOK_SECRET` to a random value of at least 32 characters, such as `openssl rand -hex 32`, on the CMS, and give the same secret to your app. Set both or neither. The CMS then POSTs JSON whenever a page's live content changes: on publish, approval, scheduled publication, unpublishing a page or a component, a page reaching its [expiry](schedule.md#let-a-page-expire), and deleting a published page. It also does so when a shared item is published, unpublished or deleted while live.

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

- **Answer with a 2xx status within 10 seconds**, and do slow work afterwards. A redirect counts as a failure.
- **Read the paths again from the CMS** each time. The same event can come twice, late, or out of order. `id` stays the same, so you can skip repeats.
- **A failed delivery is tried again for three days**, at most ten minutes apart. After that it stays failed, so rebuild by hand.
- **Look under Webhooks in the admin** for the latest 50 deliveries. The page editor also says when your site has not heard about a change. It cannot see whether your site has rebuilt.

There is one address per installation, and it gets every event.

## Tell a chat about reviews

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
