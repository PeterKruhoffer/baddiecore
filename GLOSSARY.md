# Glossary

Use the first column in the admin, the docs and conversation.

## Where something happens

| Say | It means |
| --- | --- |
| Admin | The CMS at `/admin`, where editors work |
| Built-in site | The public pages Baddiecore renders itself, when no frontend of your own is connected |
| Your frontend | A customer's own Next.js, TanStack Start or Astro app that reads content from the API |

"Frontend" or "the app" alone can mean any of the three. Ask which one, unless the request makes it clear.

## Building pages

| Say | It means | In the API | In Sitecore |
| --- | --- | --- | --- |
| Component | One piece of content placed on a page, such as this page's hero | `Component`, `page.components` | A rendering placed on a page |
| Component type | The definition of a component: its fields, renderer and any regions of its own | `ComponentType`, `component_types` | A rendering and its data template |
| Template | The definition of a page: its page fields and regions | `Template` | A data template and its presentation details |
| Region | A named place in a template, or in a component type, that accepts chosen component types | `Region` | A placeholder and its Allowed Controls |
| Nested component | A component inside a region of another component, such as text in a tab | `parent` on `Component` | A rendering in a nested placeholder |
| Shared item | Content that lives outside pages and shows on many of them | `Item` | A data source item |
| Item type | The definition of a shared item, such as teacher | `ItemType` | A data template |
| Entry | One row of a group field, such as one question in an FAQ | An object in the field's array | A child item |
| Pages below | Every page whose path starts with this page's path, at any depth | `descendants` | Descendants, subitems |
| Path | A page's whole address, such as `/about/team` | `slug` | An item path |
| Media | An image or PDF in the media library | `Media` | A media item |
| Folder | A place for files in the media library, also inside another folder | `folder` on `Media`, such as `News/2026` | A media folder |
| Media field | A field that holds an image | Field kind `media` | An Image field |
| File field | A field that holds a PDF | Field kind `file` | A File field |
| Page links field | A field that holds several pages in a chosen order | Field kind `pages` | A Multilist or Treelist field |
| 404 page | The page at `/404`, which visitors see at an address without a page | `slug` `/404` | An error page set in config |
| Route alias | A second path that redirects to the page with a 301 | `aliases` | An alias, which shows the page without redirecting |

## Working with content

| Say | It means | In Sitecore |
| --- | --- | --- |
| Audience | Who may read a published page: everyone, members only, or certain member groups; `audience` in the API | An access right for extranet users |
| Edit on page | Change content directly on the page, inside your frontend | Experience Editor, Pages |
| Expiry | The time a live page unpublishes by itself; `Expiry` and `unpublish_at` in the API | Valid to, Publishable to |
| Preview as | See a page as a chosen visitor: not signed in, or a member of certain groups; `visitor` in code | Personalization in Experience Editor and Preview |
| Preview in app | Look at a draft in your frontend without editing it | Preview mode |
| Trash | Where deleted pages and shared items wait until an administrator restores them or deletes them permanently; `trash` in the API | Recycle Bin |
| Reviewer | The role that edits every page and approves submissions | A workflow role |
| Content CLI | `baddiecore pull` and `push`, which keep definitions in Git | Content Serialization, Sitecore CLI |
| Kit | `@baddiecore/kit`, the code a customer's frontend uses to show and edit fields | JSS field components |

## Terms for later work

| Say | It means |
| --- | --- |
| Content model | All types and their fields together |
| Taxonomy | A managed tree of categories |
| Release | Several changes published together |
| Design tokens | Named colors, sizes and fonts that a whole site shares |

## Dictation

Requests are often dictated. Read these as shown:

| Written | Meant |
| --- | --- |
| Sidecar, Cycle, inside Core | Sitecore |
