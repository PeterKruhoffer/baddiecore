# Working notes: what the pilot magazine runs into

Raw notes, ranked at the end of the work.

- **Handpicked teasers need a second data source.** A page field gives the app `{id, slug, title}` in `links`.
  A teaser also needs the image, summary, date and genre. `/api/headless/query` has no `id` filter, so the app
  must load every page through `/api/headless/pages`, or load each article in full. `/pages` leaves out `media`,
  so alt text is lost. Hits: every front page, section and related-articles component.
  Proposal: `id=<page id>` on the query, repeatable.
- **Replacing the starter template takes two pushes.** `push` refuses to delete `homepage` while the seeded Home
  uses it, so a new project keeps the starters, changes Home by hand, then pushes the deletion. Once per installation.
- **The headline, summary and top image can't be edited on the page.** The bridge knows fields of components and of
  shared items (`data-baddie-component`, `data-baddie-item`), not page fields or the page title. In an article those
  are the first three things an editor writes. Proposal: a `data-baddie-page` mark and `pageSource(content)` in the kit.
- **Old addresses can't be resolved in one call.** Aliases are in a page's full Content only. An app that gets an
  unknown path has no way to ask which page has it as an alias. Proposal: `GET /api/headless/content?slug=<alias>`
  answers with the target path.
- **The page tree lists articles alphabetically, all of them open.** 48 articles per section sit under each other, so
  "Debat" is several screens down, and the newest article is nowhere in particular. Compare: Sitecore editors usually
  file articles in year and month folders. Proposal to weigh: closed folders by default, and newest-first per folder.
