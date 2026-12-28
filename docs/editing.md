# Editing and publishing

[Back to README](../README.md)

This page describes every feature in detail. New to the CMS? Start with the [guide for editors](editors.md).

## Editing model

- Pages have a path, template, ordered components, and a draft revision.
- Templates define named regions, the component types each allows, and maximum counts. An empty allowlist permits nothing. Component types can have regions too; see [components inside components](#components-inside-components).
- Component types have typed fields and a renderer. Field types are text, textarea, URL, rich text, media (an image), file (a PDF), yes/no, number, date, select (choose from fixed options), page link, page links, shared item, shared items, and group. A group repeats a set of fields, such as the question and answer of each FAQ entry; editors add, reorder and remove entries. Groups cannot contain groups. A page link, or each of several page links, stores the page itself, not its path, so it follows the page when it moves; the live site links to the page's current published path and shows unpublished targets as plain text. A page cannot be deleted while another draft links to it. Hero, text, callout, and cards renderers ship with this version. Cards render one card per entry of the component's group, linking each card title when its page link is set. Cards definitions from before groups keep rendering one body line, or one top-level rich-text block, per card. External components use a content preview in the CMS and renderer code in your connected app.
- The experience editor renders the page with the same renderer as the public site. Select a component to edit its fields, add allowed components, drag to reorder, or use the move buttons.
- Save draft keeps edits private. Administrators can publish directly. Editors submit new or existing pages for review; reviewers approve and publish or request changes with feedback. Publication snapshots the page, template, and component types together. Later draft or schema edits do not alter that snapshot.
- When the site is an app of your own, publishing sends it a [webhook](headless.md#refresh-your-app-when-content-changes). The page editor then says that the change is on its way, and when the site was told. It never says that the change shows there, because the CMS cannot see when a site has rebuilt. If the webhook fails, the editor gives the reason and when the CMS tries again.
- To publish later, choose **At a specific date and time** in the Publish or Submit for review dialog. See [scheduled publishing](#scheduled-publishing). To take the page offline by itself later, give it an [expiry](#expiry).
- Concurrent page saves return a conflict instead of overwriting another revision. Template and component type changes that would invalidate existing drafts are rejected.

Every page, shared item and screen has its own address, so you can bookmark it, send it to a colleague and use Back and Forward. The address of a page stays the same when the page moves. Someone who may not see what a link opens gets the same message as for a link to nothing. Back asks before it discards unsaved changes.

The sidebar keeps the page tree under Site available while editing. On a site with more than 100 pages, sections start closed. The ones you open, or open a page in, stay open in that browser. A folder icon marks each row that has pages below it. The open page has a pink background, the sections it is in are bold, and a pink line runs beside the pages next to it. While you scroll through a section, its title stays at the top. The folder icon of a closed section turns pink when the open page is in it. Other long titles end after two lines; point at one to read all of it. With the keyboard, Tab reaches the tree once: the up and down arrows move between pages, right opens a section, left closes it, and Enter opens the page. An administrator can make a section list its pages by date, newest first, with a checkbox on its template under System → Templates. A folder with more than 100 pages lists the first 100, a button that shows more, and the page you have open; All pages lists the first 100 and the button. Administrators also see templates, component types and item types under System. Search finds accessible saved pages by title or path, individual components by type name or field text, shared items by name or field text, and administrator-only definitions by name or description. Multiple search words must all match the same result. Write a date as `2026-12-24`, or only its first part, such as `2026-12` for a month. A search that matches more than 100 components lists the first 100, by page path, and says how many there are. A component result opens that page with its properties selected; navigation asks before discarding unsaved edits. Search does not include unsaved changes or older published snapshots.

## Components inside components

Give a component type regions of its own when editors should choose what goes inside it, such as anything in a tab, an accordion section, a carousel slide or a card. When every entry has the same plain fields, such as a question and an answer, a **Group** field is simpler.

An administrator opens System → Component types, chooses **Add region** and ticks what the region allows. An accordion, for example, takes two component types: Accordion, with a region that allows only Accordion section, and Accordion section, with a region that allows text, images or anything else. Your app has to render those regions, so [update it first](headless.md#components-inside-components).

- **Adding.** On the page, click the box in an empty region, or select a component and choose **+ Add**. In **Form**, each component shows its regions below its name.
- **Moving.** Drag a component by its name into, between and out of regions that allow it and have room. While you drag, rest on a closed accordion section to open it. To drop something before or after a component instead of inside it, aim for its top or bottom edge.
- **Selecting the outer component.** The toolbar starts with the component around the selected one, such as **‹ Accordion section**. Click it to go one level out. The bar below the page shows the whole path, such as **Accordion › Accordion section › Text**; click a step to select it.
- **Removing, hiding and unpublishing** a component include everything inside it. Showing it again brings back what is inside.

Components nest at most five levels deep. Each level has its own color, the same in **Form**, in the path below the page and on the outline of the selected component. While you drag, the color of the line or box shows which level the component will land on.

## Choose pages and shared items

A field that links to a page, or to several, opens a window that searches titles and paths. The newest pages come first: by the first date field that has a value, such as an article's date, and otherwise by when the draft was last saved. The menu beside the search narrows the list to one template. In a field for several pages, such as the teasers on a front page, choose them in the order they should appear, or change the order on the right. Fields for shared items work the same way.

A group whose entries each link to a page, such as cards, has **Add several pages** below it. It adds one entry for each page you choose.

The keyboard does all of it: type to search, move with the up and down arrows, and press Enter to choose. With several pages, Alt and an arrow moves the marked page up or down among the chosen ones, and Ctrl+Enter, or Cmd+Enter on a Mac, finishes.

To offer only some pages, such as articles, an administrator ticks their templates on the field, under System → Templates, Component types or Item types. A page that was chosen before stays chosen.

## Shared content

Use **Shared content** for anything several pages show: a teacher, a location, a category, a promotion or the site footer. Change it once and every page follows.

An administrator first creates an item type under System → Item types and gives it fields. To use the items on pages, add a **Shared item** or **Shared items** field to a template or component type and tick the types it accepts. Editors then choose existing items in that field, or create new ones there.

- **Drafts.** Every member can edit any item, whatever their page grants, because items have no path. Saving changes nothing on the site.
- **Publishing.** Administrators publish directly; everyone else submits for review. The dialog first lists the live pages that will change. They all change at once, without being published again. Items are published now, not on a schedule, and have no expiry.
- **Items that are not live.** A page can use an item before it is live. Readers don't see the item until it is published. The page's Publish dialog names such items.
- **Where it is used.** Each item lists the live pages that show it, and below them the pages it is planned for: scheduled pages with their time, then drafts without one. Open a magazine issue this way to see what is in it before it is out.
- **Unpublishing.** Reviewers and administrators can take an item off every page at once. The pages stay live and keep the reference, so publishing the item brings it back.
- **Deleting.** An item cannot be deleted while a page or another item uses it, in a draft, a pending review, a schedule or live. The message names where.
- **History.** Each item shows when it was published, reviewed and unpublished, and by whom, and earlier versions can be restored into the draft. A page's history shows shared items as they are today.

When your app shows shared text on a page, you can click it and edit it there. It saves to the item, not the page, and still has to be published as an item.

## Light and dark

The admin follows your device's light or dark setting. To override it, open **Account** and choose **Light** or **Dark** under **Appearance**. The choice is saved in that browser, applies to the sign-in screen too, and does not change the public site.

## Media

Open **Media** in the sidebar to see every uploaded image and PDF. The folders are on the left, each with its number of files, those in the folders below it included. Open one to see its folders and files. The first six folders are above the files, and **Show all … folders** shows the rest. The path above the files leads back up, and the address in the browser names the folder, so links and Back work. **All files** lists everything with the newest first, and **Not in a folder** lists what nobody has sorted yet.

**Upload to …** puts files in the folder that is open. You can also drop files from your computer on any folder. Baddiecore takes PDFs and PNG, JPEG, GIF, WebP or AVIF images up to 10 MB each. PNG and JPEG images become WebP when you upload them, and lose what the camera wrote into them, such as the place. **The uploaded file itself is not kept.** See [how images are stored](settings.md#how-images-are-stored). The server checks each file's contents, not its name or type, and rejects other files such as SVG, video or Word documents.

To move files, tick them and drag them to a folder, or choose **Move to…** and type a part of the folder's name. A name that no folder has makes a new one. **Undo** puts the files back. **New folder** makes a folder inside the one that is open. The server saves a folder once it has a file, so others do not see an empty one, and it is gone when you reload the page. A folder's path has up to 80 characters, with the folders above it.

The search looks at names, alt text and folders, in the open folder and those below it, and shows what it finds by folder. **Show in folder** opens the folder of a file.

With the keyboard, Tab reaches the folders once and the files once, and the arrow keys move between them. Space selects a file, Shift and an arrow select more, Ctrl+A or ⌘A selects all, and Enter goes to the actions for the files. Escape goes back.

When one image is selected, type a description in **Alt text** for screen readers and for when images do not load; it saves when you leave the field. Images without one say so. Every member can upload, describe and move media, but editors cannot change the alt text or folder of a file that a page outside their paths uses or links to. When they move several files, those stay behind and are named. Only administrators can delete media, and only while no page, shared item, scheduled publication or pending review uses it or links to it. Otherwise the error names the pages and items that still do. Uploaded files never change; to replace one, upload a new file and choose it where the old one was used.

To place an image, select a component with a media field and choose **Choose media**. The picker shows the same folders as the library, opens at the folder of the current image, and can upload into the folder that is open; uploading one image selects it. It leaves out PDFs, because a media field and the social image hold only images. **Remove** clears the field. New installations give the Hero component an optional **Image** field. To add images elsewhere, administrators add a field with Type **Media** in **System → Component types**; the hero, text and callout renderers display a media field named `image`. An administrator can also set the field's **Display size**: a width in pixels, and a height to crop every image to the same shape. Without one, an image is shown as large as it fits. A media field stores the image's ID, and saving rejects IDs that are not in the library. Published pages list the images they use, with their alt text at the time of publication.

### Offer a PDF for download

Visitors who follow a link to a PDF download it under its filename; it does not open inside the site. There are two ways to add one:

- **In text:** select the words in a rich-text field, click **Link**, choose **PDF**, then **Choose file**. The picker can also upload.
- **In a field of its own:** choose **Choose file** in a file field. Administrators add one with Type **File** in **System → Component types**, on a template or on an item type. On the built-in site, the hero, text and callout renderers show a file field named `file`; your own frontend shows whichever fields it renders.

Rename the file before you upload it if visitors should see another name. Upload a new version as a new file and update the links. A PDF is public as soon as it is uploaded, to anyone who has its address, even before a page links to it.

## Configure rich text

Rich-text fields use the bundled Tiptap editor with formatting, links, lists, undo and redo. New installations use rich text for the Hero, Text, and Callout body fields. Existing definitions stay unchanged. In **System → Component types**, select one, set a field's Type to **Rich text**, then save. Existing plain copy remains literal text and becomes a JSON document on the next edit. Strings starting with `{` are reserved for JSON documents in rich-text fields; wrap such literal copy in a paragraph document before switching its field type.

Each rich-text field has checkboxes for bold, italic, underline, strikethrough, headings, bullet lists, numbered lists, quotes, links, and tables. All are enabled by default. Clear every checkbox for a paragraph-only editor. To put a picture in the middle of a text, place the cursor where it should go and choose **Split**. The text after the cursor moves to a component of its own, and **+ Add** puts something in between. Text from Word and Google Docs keeps its headings, lists, links, bold and italic. Its blank lines are left out, and a first-level heading becomes the large heading. Disabled options also disable shortcuts and pasted formatting; server validation rejects them in API, CLI, and package writes. Remove formatting from existing drafts before disabling the option. The CMS rejects settings changes that would invalidate a draft rather than silently stripping its content.

The toolbar groups formatting icons, lists, links, and history. Hover a button for its label. **Text style** switches between Paragraph, Heading 2, and Heading 3. To add or edit a link, select text and click **Link**, or press Ctrl+K (⌘K on a Mac). The same form opens for text you edit on the page. Choose **Site link** and **Choose page** to pick a page you can access, or **Type a path** for a route such as `/about#team`. When no page you can see has the path you type, there or in a URL field, a notice below it says so. You can still save it, because your site may have pages that the CMS does not know. Unpublished pages are marked in the picker. Choose **PDF** to link to a [file in the media library](#offer-a-pdf-for-download). Choose **External link** to enter a full HTTP(S) URL, an email address, or a phone number as `tel:+4512345678`. An email address opens the reader's mail program. A URL field takes the same, with `mailto:` before an email address. Apply saves the destination; Remove link keeps the text. Escape or Cancel discards pending link changes. A link to a page of the site follows that page when it moves, and shows as plain text while the page is not published. Links made before this version hold only a path: open the link and choose **Apply link** once, or add a [route alias](#route-aliases) when the page moves. Links open in the same tab unless you tick **Open in a new tab**.

### Tables in a text

Click **Table** in the toolbar to add a table with a header row. Tables come from Word, Google Docs, Excel and web pages too: copy and paste them. While the cursor is in a table, a second row of buttons adds and deletes rows and columns, and turns **Header row** and **Header column** on or off. **Striped rows** gives every other row a slightly darker background, which helps readers follow a wide table. Your site decides the color. Keep a header on when the first row or column names the others, because screen readers read it out with each cell.

| Key | What it does |
| --- | --- |
| Tab, Shift+Tab | Goes to the next or previous cell. Tab in the last cell adds a row |
| Arrow keys | Go from cell to cell at the edge of a text, and out of the table. With Shift, they select cells |
| Ctrl+Enter, on a Mac ⌘+Enter | Adds a row below |
| Ctrl+Shift+Enter, on a Mac ⌘+Shift+Enter | Adds a column to the right |
| Ctrl+Shift+Backspace, on a Mac ⌘+Shift+Backspace | Deletes the row |
| Alt+F10 | Goes to the table's buttons, and to the toolbar outside a table. Escape goes back |

A cell holds paragraphs, lists, links and bold or italic text. Tables have no merged cells, no colors and no tables inside them. When you paste one that does, its text stays and a message says what changed: merged cells are split with the text in the first one, colors are left out, and a table inside a table becomes one line per row, with ` | ` between its cells. A table that only arranges text on a page, such as a newsletter, becomes paragraphs. A first row in bold becomes the header row. On a phone, a table that is too wide scrolls sideways.

Fields that have a list of allowed formatting from before this version do not allow tables until an administrator turns on **Table** in the field's rich text options. A field with a site icon has such a list.

**Your own site needs the kit of this version to show tables.** With older kit files, visitors see the text without its tables. The page editor says so when a page has a table, and lets you change that text only under **Form**.

Use **Add site icon** to register an icon's stable ID, readable label, and image URL. Editors then choose it from **Site icon**. Images can be SVG or raster files already hosted on your site, using a root-relative path or an HTTP(S) URL. SVG loads as an image, never inline executable markup. The CMS does not upload files, accept raw SVG, or load icon scripts. Removing an icon used by a draft is rejected. Icon URLs and labels are part of published definitions; keep the referenced image files available and version their URLs when changing the images themselves.

Options live on the field definition, so they also work through component registration and Git/YAML imports. For example:

```json
{
  "name": "body",
  "label": "Body",
  "kind": "richtext",
  "required": true,
  "richtext": {
    "features": ["bold", "italic", "bullet_list", "link"],
    "icons": [{"id": "brand-star", "label": "Brand star", "src": "/assets/icons/star.svg"}]
  }
}
```

A component's rich-text fields remain strings. A rich-text value is a serialized Tiptap document, for example `{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Hello","marks":[{"type":"bold"}]}]}]}`. Supported nodes are `doc`, `paragraph`, `text`, `hardBreak`, `heading` at levels 2 and 3, `bulletList`, `orderedList`, `listItem`, `blockquote`, `table` with `tableRow`, `tableHeader` and `tableCell`, and `icon` with `attrs: {id}`. A table stands directly in `doc`, its `attrs: {striped: true}` shades every other row, its rows have the same number of cells, and a cell holds paragraphs and lists. Supported marks are `bold`, `italic`, `underline`, `strike`, and `link` with a safe `href`. An empty document does not satisfy a required field. Nested content is limited to 20 levels.

The shared renderer displays rich text in draft previews, reviews, and public pages without injecting HTML. Titles and button labels render formatting inline; body and external fields support block formatting. Headless apps must parse the JSON and render supported nodes and marks themselves. Resolve icons through the field's captured configuration, escape text, and validate URLs. Published snapshots retain the document and its field options until republished. To add a different node or mark in a source fork, update `src/richtext.rs`, `web/src/admin/RichTextEditor.tsx`, and `web/src/components/RichText.tsx` together.

## Page paths and moves

**New page** suggests the URL segment from the title, with æ, ø and å as `ae`, `oe` and `aa`, and adds a number when the parent already has a page there. **Parent** lists the sections of the site: paths with pages below them, and other pages of the same templates. **Another page** searches the rest. The template starts as the one most pages in that section have, so an article in a section of articles is a title and a click.

A field can start with a value. An administrator opens it under System → Templates, Component types or Item types and sets **Starts as**: a text, URL, number, yes/no or choice, or for a date the day the content is created. New pages, components, shared items and entries get it, and existing ones stay as they are.

Choose a parent and a URL segment when creating or moving a page. `/about/team` belongs under `/about`; paths are the hierarchy, with no separate parent IDs. Missing intermediate pages appear as folders, so existing nested URLs still work. Renaming or moving a page moves every descendant draft URL in one transaction and increments their revisions. A stale editor must reload before saving. The root page `/` cannot move, and a page with pages below it cannot be deleted until those are moved or deleted.

To move or rename a page, open **Page details** and choose **Move or rename…**. Pick the new place, and the dialog lists every page that moves, which of them are live, and the lists, links and shared items that point at them. Nothing changes until you confirm. If someone adds, moves or deletes a page there meanwhile, the move stops and you check it again. Colleagues can keep editing.

Administrators choose whether **the live pages move now**. Then every live page in the section changes address at the same moment, and nothing else about it changes: other unpublished edits stay in the draft, and schedules and expiries stay as they were. Without it, or when an editor moves the section, only the drafts move and visitors see no difference. An administrator can put that move live later from the same dialog.

**Old addresses keep working.** Each live page gets its old address as a [route alias](#route-aliases) when it moves, so visitors are redirected. Lists, page links and links in text that pick a page follow it. Typed addresses stay as they are and redirect. To undo a move, move the section back; the addresses it had in between then redirect to the old ones. Another page can use an old address once you remove the alias and publish. Pages waiting for review must be submitted again after a move.

Paths use ASCII letters, numbers, hyphens, underscores, and slash-separated segments, up to 2048 bytes. Paths are case-sensitive. `/admin`, `/api`, `/health`, `/assets`, and `/media` are reserved. Rules in this version govern placement, counts, required fields, and field types, not personalization.

## Duplicate a page

In **All pages**, choose **Duplicate** on a row. Give the copy a title, a parent and a URL segment. When the page has pages below it, tick **Also duplicate the pages below it** to copy the whole section, each page to the same place below the copy. Either everything is copied or, when one path is taken, nothing is.

The copy holds the saved draft: template, components, hidden ones included, page fields and search details. It is not published, and has no aliases, schedule, review or history of its own. Shared items stay shared. In a copied section, page links between its pages lead to the copies; links in rich text and URL fields store paths, so they still lead to the original pages. Editors can duplicate pages they can open, to paths they can edit.

## Find and change many pages at once

**All pages** can show only the pages with a status, in a section, last edited by one person, or edited between two dates. Filters combine, and stay set while you open a page and come back.

Tick pages and choose **Publish**, **Send to review**, **Move**, **Unpublish** or **Delete** above the list. A dialog names every page that would change and what it leaves out, such as pages that are already published. Then all of them change or none do, and an error names each page that stood in the way. Up to 200 pages change in one step. **Publish**, **Send to review** and **Unpublish** also take more, such as every draft of an imported site, and go through them 200 at a time. **Stop** or Escape ends that after the current 200, and the pages already done stay that way. If a step fails, choose the button again to go on with the pages that are left. A page that a filter hides is never changed, even if you ticked it before.

With the keyboard, Space ticks a page, the arrow keys go up and down, and Shift with an arrow key or a click ticks every page on the way. Enter goes to the actions, and Escape unticks everything. The dialogs start on **Cancel** or on the choice you have to make, so pressing Enter twice changes nothing.

A move puts each page directly below the new parent, with the pages below it. Only administrators publish and delete. The author of an edit is recorded from this version on; pages last saved before that, or by a push from Git, are under **Not recorded**.

## Delete and restore

Only administrators delete. **Delete** in the page editor or on a shared item moves it to the **Trash** in the sidebar. Nothing leaves the trash by itself.

- **Its address.** The page and its aliases go offline at once, and other pages can use those paths.
- **What refers to it.** A page or item cannot be deleted while another draft uses it, so nothing breaks. The message names where. In the page editor, pages below a page must be moved or deleted first. **Delete** in [All pages](#find-and-change-many-pages-at-once) takes them along, and links between them do not stop it.
- **Schedules, expiry and reviews** end. They do not come back, so a restored page never goes live by itself.

Choose **Restore** to bring it back as an unpublished draft with its history. If another page took its path, choose a new one. When pages below it were deleted too, one checkbox restores the whole section with its links between pages. The dialog says what cannot come back, such as an alias that is in use, a link to a page that is gone, or a component that the template no longer allows. That content is gone for good once you restore. To keep it, first restore the page it links to, or let the template allow the component again.

**Delete permanently** and **Empty trash** also delete the history, and cannot be undone. A template, type, image or PDF that something in the trash uses cannot be deleted until you delete that permanently. A push from Git can still delete a template or type; push it again before you restore a page that needs it.

## Write the 404 page

The page at `/404` is what visitors see at an address without a page. In **All pages**, choose **Write your own 404 page**, or create a page with the segment `404` under `/`. It is a page like any other, so it has drafts, review, history and an expiry. While it is not published, visitors see a plain "Page not found".

The address in the browser stays as the visitor typed it, and the server still answers 404, also at `/404` itself. The sitemap, `/api/headless/pages` and `/api/headless/query` leave the page out, so it never shows up in a menu or list. [Your own app](headless.md#show-the-404-page) can show it too.

## Route aliases

To give a page a shorter or friendlier entry URL, open Page details → Route aliases and enter one absolute path per line, such as `/summer-sale`. Save and publish, or submit for review. Each alias then sends a server-side `301 Moved Permanently` redirect to the page's published path, preserving query parameters. The original page path remains canonical and appears in the browser after the redirect. Aliases are exact paths and do not redirect descendants. Paths already used by other pages or aliases are rejected; editors need grants for alias paths they add or remove.

Alias edits stay private until publication. Moving and republishing a page updates its alias targets without redirect chains. A move adds the old address as an alias by itself. Clear an alias and publish to remove its live redirect; deleting the page removes all its aliases. Search engines may remember a redirect for a while. Aliases also travel in [content packages](#move-content-pages-between-installations). Headless consumers receive aliases in published Page JSON and must implement redirects on their own frontend host.

## Search and sharing

Open Search and sharing in the page editor to set the SEO title, meta description and social image. The social image comes from the media library, and its alt text becomes the preview's image description. An empty SEO title uses the page title. Like content, these fields go live only when the page is published, and they go through review.

The server writes them into the page's HTML head, with a canonical link to the published path, so search engines and link previews see them without running scripts. Pages that are not published answer with a real 404. `/sitemap.xml` lists every published page that is for everyone, and `/robots.txt` points to it. Set `BADDIE_ORIGIN` so these absolute links use your public domain. All of this is for the built-in site; [your own app](headless.md#keep-pages-off-the-cmss-own-address) writes its own head and sitemap.

## Pages for members only

A page is for everyone unless you choose otherwise. To keep one for signed-in members, set **Who can read this page** to **Members only** at the top of the page editor, then publish or submit for review. Like all content, the choice counts once it is published. Until then the badge says **Public until published**.

- **Where you see it.** A lock marks the page in the page tree once visitors cannot read it, and **Members only** shows in the page list, the editor and the review.
- **New pages below it** start as members only too. Existing pages keep their own setting, so check each page below when you close a whole section. Moving a page does not change it either. A copy has the setting of its original, and a page that comes back from the trash has the one it had.
- **Opening it again** is the same choice the other way. The publish dialog and the review warn that everyone will be able to read the page.
- **Your own site does the sign-in.** Baddiecore gives the page only to a site that asks for member content. See [Show pages to members only](headless.md#show-pages-to-members-only). The built-in site has no sign-in for members, so there the page does not exist for anyone.
- **Files are set separately.** Anyone who has the address of an image can open it, also when only this page shows it. The same goes for a PDF, unless you [keep the PDF for members](#keep-a-pdf-for-members) too.

The page is gone from the site's address, its old addresses, the sitemap, listings and links from other pages. Links to it on public pages show as plain text to everyone else. That includes links typed as a path, but not a full `https://` address or the words that you write.

If you go back to an older version of Baddiecore, which does not know this setting, these pages stay closed: that version cannot find them on the site, and it fails with an error when someone or a schedule tries to publish one. Its edits keep the setting, and the pages work again after you upgrade. It cannot delete such a page, and does not list one that is in the trash. Two cases are different. A copy that someone makes there is an unpublished draft for everyone. If you have set a page to **Everyone** but not published that yet, the older version treats the page as public, so a publication there, also one that was scheduled for members, is for everyone.

A content package says whom each page is for. If a package does not say it, because it was made before this setting or by hand, a page that you already have, also one in the trash, keeps its setting, and a new page gets the setting of the nearest page above it. The same goes for who sees a component: what a package does not say stays as it is. Version 0.1.0 refuses packages that this version exports.

### Pages for certain members

An administrator can name groups of members under **Organization** > **Member groups**, such as Students or Public employees. Then choose **Certain member groups** under **Who can read this page**, and tick the groups. A member who is in one of them can read the page. For other members it does not exist, just as for visitors who are not signed in.

**Your own site knows who is in which group.** Baddiecore only knows the names, so agree on them, and on their IDs, with the people who run your site. A group cannot be removed while a page or file is for it, also one in the trash.

### Different versions of a component

A page can show one visitor something else than another. Select a component and choose **Who sees this component**: everyone, visitors who are not signed in, all members, or certain member groups. Anyone else does not get it at all.

To show others something in its place, choose **Add a version for other visitors**. That adds a copy for you to change, above the versions for all members and for everyone else. **A visitor gets only the first version, from the top, that is for them.** So put the most specific one first, such as Students, then All members, then the one for everyone else. The editor says when nobody gets a version because the ones above it take all its visitors. What is inside a component is not copied with it.

- All versions of a component stay in the same region, and count as one towards its limit.
- The component list says who sees each version, and the canvas shows them all until you choose a visitor under [Preview as](#preview-as-a-visitor).
- In the page tree and under **All pages**, a page for everyone that has such components is marked **Parts for certain visitors**.
- The built-in site always shows the version for visitors who are not signed in.
- The title, page fields and search description of a page are the same for everyone who can read it.

**Going back to version 0.1.0** needs [the backup from before the upgrade](backup.md#go-back-after-a-failed-upgrade) once you use groups or versions, because that version does not know them. With the newer content:

- Visitors who are not signed in still see only what is for them.
- On a page for all members, **every member gets all versions of a component**, also the ones for certain groups.
- A page for certain groups counts as one for all members, so publishing it there opens it to all of them. While one is live, member pages and lists fail with an error.
- The admin does not open while a page for everyone has components that not everyone sees.
- The trash does not list pages that use groups or versions. They are there again after you upgrade.

### Preview as a visitor

**Preview as** above the page shows it as someone who is not signed in, as a member in no group, or as a member of a group such as Students. Choose **Several groups…** for someone who is in more than one. If that visitor cannot read the page, the editor says so. Choose **All versions** to edit on the page again.

**Preview in app** has the same choice, and the link it makes shows the page as that visitor. **Anyone who has the link sees what that visitor would see**, for one hour, also what is only for members. They cannot change the link to see it as somebody else.

**Reviews** has the choice too. It starts with someone who can read the page, and for a shared item with someone who gets it there. When you go to a change that this visitor does not get, it switches to one who does.

Your choice only changes what you see. Visitors get what is published for them.

### Keep a PDF for members

Select one or more PDFs in **Media** and choose **Who can open…**. A lock marks a PDF that is not for everyone. Images are always public.

- **It counts at once**, without publishing, on every page that links to the file. Its public address stops working.
- **Only reviewers and administrators can open a PDF to more people**, such as everyone, all members or one more group. Editors can close a PDF, or take a group away, unless a page outside their paths uses it.
- **Copies stay out there.** A browser or another server that already has the file can keep it for up to a year. For a secret, upload the PDF again, close the new one before you link to it, and delete the old one.
- **Your own site passes the file on** after it has checked the sign-in, so ask the people who run it first. In a file field, the built-in site shows only the name of the file.
- **The name is not secret.** It shows on every page that links to the file.

## Membership and review

Administrators manage membership and groups, edit schemas, delete pages, and publish directly. Reviewers can edit all pages and decide submissions, but cannot manage membership, change schemas, delete pages, or bypass review through direct publish. Editors can read, create, edit, move, and submit drafts only inside their individual or group path grants. All members can read component types and templates for authoring.

A grant for `/news` covers `/news` and `/news/story`, not `/newspaper`. Grants are case-sensitive and remain tied to paths when pages move. `/` covers everything. Editors with no grants see no drafts. A move requires access to the old and new paths of the page and every descendant; a denied move changes nothing. Membership changes take effect on the next operation without signing in again. Removing a member also deletes their password and ends their sessions. Local authorization and data changes share a database transaction. Once a local administrator exists, the API prevents removing the last one. See [authentication](authentication.md) for initial access and administrator recovery.

Use **Submit for review** in the page editor or on a shared item, and write a message to the reviewer if there is something to know or check. **Reviews** then shows the page exactly as it was submitted, in your site's own design when your app has a [preview route](headless.md#edit-on-the-page). A submitted shared item shows on a live page that uses it. The panel beside the page lists the fields that the page may not show, such as a summary or a picture for listings, and **All fields** lists every field of every component.

A component added on the page starts with the names of its required fields as text, so that you can see it. The submit and publish dialogs, and the review, name any of that text that nobody has replaced. It is a warning and stops nothing. When a component needs something that cannot start as text, such as a date, a picture or an author, its settings open at that field. The component is saved and appears on the page once the field is filled in.

**Changes** lists what differs from the version that is live: the page's own fields, its components, and the words in each. New words are marked, and words that are gone are struck through. On the page, components that changed have a pink outline. **Live now** shows the page as readers see it today, at the same change. A submitted shared item is compared with its own live version.

An open admin tells reviewers about new submissions, and editors about decisions on theirs, within 15 seconds. The browser tab shows how many. A submission that you are reading stays as it is when someone submits a newer version; the panel then offers to open that one. To hear about reviews in Microsoft Teams or another chat, ask whoever runs the server to [connect one](headless.md#tell-a-chat-about-reviews).

You can review without a mouse. After a decision, the screen says what happened and stays there until you open the next submission, so a second click never approves a page you have not seen:

| Key | What it does |
| --- | --- |
| J, K | Next and previous submission. After a decision, Enter also opens the next one |
| Page Down, Page Up | Scroll the page |
| N, P | Next and previous change |
| L | The live version, and back to the submission |
| F | All fields, and back to the page |
| A, then Enter | Approve |
| R | Write feedback. Ctrl+Enter or ⌘+Enter then asks for changes |
| E | Open the current draft |

Feedback appears in the work queue, Reviews and the page editor. Each submission replaces the previous review for that page and gets a unique submission ID. Approval checks that ID, pending status, revision, full draft content, template, and used component types under the database lock. Any mismatch returns 409 and requires resubmission. When the draft was saved after it was submitted, Reviews says so in place of the decision, and the work queue lists it as a draft. This also catches package installs, CLI imports, subtree moves, schema edits, and replacement submissions at the same revision. Request changes requires nonempty feedback. Approval publishes immediately, unless the submission requested a later time; then approval schedules it. Administrators and reviewers may approve their own submissions; this skeleton does not enforce separation of duties. Every submission and decision stays in the page's [history](#history-and-restore), so earlier reviews remain visible after a resubmission replaces them.

## Scheduled publishing

Use scheduling when a page should go live while nobody is at a computer, such as during a holiday. In the page editor, choose **Publish**, then **At a specific date and time**, and pick a date and time. Times use your browser's time zone, which the dialog shows. Times skipped by a daylight-saving change are rejected; during the repeated autumn hour, the first occurrence is used. The saved revision is snapshotted at once, exactly as publishing would, and goes live at that time. Edits you save afterwards stay in the draft and are not included; schedule again to include them.

Editors choose a time in **Submit for review**. Reviewers see the requested time; approving before it schedules the submission, and approving after it publishes immediately.

Scheduled pages show their time in the page tree and at the top of the editor. Administrators and reviewers can cancel a schedule there, and administrators can change its time. The Publish dialog then starts at the time already set, and scheduling again includes your later changes. Publishing a page now replaces its schedule, and each page has at most one. The server checks for due pages every 15 seconds, so publication can be up to 15 seconds late, or later if the server was stopped at the time; it then catches up on start. If publication fails, for example because another page was published at the same path, or another page's draft took one of its paths or aliases meanwhile, the editor shows the reason and the schedule waits until you dismiss it or schedule again.

## Expiry

Give a page an expiry when it should go offline by itself, such as a campaign or a job post. Choose the time under **When should it expire?** in the Publish or Submit for review dialog. For a page that is already live, choose **Unpublish**, then **At a specific date and time**. Times work as for [scheduled publishing](#scheduled-publishing): they use your browser's time zone, colleagues elsewhere see the same moment in theirs, and the page can stay up to 15 seconds longer.

The expiry shows at the top of the page editor, in the page tree and under **Upcoming** in the work queue. Anyone who can unpublish the page can also set its expiry or bring it forward. Only administrators and reviewers can postpone or remove it, because that keeps content online longer than was approved. Editors can ask for a later time through **Submit for review**.

At that time the page goes offline as if someone had chosen Unpublish: aliases stop working, the draft and child pages stay, and your app gets the same webhook. What happens to the expiry until then:

- **Editing, moving or restoring** changes only the draft, so the live page keeps its expiry.
- **Publishing again** keeps it, unless you choose another time. So a small correction never makes a campaign page permanent.
- **Unpublishing by hand** removes it. Publish the page again and it has no expiry.
- **A scheduled publication** has its own time. If the live version expires first, the page is offline until the scheduled version goes live, and that version starts without the old expiry.
- **A stopped server** catches up when it starts. A page whose expiry passed meanwhile goes offline, and a scheduled version whose publish time and expiry both passed is never shown.

If a submission asks for an expiry that passes before anyone approves it, it can no longer be approved. Request changes, so it can be submitted with a new time.

## History and restore

Choose **History** at the top of the page editor to see what happened to the page, newest first: every publication, whether published directly, on schedule or on approval, every submission, approval and request for changes, every time the page went offline, and every change to its expiry, each with the member and time. A page that expired shows the member who set the expiry. Requests for changes show their feedback.

Choose **View** on a publication to see exactly what went live, with the template and component types of that time. When your app has a preview route, the version shows on your own site; otherwise the CMS draws it. Shared items show as they are today. Links to other pages point where those pages are published today, as on the live site. **Restore into draft** copies that version's title, template, page fields, components and search details (SEO title, description and image) into the draft. The page path, the aliases and who can read the page stay as they are. Under **Edit on page** the draft saves by itself, and **Undo** takes the restore back; under **Form** you save it. Readers see nothing of it until you publish, schedule or submit for review as usual, under your normal permissions. Saving checks the restored components against today's definitions, so a version that used a since-removed component type, field or image must be adjusted first. History does not keep images from being deleted. Components that were hidden at the time were not published, so they are not part of the version.

The history keeps every entry for as long as the page exists, also in the trash. Deleting it permanently deletes its history. Hiding a component is not recorded. Members see entries only for paths they can access, so an editor whose page moved into their grants does not see publications from paths outside them.

## Preview in your app

If your site is rendered by a separate app, choose **Preview in app** in the page editor to see the draft there before it goes live. The CMS saves your changes first. When your app is set up for it, **Open preview** opens the page in your app; otherwise copy the token into your app's preview screen. The link works for one hour and shows each later save when you reload. See [Preview drafts in your app](headless.md#preview-drafts-in-your-app) to set it up. When your app has a preview route, the page editor opens on your app itself: click text to type in it, drag a component by its name to move it, and use the toolbar on a component to change its image, add or remove one, or open its settings. These edits save to the draft by themselves, and nothing goes live until you publish. Undo works until you leave the page. **Form** shows the same draft as fields. See [Edit on the page](headless.md#edit-on-the-page).

## Unpublishing

Any member who can edit a page can take it offline. Choose **Unpublish** in the page editor and confirm. The page and its aliases stop working at once, and any scheduled publication is cancelled. To do it later, choose a time in the same dialog; see [Expiry](#expiry). The draft stays, including unsaved edits, so you can publish it again later. Child pages stay published.

To take one component off the live page, save the draft, then choose **Unpublish component** on it. The component, with everything inside it, disappears from the live site at once and is marked **Hidden** in the editor, where it stays editable and shows dimmed in the preview. Hidden components are left out of every later publication and review. To bring a component back, choose **Show on live site**, save, then publish or submit for review.

## Move content pages between installations

Content pages don't go into Git. To move pages between installations, for example from a local instance to test or production, use content packages in `/admin`:

1. In **Pages**, choose **Export** on a row. You download a zip with that page, all pages below it, and the templates, component types and shared items they use. The `/` row exports the whole site, with every shared item.
2. Share the zip however you like.
3. On the target installation, choose **Import package** and upload the zip.

Installed pages and shared items are drafts; review and publish them as usual. Both keep their IDs, so installing a newer package updates them with a new draft revision. Templates, component types and item types missing on the target are added, and existing ones are left unchanged. Deliver definition changes [through Git](content-cli.md) first. The zip uses the same YAML format as the Git export, with a `pages/` directory added. If the pages don't fit the target's definitions, or a different page already uses one of their paths, nothing is installed and the error explains why. Packages in the browser are limited to the 1 MiB upload size, which holds a lot of text, and do not carry media, whose IDs differ between installations. To move a larger branch, or one with its images and PDFs, use the [command line](content-cli.md#move-content-with-its-media). Installing pages that use or link to an image or PDF missing on the target fails and names the field, so remove those before you export and choose them again in the installed drafts. Only administrators can export or import packages.
