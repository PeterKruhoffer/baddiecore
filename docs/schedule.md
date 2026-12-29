# Schedule, take down and restore

[Back to README](../README.md)

## Publish later

1. Choose **Publish** or **Submit for review** in the page editor.
2. Choose **At a specific date and time**, and pick the time. The window shows your time zone.

The page goes live as it is saved now. Changes you save afterwards stay in the draft, so schedule again to include them.

A page can go live up to 15 seconds late. If the server was stopped at the time, the page goes live when it starts again.

If you submitted the page, a reviewer has to approve it first. Approved in time, it waits for its time. Approved later, it goes live at once.

**To change or cancel the time,** use the top of the page editor. Administrators change it, and reviewers can cancel it too. A page has one schedule at most, and publishing it now replaces the schedule.

**If it fails,** the editor shows the reason, such as another page that has taken the path. The schedule waits until you dismiss it or schedule again.

When the clocks go back in autumn, a time in the repeated hour means the first one. A time that the change in spring skips is refused.

## Let a page expire

Give a page an expiry when it should go offline by itself, such as a campaign or a job post. Choose the time under **When should it expire?** when you publish or submit. For a page that is already live, choose **Unpublish**, then **At a specific date and time**.

The expiry shows at the top of the page editor, under **All pages** and under **Upcoming** in the work queue. Anyone who can unpublish the page can set it or bring it forward. Only administrators and reviewers can postpone or remove it. Editors can ask for a later time through **Submit for review**.

What happens to the expiry until then:

- **Editing, moving or restoring** changes only the draft, so the live page keeps its expiry.
- **Publishing again** keeps it, unless you choose another time. A small correction never makes a campaign page permanent.
- **Unpublishing by hand** removes it.
- **A scheduled publication** that goes live first keeps the expiry, unless you chose another. If the live version expires first, the page is offline until the scheduled one goes live, and that one starts without the old expiry.
- **A stopped server** catches up when it starts. A scheduled version that has already expired is never shown.

A submission whose expiry passes before anyone approves it can no longer be approved. Submit it again with a new time.

## Take a page offline

Choose **Unpublish** in the page editor and confirm. The page and its [old addresses](organize-pages.md#give-a-page-another-address) stop working at once, and a scheduled publication is cancelled. The draft stays, so you can publish it again. Pages below it stay live.

**To hide one component,** save the draft and choose **Unpublish component** on it. It disappears from the site at once, with everything inside it, and is marked **Hidden** in the editor. To bring it back, choose **Show on live site**, save, and publish.

## Go back to an earlier version

**History** at the top of the page editor shows what happened to the page, with the member and the time: publications, submissions, decisions with their feedback, and when it went offline.

1. Choose **View** on a publication to see exactly what went live.
2. Choose **Restore into draft** to continue from it.
3. Check the draft, and publish or submit it. Readers see nothing before that.

**The version replaces the draft you have now, and drafts have no history.** If the editor shows your own site, the draft saves at once, and **Undo** takes the restore back until you leave the page. Under **Form** or **Content**, nothing is replaced until you save.

A restore brings back the title, template, page fields, components and search details. The address, the old addresses and who can read the page stay as they are. If the version uses a type, field or image that no longer exists, change that before you save. **The history does not keep images**: a file that only an earlier version uses can be deleted.

Some things are not in the history: drafts that were never published, components that were hidden at the time, and publications from paths you may not see. Shared items show as they are today.

## Delete and bring back

Only administrators delete. **Delete** on a page or a shared item moves it to the **Trash**, where it stays until someone empties it. A page goes offline at once, and other pages can use its address.

A page or item cannot be deleted while another draft uses it, and the message names where. Pages below a page must be moved or deleted first, or deleted together with it under [All pages](organize-pages.md#change-many-pages-at-once).

**Restore** brings it back as a draft with its history. It never goes live by itself, because schedules, expiry and reviews do not come back. If its address is taken, choose a new one. One checkbox restores the pages below it too.

**Read what the window says cannot come back**, such as a link to a page that is gone, because that content is lost once you restore. To keep it, first restore the page it links to, or let the template allow the component again.

**Delete permanently** and **Empty trash** also delete the history, and cannot be undone. A template, type, image or PDF cannot be deleted while something in the trash uses it. A push from Git can still delete a template or type; push it again before you restore a page that needs it.
