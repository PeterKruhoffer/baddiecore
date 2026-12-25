# Working notes: what the pilot magazine runs into

Raw notes. The ranked list is in the "Magazine pilot findings" artifact.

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
- **New page: the Parent menu lists every page** (367 here, 100+ for a section journalist), by path instead of title,
  and offers `/` to an editor without access to it. Hit on every new article.
- **New page: the URL segment is not filled in from the title.** The editor types it, converting æ, ø and å by hand.
  Sitecore names the item from what the editor types and shows it as given. Hit on every new article.
- **No default date.** `Dato` is empty on a new article, so the editor sets today's date by hand every time.
  Proposal: default values on fields, with "today" for dates.
- **An article's date has no time.** Dates are days only, so two articles from the same day have no order between them.
- **Regions have a name but no label.** Editors read "+ Add a component to indhold" and "efter", the code's names.
- **The title is cut off after about 20 letters in the page editor's head** (`min(320px, 100%)`), with empty space beside it.
  Magazine headlines are 40-70 letters, and the head is the only place to edit the title.
- **Add a component is one long alphabetical list.** 24 types in an article, no search, no groups, no recent ones.
  Every component costs a scroll.
- **Pasting a table joins its cells without a space.** From Word, "Uge 1 | 31 møder" becomes "Uge 131 møder". Nothing
  warns the editor, and the number is now wrong. Rich text has no tables. Smallest fix: keep cells apart on paste
  (a separator per cell, a line per row) and say so. Larger: tables in rich text. (Page editor thread)
- **Footnote marks become plain digits**: "arbejde.<sup>1</sup>" turns into "arbejde.1". Same paste path.
- **An article is pasted as one block, and a block can't be split.** To put a picture or quote in the middle, the editor
  cuts the second half, adds the picture, adds a new text component and pastes. Several times per article. Proposal:
  "Split here" in the text toolbar, or adding a component at the cursor.
- **Links typed on the page take an address only.** The page toolbar has a text input for `/page or https://…`; choosing a
  page or a PDF from a list exists only in the settings panel.
- **Untouched placeholder text can go live.** Adding a quote on the page saves the word "Citat" as the quote. It counts as
  filled in, so neither Submit for review nor Publish says anything. Proposal: warn in the dialog when a required field
  still equals its label.
- **No note to the reviewer.** Submit for review has no message field, so "check the figures in paragraph 3" goes by mail.
  Sitecore's workflow commands ask for a comment by default.
- **PILOT BLOCKER? Reviewers don't see the article.** With a frontend connected, Reviews lists raw fields per component
  ("External component · broedtekst") and leaves out every page field: summary, top picture, genre, date, authors are
  only under "Exact submitted data", as JSON. "Open current draft" shows the design, but of the draft, which may be newer.
  Every article, every day. Proposal: a preview token for the submitted version, framed in the app as the page editor does.
- **A review doesn't show what changed.** For a correction to a live article the reviewer reads the whole text again.
- **The submitter is shown by user ID** ("asta"), not by name ("Asta Winkel").
- **Nobody is told about a submission or a decision.** No mail, Teams message or webhook event for reviews, and an open
  admin doesn't update until it is reloaded. The work queue shows it well once reloaded. Every article. Proposal: send
  `review.submitted`, `review.approved` and `review.changes_requested` to the webhook first (Teams via Power Automate),
  mail later.
- **PILOT BLOCKER? Reorganizing a section takes the section apart.** Moved /karriere (48 articles) under /arbejdsliv, then
  published the section page: /karriere answered 404 with no redirect, its automatic lists were empty (they filter by path,
  and the articles were still live at the old addresses), and 48 articles waited to be published one by one. No alias is
  added, so 49 are typed by hand. Rare (a few times a year), but every search result and shared link breaks.
  Proposal: the move offers "keep the old addresses working" (adds aliases) and "publish the moved pages together".
