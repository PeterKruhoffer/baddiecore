# Changelog

What changes for the people who run Baddiecore, newest first. Add a line under **Unreleased** with each change that they would notice, and say it first when they have to do something.

## Unreleased

- Lists of pages, such as the newest articles in a category, stay fast on sites with thousands of pages. The first start after the upgrade reads every published page once, which took 4 seconds for 5,000 pages and up to 30 seconds for 20,000.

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
