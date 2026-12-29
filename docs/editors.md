# Guide for editors

[Back to README](../README.md)

This guide is for people who write and update pages. It needs no technical knowledge. The pictures show an invented library; your own site has other pages, and may have other buttons, because the people who built it decide what a page can hold.

## Words you will meet

- A **page** has an address, such as `/events/story-time`, and is made of components.
- A **component** is one piece of a page, such as a large heading with an image, or a text.
- A **draft** is your saved work. Visitors cannot see it.
- **Publishing** puts the draft on the site. Until then nothing changes for visitors, so you cannot break the site by trying things out.
- A **review** is when a colleague checks your page before it goes live.

## Sign in

Open the address of your site's admin, which ends in `/admin`, and sign in with your work account if the page offers it. Otherwise, use the username and password you were given. You can change that password under **Account**.

![The work queue, with a menu on the left, tasks in the middle and recent edits on the right](images/editors-work-queue.png)

You start at the **Work queue**. **To do** lists what waits for you: pages that a colleague sent back, with what they wrote, your unfinished drafts, and pages to review if you review for others. The menu shows how many. **Waiting** lists what a reviewer has to decide on first, and **Other drafts** what your colleagues work on. On the left, the **Page tree** shows the pages you may edit. If a page is missing there, ask an administrator to give you access. The search field above finds pages and the text on them.

## Change a page

1. Choose the page in the page tree.
2. Choose the component you want to change, such as **Hero**. Its fields open below it.
3. Type in the fields. A star means that the field cannot be empty.
4. Choose **Preview** to see the page with your changes. **Tablet** and **Mobile** show it on smaller screens.
5. Choose **Save draft**. Visitors still see the old page.

![The page editor, with the fields of a component and the buttons to save and submit above](images/editors-page.png)

On some sites the editor opens on the site itself instead. Then you click a text on the page and type, and your changes save by themselves. The button **Form** shows the same page as fields.

To **add** a component, choose **+ Add component** below the others, type part of its name and press Enter. To **move** one, drag it by its name or use the arrows. **Remove component** takes it out of the draft.

## Use an image

Choose **Choose media** in a component that has an image field. Open a folder on the left or search, and pick an image that is already there. To add your own, open the folder it belongs in and choose **Upload to …**. An image can be up to 10 MB.

![A window that shows the images in the library, with a search field and an upload button](images/editors-choose-image.png)

Then open **Media** in the menu, click the image and write its **Alt text**: one sentence that says what the image shows. People who cannot see the image hear it read aloud. Use only images that you have the right to use.