- **A save during review cancels the review, even with no change.** A colleague saved the same content; the revision went
  from 6 to 7 and approval answered 409 "submit again". Proposal: don't make a new revision when nothing changed.
- **The journalist can edit any shared item**, whatever her sections: a fact box on 19 live pages, 17 of them outside her
  access. Publishing still needs review. By design; the pilot should know.
- Works well: scheduled approval (live within 15 s, in the section and front page lists by itself), shared fact box
  (19 pages changed at once, live in under 0.1 s), journalist can't publish (403), moving 49 drafts takes 0.2 s.
- **Shared items can't be scheduled or expire.** An issue goes live as one issue item, one issue page, its articles and a new
  front page. The pages can share a time; the item, the menu and campaigns have to be published by hand at that minute.
- **Nothing groups the pages of an issue.** Each article is scheduled on its own, and moving the issue by a day means
  opening each one. Proposal: releases (already named in GLOSSARY.md as later work).
- **PILOT BLOCKER? Picking an article is a drop-down of every page.** A page field is a `<select>` with 369 entries sorted by
  path, with no search, date, picture or section. A front page has 8 to 12 of them and changes daily. With a real magazine's
  real archive it is unusable. Proposal: reuse the shared item picker's dialog with search, newest first, limited by
  template on the field (`templates: ["artikel"]`), and let one dialog pick several into a group.
- **All pages can't be filtered or sorted**: no "changed since published", author, date, template or section. The work queue
  lists drafts, so unfinished work is found there; "all articles by X" or "everything in issue 8" is not possible.

## By hand in the admin, 24 December

The ranked list is https://ampcode.com/artifacts/magazine-pilot-findings-cd206ebd-4101-4170-8cab-b4dff46d3cf7. These are the notes behind it.

- Schedule: the page view says only "Draft saved" after a late edit. The notice and Cancel schedule are under Form. Publish on a scheduled page starts at "Now" and suggests tomorrow at the current minute, not the time already set.
- Restore: worked, page fields included. History sits 3463 px down in a 900 px window.
- Correction: Rettelse has a required date, so adding it saved nothing and showed nothing until "Not saved" was clicked and the date filled. Moving it from last to first took 6 clicks and made 6 revisions.
- Approve: no confirmation. The next submission appears with the same button in the same spot, and focus goes to the body.
- Move /karriere under /arbejdsliv: the old address gave 404 and the 48 articles became drafts in Work queue. Publishing one of them moved its address alone.
- Issue: the item says "Used on 0 live pages" while its pages are planned. Each page is rescheduled on its own.
- Keyboard: 423 stops on Work queue, and the first one in the content is number 401. In Edit on page, Enter on a link selects its component; other components can't be reached. The toolbar comes after the whole page.
- Zoom, 720 × 450 at 2x: the page starts 335 px down in the page editor.
- axe-core 4.14.1: no contrast errors. No main landmark except on Work queue and Edit on page.
- The admin address is always /admin, and the title always "Baddiecore".

## Retest on main (1c2db08), 25 December

The site now redirects old addresses, and the page's headline, summary and picture are marked with the kit's `pageSource`.

- Fixed: review in the site's design, double approval, page picker, section move, table paste, schedule notice and change of time, admin addresses, page fields on the page, splitting text, placeholder warning, notice of submissions, New page address, keyboard access to components.
- Left: planned pages on an issue, required empty fields when adding a component, history, component search beside a selected component, sidebar search order, focus after a failed sign-in, main landmarks.
- Not tried: Word and Google Docs, Teams, a screen reader.

Later the same day, each tried in the magazine:

- Planned pages: the item Nr. 1, 2027 lists its four pages with their time under "Planned for 4 pages". Drafts without a time come last.
- Required empty fields: adding Rettelse opens its settings in the empty date, and Om skribenten at "Choose existing".
- History: a button at the top in both views. Old versions show on the site. Restoring from the page view saves the draft, and Undo takes it back.
