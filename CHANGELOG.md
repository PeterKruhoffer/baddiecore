# Changelog

What changes for the people who run Baddiecore, newest first. Add a line under **Unreleased** with each change that they would notice, and say it first when they have to do something.

## Unreleased

## 0.2.1

Security fixes for uploads, pasted tables and packages, and editors see who else is working on the same page. We recommend that everyone on 0.2.0 upgrades. The [upgrade guide](docs/backup.md#upgrade) starts with a backup.

The upgrade adds one small table to the database. You can go back to 0.2.0 without restoring the backup, but 0.2.0 has the security problems below. To go back to 0.1.0, [restore a backup](docs/backup.md#go-back-after-a-failed-upgrade) from that version.

**After you upgrade**

- **If you have your own site, copy [`kit/paste.js`](kit/paste.js) again.** Your site has its own copy, so upgrading the CMS does not fix pasting there.
- **If you uploaded photos to 0.2.0 that may be damaged, replace them.** 0.2.0 could leave the place they were taken in a damaged PNG, JPEG or WebP, even one that looks fine. Images that are already in the library do not change. Upload [an undamaged copy, or one without the place](docs/images-and-pdfs.md#what-happens-to-an-uploaded-image), choose the new file and delete the old one.

**Security**

- Nearly all damaged photos now lose the place they were taken when you upload them. **A badly damaged one could still keep it**, so remove the place before you upload such a photo, or upload an undamaged copy.
- A hostile JPEG can no longer keep the server busy for a long time when a member uploads it.
- Pasting from a hostile web page can no longer freeze the editor with a huge table.
- A damaged package is refused right away. Some kept the server busy for a long time first. Only administrators can upload packages.

**New for editors**

- Editors see who else has the same page or shared item open, and hear within 15 seconds when someone saved a newer version of it, before they write more that cannot be saved. Nothing is locked. See [Work on the same page](docs/editors.md#work-on-the-same-page).

**Fixed**

- A section can be moved again when one of the pages placed in it is still live at a shorter address outside it. Before, the move and its preview failed with a server error.
- A JPEG with a damaged part can be uploaded. Before, the upload failed with a server error.
- Addresses with a very long part answer like any other: the page if there is one, otherwise "not found". Before, they answered with a server error.

## 0.2.0

Tables in text, pages for groups of members, and images that load faster. New photos no longer tell visitors where they were taken.

**Before you upgrade**

- **Make a backup and keep it.** The [upgrade guide](docs/backup.md#upgrade) starts with one. It is the only safe way back to 0.1.0: [restore it](docs/backup.md#go-back-after-a-failed-upgrade) together with the old version. What was edited after the backup is then lost. If you start 0.1.0 on the upgraded content instead, it can show pages and components for one group of members to others, and its editor shows a text that contains a table as empty.
- **The first start takes longer on a large site, and the site is away meanwhile.** In our tests it took one second with 14 pages, 15 to 17 seconds with 5,000 and just over a minute with 20,000, on a machine with two processor cores. Later starts are as fast as before. Let it finish; `docker compose logs cms` ends with `listening on` when it is done.
- **If you have your own site, update its [kit files](kit) before editors add a table.** Those of 0.1.0 leave tables out of the page. Everything else keeps working with them. Striped rows also need [one rule in your stylesheet](docs/headless.md#rich-text), which has the color. If you render rich text without the kit, see [Rich text](docs/headless.md#rich-text).
- **If your site uses the kit's `Image`, its stylesheet needs `img { max-width: 100%; height: auto; }`** before you update the kit files. `Image` now sets `width` and `height`, so pages do not jump while images load.
- If you run several servers, wait until all of them have the new version before anyone shares a preview link. Older ones ignore the visitor that the link was made for.
- If you move pages between installations with packages, upgrade them all. 0.1.0 refuses packages from this version.

**After you upgrade**

- **Photos uploaded to 0.1.0 still hold what the camera wrote, often the exact place.** Anyone who has the address of the image can read it. To remove it, upload the photo again, choose the new one where the old one was used, publish, and delete the old one. If the CMS says that a page still uses it, an earlier review or a schedule holds it: submit or schedule that page again. If you have a CDN, remove the old address there too.
- If others have accounts on the machine, run `chmod 600 .env` in the `baddiecore` folder. The install steps of 0.1.0 let them read the passwords in that file. The guide for a Linux server already did this.
- To allow tables in fields with their own list of allowed formatting, turn on **Table** there. Fields with a site icon have such a list.

**New for editors**

- Add [tables](docs/editing.md#tables-in-a-text) to a text from the toolbar, or paste them from Word, Google Docs, Excel or a web page. Tables from Sitecore arrive as tables. **Striped rows** shades every other row.
- Show a page, a component or a PDF [to certain members](docs/editing.md#pages-for-certain-members). Administrators name groups, such as Students, and a component can have [a version for each](docs/editing.md#different-versions-of-a-component). A PDF can leave its public address and [open only through your own site](docs/editing.md#keep-a-pdf-for-members). Your site tells the CMS [which groups a visitor is in](docs/headless.md#groups-of-members).
- [See a page as a chosen visitor](docs/editing.md#preview-as-a-visitor) while you edit, in a preview link and in Reviews. Your site needs no change.
- Give the images in a field [a display size](docs/headless.md#image-sizes), with a height to crop them all to the same shape. Administrators set it.
- When you type a path that no page has, a notice says so.
- Lists mark pages that have parts for certain visitors, and publishing warns when a page changes from one group of members to another.
- The editor of a shared item shows its review in a bar, as the page editor does.

**Faster**

- Images load as [small WebP copies](docs/settings.md#smaller-copies-of-images), also those that are already in the library. Your own site gets them with the new kit files.
- Uploaded PNG and JPEG images [become WebP](docs/settings.md#how-images-are-stored). **The uploaded file is not kept**, so keep your own copy.
- Sites with thousands of pages stay fast when someone saves a page or shared item, changes or deletes a file, or opens a list such as the newest articles in a category.
- The server needs about half as much memory when many visitors come at once, and the program is about 40% smaller. Compiling it yourself takes longer after a change.

**Safer and fixed**

- Uploading removes the place, the camera and other information from PNG, JPEG and WebP images. GIF and AVIF are stored as they are.
- The filters and sorting of lists no longer reveal that a page for members exists at an address.
- The built-in site says "Page not found" only when there is no page. When the server fails, visitors read that instead.
- The server stops when it is told to while it starts. It finishes upgrading the database first.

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