To let visitors download a PDF, see [offer a PDF for download](images-and-pdfs.md#offer-a-pdf-for-download). Images and PDFs are public as soon as you upload them, so do not upload anything secret.

## Put your changes on the site

If you see **Publish**, you can put the page on the site yourself. If you see **Submit for review**, a colleague approves it first. Both save your changes and ask the same questions:

![The window for submitting a page, with a choice of when it goes live and when it expires](images/editors-submit.png)

- **When should it go live?** At once, or at a date and time you choose, such as early on a holiday.
- **When should it expire?** Choose a time if the page should disappear by itself, such as after an event.

When you submit, you can also write a message to the reviewer, such as what is new or what to check.

A new component starts with example text, such as “Quote”. If some of it is still on the page, the window names it. You can go live anyway, but readers will see it.

You can follow a page that you submitted under **Reviews**. While the CMS is open in your browser, it tells you when your colleague has decided. If your colleague asks for changes, the page editor shows what they wrote. Change the page and submit it again.

If you review for others, **Reviews** shows each page as it was submitted. See [Review pages](review.md).

## Create a page

1. Choose **Work queue**, then **New page**.
2. Write a title.
3. Under **Parent**, choose the section it belongs in. It starts with the one you used last. **Another page** searches every page.
4. Look at **URL segment**, the last part of the address. It follows your title, and you can write another. Use small letters and hyphens, such as `book-swap`.
5. Choose a template, unless the right one is already there, and then **Create page**.

![The window for a new page, with title, parent, URL segment and template](images/editors-new-page.png)

The new page is empty and is not on the site. Add components, and publish it when it is ready.

To start from a page you already have, choose **All pages** and then **Duplicate** beside it. The copy has the same content and is not on the site.

To change the address of a page later, open **Page details** in the page editor and choose **Move or rename…**. Pages below it move along. The window first shows which pages move, and which lists and links point at them. The old addresses redirect to the new ones, and appear under **Route aliases**.

Administrators can move the live pages at once. Other unpublished changes stay in the drafts. When an editor moves a page, visitors keep finding it at the old address until an administrator opens the same window and chooses **Put the move live**.

## Change many pages at once

Under **All pages**, tick the pages and choose what to do with them above the list, such as **Send to review** or **Move**. A window first lists the pages that will change. Use the filters to find the pages, for example everything a colleague edited last week.

## Keep a page for members

If your site has members who sign in, choose **Members only** under **Who can read this page**, and then publish. A lock in the page tree marks such pages. Ask the people who run your site first whether it can show them. Images stay public. To close a PDF too, select it in **Media** and choose **Who can open…**. Only reviewers and administrators can open it to more people again.

You can also choose certain groups of members, or show them [another version of a component](members-only.md#show-visitors-different-versions-of-a-component).

## Work on the same page

When a colleague has the same page or shared item open, the top of the editor says so, as in **Anna has this open**. The page tree shows an initial beside pages that others have open, or a number when there are several people. You only hear about pages that you have access to. It cannot tell whether they are writing, and AI agents do not show.

Nothing is locked, so agree on who goes first. Once Anna saves, your version is out of date and can no longer be saved. Within 15 seconds a bar says **Anna saved a newer version**:

1. Copy the text you want to keep.
2. Choose **Load Anna’s version**.
3. Paste your text in, and save.

The bar also appears when an agent, or you in another tab, saved a newer version. For shared items it says **Someone**.

Someone who closes the page disappears within 15 seconds. After a crash, or when a laptop goes to sleep, it can take a little over two minutes. Baddiecore keeps no record of who had what open.

## Go back to an earlier version

Open **History** at the top of the page editor. It shows who published the page and when.

![The history of a page, with one entry for the review and one for the publication](images/editors-history.png)

Choose **View** to see an earlier version, and **Restore into draft** to continue from it. Restoring changes only your draft. Save and publish it to put it back on the site. Drafts themselves have no history, so a draft that you save replaces the one before.

## Take something off the site

**Unpublish** takes the whole page off the site at once. The draft stays, so you can publish it again. **Unpublish component** hides one component; choose **Show on live site** and publish again to bring it back.

Only an administrator can delete a page. It then waits in the **Trash**, and an administrator can bring it back with its history.

## Text that several pages share

Some content shows on many pages, such as a contact person or the text at the bottom of every page. You find it under **Shared content**. Change it there once, and publish it, and every page follows. The window for publishing lists the pages that will change.

## When something is in the way

**“Not saved: someone else saved a newer version after you opened this.”** A colleague worked on the same page. See [Work on the same page](#work-on-the-same-page).

**You cannot delete an image or a page:** something still uses it. The message says what.

**A message you do not understand:** choose **Copy diagnostics** beside it, and send what it copied to the person who runs your site.

## Light and dark

The admin follows your device. To choose yourself, open **Account** and pick **Light** or **Dark** under **Appearance**. The choice stays in that browser and does not change the site.

## More for editors

- [Text, tables and components](write-text.md)
- [Images and PDFs](images-and-pdfs.md)
- [Shared content](shared-content.md)
- [Review pages](review.md)
- [Schedule, take down and restore](schedule.md)
- [Organize pages](organize-pages.md)
- [Pages for members](members-only.md)
