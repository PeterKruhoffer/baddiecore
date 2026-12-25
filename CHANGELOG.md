# Changelog

What changes for the people who run Baddiecore, newest first. Add a line under **Unreleased** with each change that they would notice, and say it first when they have to do something.

## Unreleased

- Move a site from Sitecore: `baddiecore sitecore map` and `convert` turn its exported items into pages, shared items and media, with a report of everything they leave out. See [Move from Sitecore](docs/sitecore.md).
- Move large branches of pages with their images and PDFs through `baddiecore export` and `baddiecore import`.

## 0.1.0

The first release. Baddiecore is a CMS that you host yourself: one program and a MySQL 8.4 database.

- Build pages from templates and components, keep drafts, and publish directly, after a review, or at a set time.
- Share content, such as a teacher or a footer, across pages with shared items.
- Use the built-in site, or your own frontend through the headless API, with editing directly on your pages. The kit and the examples cover Next.js, TanStack Start and Astro.
- Let AI agents write drafts over MCP. They cannot publish.
- Keep templates and component types in Git with the command line.
- Store images and PDFs in a folder, in S3 or in Azure Blob Storage.

See [the limits of this version](docs/deployment.md#limits).
