# Changelog

What changes for the people who run Baddiecore, newest first. Add a line under **Unreleased** with each change that they would notice, and say it first when they have to do something.

## Unreleased

- **Text can hold tables. If you have your own site, update its kit files before editors add one**, because older kit files leave tables out of the page. If you render rich text without the kit, see [Rich text](docs/headless.md#rich-text). Editors add a table from the toolbar, change it by mouse or keyboard, or paste one from Word, Google Docs, Excel or a web page. **Striped rows** shades every other row of a table, in a color from [your stylesheet](docs/headless.md#rich-text). Tables from Sitecore arrive as tables. Fields with their own list of allowed formatting need **Table** turned on. See [Tables in a text](docs/editing.md#tables-in-a-text).
- Changing or deleting an image or PDF stays fast on large sites, and no longer holds up everyone else who saves. The first start after the upgrade reads every page once, which took 8 seconds for 5,000 pages and 30 seconds for 20,000. Nobody can save meanwhile.
- Saving a page or shared item stays fast on large sites. Before, each save read the ID of every page and shared item, and everyone else who saved waited for it.
- Lists of pages, such as the newest articles in a category, stay fast on sites with thousands of pages. The first start after the upgrade reads every published page once, which took 4 seconds for 5,000 pages and up to 30 seconds for 20,000.
- **Uploaded PNG and JPEG images become WebP, and the uploaded file is no longer kept.** Uploading also removes the place, the camera and other information from PNG, JPEG and WebP. Images already in the library do not change. See [how images are stored](docs/settings.md#how-images-are-stored).
- **Images load as small WebP copies.** The CMS makes them when a visitor first needs them, also for images that are already in the library. See [smaller copies of images](docs/settings.md#smaller-copies-of-images).
- **If you use the kit's `Image`, check your stylesheet for `img { max-width: 100%; height: auto; }`.** `Image` now sets `width` and `height`, so pages do not jump while images load.
- Administrators can set a display size on a media field, with a height to crop every image to the same shape. See [image sizes](docs/headless.md#image-sizes).
- Show pages, components and PDFs to certain members. Administrators name groups such as Students. A page can be for some of them, and a component can have versions for visitors who are not signed in, for members and for each group. A PDF can leave its public address and open only through your app. Your app says with `groups=` which groups a visitor is in. See [Groups of members](docs/headless.md#groups-of-members).
- See a page as a chosen visitor, such as someone who is not signed in or a member of Students, while you edit, in a preview link and in Reviews. Your site needs no change. See [Preview as a visitor](docs/editing.md#preview-as-a-visitor).
- The server needs about half as much memory when many visitors come at once. The program itself is about 40% smaller. Compiling it yourself takes longer after a change.
- Page lists mark pages that have parts for certain visitors, and publishing warns when a page changes from one group of members to another.
- The editor of a shared item shows its review in a bar, as the page editor does. The bar is yellow when a reviewer asked for changes.
- The built-in site says "Page not found" only when there is no page. When the server fails or cannot be reached, visitors read that instead, and no longer see a JSON error while the database is down.
- The server stops when it is told to while it starts, for example when a deploy is replaced at once. Before, it ignored that and kept running until it was killed. It finishes upgrading the database first.

## 0.1.0

The first release. Baddiecore is a CMS that you host yourself: one program for Linux and a MySQL 8.4 database.

**Edit**

- Build pages from templates and components, keep drafts, and publish directly, after a review, or at a set time. Pages can also expire by themselves.
- Reviews show each submission as it will look on your site and list what changed since the live version. `BADDIE_REVIEW_WEBHOOK_URL` tells Microsoft Teams or another chat about them.
- Share content, such as a teacher or a footer, across pages with shared items.
- Keep images and PDFs in folders, and store them on disk, in S3 or in Azure Blob Storage.
- Paste from Word and Google Docs with headings and lists intact.

**Build a site**

- Use the built-in site, or your own frontend through the headless API, with editing directly on your pages. The kit and the examples cover Next.js, TanStack Start and Astro, and [a guide](docs/first-site.md) takes you from nothing to a site of your own.
- Keep a page [for members only](docs/editing.md#pages-for-members-only). Your own site does the sign-in, and images and PDFs stay public.
- Let AI agents write drafts over MCP. They cannot publish.

**Run it**

- Editors sign in with local accounts, or with [their work account](docs/authentication.md#single-sign-on) through Microsoft Entra ID or any other OpenID Connect provider.
- Keep templates and component types in Git with the command line.
- Move pages with their images and PDFs between installations with `baddiecore export` and `baddiecore import`.
- [Move a site from Sitecore](docs/sitecore.md), with a report of everything that was left out.
- Follow the guides for [hosting](docs/deployment.md), and for [backing up and upgrading](docs/backup.md).

See [the limits of this version](docs/deployment.md#limits).
