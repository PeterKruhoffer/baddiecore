# Changelog

What changes for the people who run Baddiecore, newest first. Add a line under **Unreleased** with each change that they would notice, and say it first when they have to do something.

## Unreleased

- **Media** and the picker for images and PDFs show folders as a tree. A `/` in a folder's name puts it inside another, so `News/2026` is now the folder 2026 in News. Editors upload into the open folder, and move several files at once by dragging them or with **Move to…**.
- Editors can [sign in with their work account](docs/authentication.md#single-sign-on) through Microsoft Entra ID or any other OpenID Connect provider. Local accounts work as before.
- Editors pick pages and shared items from a searchable list, newest first. The new field kind `pages` holds several pages in order, and `templates` limits which pages a field offers.
- **New page** suggests the address from the title, and a field can have a `default`, such as `today`.
- On a site with more than 100 pages, the sections of the page tree start closed. `newest_first` on a template lists the pages below by date.
- The page tree shows where you are: the open page, the sections it is in and the pages beside it stand out, and the title of a section stays in view while you scroll through it.
- Every page, shared item and screen of the admin has its own address, so links, reload and Back work.
- `GET /api/headless/query` takes `id` up to 100 times and returns those pages in that order.
- **+ Add component** opens a list with search.
- To edit without a mouse, to edit a page's own headline, summary and picture on the page, and to paste, split and link there as described below, copy the new `kit/` into your app. Mark the page's own fields with `pageSource`, as [the headless guide](docs/headless.md) shows.
- The page editor says why your site does not show, and what to do about it.
- After publishing, the page editor says when your site was told about the change, or that the webhook failed.
- A scheduled page says so above the page, with **Change time** beside it.
- Links can open an email or a phone number, open in a new tab, and follow a page that moves. A link made earlier follows its page once you choose **Apply link** on it again.
- **Split** divides a text at the cursor, so that another component can go in between.
- Text pasted from Word and Google Docs keeps its headings and lists, and a pasted table keeps its cells apart.
- Read published pages, listings and shared items through the kit, with types. Each example is now a whole site, and [a guide](docs/first-site.md) takes you from nothing to a site of your own.
- The headless API lists each page's aliases, and answers an alias with the address the page moved to in `moved_to`.
- Submitting, reviewing and publishing a page warn about placeholder text that nobody has replaced.
- Saving a page or shared item without a change no longer cancels its waiting review.
- An open admin tells people about submissions and decisions, and `BADDIE_REVIEW_WEBHOOK_URL` sends them to Microsoft Teams or another chat.
- The work queue separates what you have to do from what waits for a reviewer and from drafts by others, and the menu shows how much there is to do. Editors no longer see **Review** on submissions that they cannot decide on.
- Editors can write a message to the reviewer when they submit.
- Reviews show each submission as it will look on your site, list what changed since the live version, and take keys for every step. Published pages, editing and previews keep working with the kit you have. Update it when it suits you, to mark the changes on the page and use the keys after a click on it. Preview links shared before this update stop working.
- Move a site from Sitecore: `baddiecore sitecore map` and `convert` turn its exported items into pages, shared items and media, with a report of everything they leave out. Pages that were not for every visitor arrive for members only. See [Move from Sitecore](docs/sitecore.md).
- Move large branches of pages with their images and PDFs through `baddiecore export` and `baddiecore import`.
- `/api/headless/pages` points links in rich text that name a page at where that page is live now, and leaves out those to pages that are not live, as the other responses do.
- Keep a page for members only. The built-in site and the headless API leave it out, unless your app asks with `audience=members` after it has checked the visitor's sign-in. Images and PDFs stay public. An older version on the same database cannot show or publish such a page. Versions from before this one refuse content packages made by this one, because the packages say whom each page is for. See [Pages for members only](docs/editing.md#pages-for-members-only).

## 0.1.0

The first release. Baddiecore is a CMS that you host yourself: one program and a MySQL 8.4 database.

- Build pages from templates and components, keep drafts, and publish directly, after a review, or at a set time.
- Share content, such as a teacher or a footer, across pages with shared items.
- Use the built-in site, or your own frontend through the headless API, with editing directly on your pages. The kit and the examples cover Next.js, TanStack Start and Astro.
- Let AI agents write drafts over MCP. They cannot publish.
- Keep templates and component types in Git with the command line.
- Store images and PDFs in a folder, in S3 or in Azure Blob Storage.

See [the limits of this version](docs/deployment.md#limits).
