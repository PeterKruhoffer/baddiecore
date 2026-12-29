# Text, tables and components

[Back to README](../README.md)

This page is for editors who know [the basics](editors.md) and want to do more with the content of a page.

## Format a text

Hover a button in the toolbar for its name. **Text style** switches between Paragraph, Heading 2 and Heading 3. If a button is missing, an administrator has [turned that formatting off](templates.md#choose-the-formatting-of-a-text) for the field.

Text from Word and Google Docs keeps its headings, lists, links, bold and italic. Blank lines are left out, and a first-level heading becomes the large heading.

To put a picture in the middle of a text, place the cursor where it should go and choose **Split**. The text after the cursor moves to a component of its own, and **+ Add** puts something in between.

## Add a link

Select the words and choose **Link**, or press Ctrl+K (⌘K on a Mac). Then choose where it leads:

- **Site link** and **Choose page** for a page. The link follows the page when it moves, and shows as plain text while the page is not published.
- **Type a path** for a place on your site that is not a page in the CMS, or a part of a page, such as `/about#team`. A notice says when no page you can see has that path. You can still save it.
- **PDF** for a [file in the media library](images-and-pdfs.md#offer-a-pdf-for-download).
- **External link** for a full web address, an email address, or a phone number such as `tel:+4512345678`.

**Apply** keeps the link, **Remove link** keeps only the words, and Escape changes nothing. Links open in the same tab unless you tick **Open in a new tab**.

A URL field takes the same addresses, with `mailto:` before an email address.

If an old link does not follow a page that moved, it holds only a path. Open it and choose **Apply link** once.

## Add a table

Choose **Table** in the toolbar, or copy a table from Word, Google Docs, Excel or a web page and paste it. While the cursor is in a table, a second row of buttons adds and deletes rows and columns.

- Keep **Header row** or **Header column** on when the first row or column names the others. Screen readers read it out with each cell.
- **Striped rows** makes a wide table easier to follow. Your site decides the color.

| Key | What it does |
| --- | --- |
| Tab, Shift+Tab | Goes to the next or previous cell. Tab in the last cell adds a row |
| Arrow keys | Go from cell to cell at the edge of a text, and out of the table. With Shift, they select cells |
| Ctrl+Enter, on a Mac ⌘+Enter | Adds a row below |
| Ctrl+Shift+Enter, on a Mac ⌘+Shift+Enter | Adds a column to the right |
| Ctrl+Shift+Backspace, on a Mac ⌘+Shift+Backspace | Deletes the row |
| Alt+F10 | Goes to the table's buttons, and to the toolbar outside a table. Escape goes back |

A cell holds paragraphs, lists, links and bold or italic text. When you paste a table with something else in it, the text stays and a message says what changed:

- Merged cells are split, with the text in the first one.
- Colors are left out.
- A table inside a table becomes one line per row, with ` | ` between its cells.
- A table that only arranges text, as in a newsletter, becomes paragraphs.

If you can change a text with a table only under **Form**, your site cannot show tables yet. Visitors then see the text without them. Ask the people who build the site to [update it](kit.md#tables).

## Arrange components

Drag a component by its name, or use the arrows on it. Some components hold others, such as an accordion with sections:

- **To add something inside,** click the box in an empty region, or select a component and choose **+ Add**. Under **Form**, each component shows its regions below its name.
- **To move something in or out,** drag it by its name. Rest on a closed accordion section to open it. Aim for the top or bottom edge of a component to land before or after it instead of inside.
- **To select the outer component,** click its name at the start of the toolbar, such as **‹ Accordion section**, or a step in the path below the page.

Each level has its own color in **Form**, in the path and on the outline. While you drag, the color of the line shows which level the component will land on.

When you remove, hide or unpublish a component, everything inside it goes along.

## Choose pages and shared items

A field that links to pages opens a window where you search by title and path. The newest pages come first, and the menu beside the search narrows the list to one template. For several pages, such as the teasers on a front page, choose them in the order they should appear, or change the order on the right.

A group whose entries each link to a page, such as cards, has **Add several pages** below it. It adds one entry for each page you choose.

With the keyboard, type to search, move with the up and down arrows, and press Enter to choose. Alt and an arrow moves a chosen page up or down. Ctrl+Enter, or ⌘+Enter on a Mac, finishes.

Fields for [shared items](shared-content.md) work the same way.

## Write what search engines and links show

Open **Search and sharing** in the page editor to set the SEO title, the meta description and the social image. Without an SEO title, the page title is used. The social image comes from the media library, and its alt text describes it. These fields go live with the page.

## See the draft on your own site

If your site is a separate app, choose **Preview in app** to see the draft there. Your changes are saved first. The link works for one hour, and shows each later save when you reload. **Anyone who has the link can see the draft.**

On many sites the page editor already opens on your own site, where you click a text and type. Changes there save by themselves, and **Undo** works until you leave the page. **Nothing is saved while a required field is empty.** The editor then says **Not saved** and names the field.
