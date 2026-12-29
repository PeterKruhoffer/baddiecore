# Pages for members on your site

[Back to README](../README.md)

Editors can keep [pages, parts of pages and PDFs for members](members-only.md). The CMS has no member accounts. **Your app checks the visitor's sign-in**, and the CMS makes sure that an app which does not check never gets the page.

## Ask for member content

Without `audience=members` in the request, the headless API answers as if member-only pages were not published: `/content` gives 404, and `/pages`, `/query`, `/items` and every `links` list leave them out. Add `audience=members` to a request only after you have checked that the visitor is a member:

```js
async function fetchPage(slug, member) {
  const url = new URL("/api/headless/content", process.env.CMS_URL);
  url.searchParams.set("slug", slug);
  if (member) {
    url.searchParams.set("audience", "members");
    url.searchParams.set("groups", member.groups.join(",")); // such as students,retired
  }
  const response = await fetch(url, {
    headers: { Authorization: `Bearer ${process.env.BADDIE_CONTENT_API_KEY}` },
    cache: "no-store",
  });
  return response.status === 404 ? null : response.json();
}
```

- **Every page says whom it is for.** `page.audience`, and `audience` on each entry of `/pages`, `/query` and `links`, is `"public"`, `"members"` or `{"groups": ["students"]}`. With `audience=members` you get everything that this member may read, so a menu for members needs one request.
- **Send what you render for a member with `Cache-Control: private, no-store`.** This also goes for a public page that you fetched with `audience=members`, because it can name member-only pages. If your app caches fetched content, keep each combination of audience and groups apart. The addresses differ, so a cache that uses the whole address as its key does so by itself.
- **To send visitors to your sign-in page** instead of a 404, look at `audience` in the body of the 404 from `/content`. It is there when the page exists for others, and says for whom. Showing it lets a visitor tell that the address exists.
- **Search, feeds and your sitemap** are public. Build them without `audience=members`.
- **Preview** shows a member-only draft to anyone with the preview link, as it does for every draft. Its `links` follow the visitor that the editor chose, or else `audience`.
- **When a page changes audience**, the CMS sends the `page.published` [webhook](show-new-content.md#receive-the-webhook) with its paths. Clear them from your caches.

## What stays public

- **Images, and PDFs that are for everyone.** `GET /media/{id}` needs no key and may be cached by anyone, also when only member-only pages use the file. The address holds a random ID that public responses never name, but whoever gets it can open the file and pass it on.
- **What editors write on public pages.** Without `audience=members`, links that were typed as a path to a member-only page, such as `/members/offers`, lose their address and keep their words. A URL field becomes empty. The words themselves stay, and so does a full address such as `https://example.com/members/offers`. A page field keeps the ID of the page it names, as it does for an unpublished page.
- **Shared items.** They have no audience. `/items` lists every live item, also one that only member-only pages use.
- **Copies made while the page was public**, in browsers, search engines and caches outside the CMS.

## Groups of members

An administrator names groups of members, such as `students`, under **Organization**. Your app knows who is in one, and says so in each request: `audience=members&groups=students,retired`. **Take the groups from your own sign-in, never from the visitor's address or a form.** Without `groups`, a member gets only what is for all members. `groups` without `audience=members` is an error. A group that does not exist opens nothing.

## Versions of a component

Editors can show visitors who are not signed in, members and groups different versions of a component. **Your app only has to name the visitor.** The response already holds just the version for them, and does not say that there are others. A public page then differs between visitors, so:

- Request it for each combination of groups that you meet, and keep those apart in your cache. A page that you build once as a static file shows the version for visitors who are not signed in.
- **Your preview route needs no change.** Editors choose in the admin whom to see a page as, and the token holds their choice. `/preview` then ignores `audience` and `groups`. For a token without a choice it uses them. The editing canvas gets every version, with `shown_to` and `version_of` on the components.

## PDFs for members

Editors can close a PDF. `/media/{id}` then answers 404, and the file's entry in `media` has an `audience`; one for everyone has none. Pass such a file on from a route of your own:

```js
async function sendPdf(id, member) {
  const url = new URL(`/api/headless/media/${encodeURIComponent(id)}`, process.env.CMS_URL);
  if (member) {
    url.searchParams.set("audience", "members");
    url.searchParams.set("groups", member.groups.join(","));
  }
  const file = await fetch(url, {
    headers: { Authorization: `Bearer ${process.env.BADDIE_CONTENT_API_KEY}` },
    cache: "no-store",
  });
  const headers = new Headers({ "Cache-Control": "private, no-store" });
  for (const name of ["Content-Type", "Content-Disposition", "X-Content-Type-Options"])
    if (file.headers.has(name)) headers.set(name, file.headers.get(name));
  return new Response(file.body, { status: file.status, headers });
}
```

Point file fields and rich-text links at that route when the file has an `audience`. A link in rich text holds `/media/{id}/{filename}`, so look up the ID in `media`. The setting counts at once and sends no webhook. A page that your app has cached keeps its old link until you fetch the page again, but the file itself is already closed.
