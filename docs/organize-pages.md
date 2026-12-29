# Organize pages

[Back to README](../README.md)

A page's address decides where it belongs: `/about/team` is below `/about`. An address in between that has no page of its own shows as a folder.

## Find a page

The **Page tree** on the left shows the pages you may open. While **All pages** is open, that list takes its place. A folder icon marks a page with others below it, and turns pink when the open page is inside a closed one. On a site with more than 100 pages, sections start closed, and the ones you open stay open in that browser. A folder shows its first 100 pages and a button for more.

The search at the top finds pages by title or path, components by their text, and shared items. Administrators also find templates and types. All the words must match the same result. Write a date as `2026-12-24`, or as `2026-12` for a month. The search looks at saved drafts, not at older versions.

**All pages** lists pages by status, section, the person who last edited them, or the date. You can combine these filters, and they stay while you open a page and come back.

Every page and screen has its own web address, so you can bookmark it or send it to a colleague. The address of a page in the editor stays the same when the page moves.

With the keyboard, Tab reaches the tree once. Up and down move between pages, right opens a section, left closes it, and Enter opens the page.

## Create a page

**New page** suggests the last part of the address from the title, with æ, ø and å as `ae`, `oe` and `aa`. **Parent** lists the sections of the site, and **Another page** searches the rest. The template starts as the one that most pages in that section have.

An address uses the letters a to z, numbers, hyphens and underscores. Capital letters count, so `/News` is another page than `/news`. `/admin`, `/api`, `/health`, `/assets` and `/media` are taken by the CMS.

## Copy a page

In **All pages**, choose **Duplicate** on a row, and give the copy a title and a place. If it has pages below it, tick the box that says so to copy them too. If one of the addresses is taken, nothing is copied.

The copy is an unpublished draft with the same content. It has no schedule, review, history or old addresses of its own. Page fields that link within a copied section lead to the copies. Links in texts and URL fields still lead to the original pages.

## Move or rename a page

1. Open **Page details** and choose **Move or rename…**.
2. Pick the new place. The window lists every page that moves, which of them are live, and what points at them.
3. Administrators see **Move the live pages now, all at once**, already ticked. Untick it to move only the drafts.
4. Choose the button that says how many pages move.

When an editor moves a page, only the drafts move. Visitors see no difference until an administrator opens the same window and chooses **Put the move live**.

Pages below it move along. When the live pages move, only their address changes: other unpublished edits stay in the draft, and schedules and expiries stay as they were.

**Old addresses keep working**, because each live page gets its old address as another address that redirects. Lists and links that pick a page follow it. To undo a move, move the section back.

Submit pages that wait for review again after a move. The front page `/` cannot move.

## Give a page another address

Open **Page details**, then **Route aliases**, and write one address per line, such as `/summer-sale`. Then publish the page. Each one redirects visitors to the page and keeps what follows a `?`, such as a campaign tag. It does not cover the pages below.

An address that another page uses is refused. You need access to an address to add or remove it. To remove one, clear the line and publish. Search engines may remember it for a while.

## Change many pages at once

1. In **All pages**, tick the pages.
2. Choose **Publish**, **Send to review**, **Move**, **Unpublish** or **Delete** above the list. Only administrators publish and delete.
3. Read which pages will change and which are left out, and confirm.

**A page that waits for a scheduled time goes live now** when you publish it here.

Up to 200 pages change in one step. Either all of them change or none do, and a message names the pages that stood in the way. **Publish**, **Send to review** and **Unpublish** take more, 200 at a time. **Stop** or Escape ends that after the current 200, and choosing the button again goes on with the rest.

A page that a filter hides never changes, even if you ticked it before. A move puts each page directly below the new parent, with the pages below it.

With the keyboard, Space ticks a page, and Shift with an arrow key or a click ticks every page on the way. Enter goes to the actions, and Escape unticks everything.

Pages under **Not recorded** were last saved by a push from Git, or before the CMS kept the author of an edit.

## Write the page for a wrong address

Visitors see the page at `/404` when they open an address without a page. In **All pages**, choose **Write your own 404 page**. It is a page like any other, and until it is published visitors see a plain "Page not found". It never shows up in a menu, a list or the sitemap.

If your site is a separate app, it has to [show the page](read-content.md#show-the-404-page).
