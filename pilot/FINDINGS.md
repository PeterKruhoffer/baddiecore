# Working notes: what the pilot magazine runs into

Raw notes, ranked at the end of the work.

- **Handpicked teasers need a second data source.** A page field gives the app `{id, slug, title}` in `links`.
  A teaser also needs the image, summary, date and genre. `/api/headless/query` has no `id` filter, so the app
  must load every page through `/api/headless/pages`, or load each article in full. `/pages` leaves out `media`,
  so alt text is lost. Hits: every front page, section and related-articles component.
  Proposal: `id=<page id>` on the query, repeatable.
- **Replacing the starter template takes two pushes.** `push` refuses to delete `homepage` while the seeded Home
  uses it, so a new project keeps the starters, changes Home by hand, then pushes the deletion. Once per installation.
