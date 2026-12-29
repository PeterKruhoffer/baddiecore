# Templates and component types

[Back to README](../README.md)

Administrators decide what editors can put on a page. A **template** names the regions of a page and which components each allows. A **component type** names the fields of a component. An **item type** does the same for shared content. All three are under **System**.

If your team keeps them [in Git](content-cli.md), pull after you change them here.

## Allow a component on a page

1. Under **System**, click the arrow beside **Templates**, and choose the template.
2. Tick the component type under **Allowed component types** for the region. A region with nothing ticked allows nothing.
3. Choose **Save template**.

You can also set how many components a region holds. A change that would break a draft is refused. Pages that are live keep the template they were published with until someone publishes them again.

A template has two more settings that help editors. It can make a section list its pages by date, newest first. And it can have **page fields**, such as a teaser, a date or a category, which your site can [list pages by](read-content.md#list-pages-by-their-page-fields).

## Create a component type

Under **System**, choose **Component types** itself, not the arrow beside it, and write a name. For a site of your own, choose **external** as the **Renderer**, and give the ID that shows after you save to the people who build the site. They draw the component by that ID. If they [send the fields from their code](edit-on-the-page.md#tell-the-cms-about-your-components) instead, they choose the ID.

For the built-in site, choose one of the other renderers, which decide how the component looks.

## Add a field to a component type

Under **System**, click the arrow beside **Component types** and choose the type. Choose **Add field**, and then what it holds:

| Type | Holds |
| --- | --- |
| Text, Textarea | Plain text, on one or several lines |
| Rich text | [Formatted text](#choose-the-formatting-of-a-text) |
| URL | An address, an email address or a phone number |
| Media | An image |
| File | A PDF |
| Yes/no, Number, Date | One value |
| Select | One of the options you write |
| Page link, Page links | One or several pages, which it follows when they move |
| Shared item, Shared items | One or several items of the types you tick |
| Group | A list of entries with the same fields, such as questions and answers. A group cannot hold another group |

Some settings save editors work:

- **Starts as** gives new content a value. For a date it can be the day the content is created. Existing content stays as it is.
- **Display size** of an image field sets a width in pixels, and a height to crop every image to the same shape.
- A page link can offer only some pages, such as articles. Tick their templates. A page that was chosen before stays chosen.

**A new field shows only where the design knows it.** Your own site has to [show it](kit.md). On the built-in site, Hero, Text and Callout show an image field named `image` and a file field named `file`.

If a page link is in use, the page it names cannot be deleted.

## Choose the formatting of a text

Below a rich-text field, open the list of formats under **rich text options**. Click one to turn it on or off: bold, italic, underline, strikethrough, headings, bullet lists, numbered lists, quotes, links and tables. All start on. Without any, editors write plain paragraphs.

Remove the formatting from drafts before you turn it off. The change is refused while a draft uses it.

When a field changes from plain text to **Rich text**, what is written stays, and becomes rich text the next time someone edits it. A text that starts with `{` is the exception, because rich text is stored that way. Put such a text in a paragraph first.

A field that got its own list of formats in version 0.1.0, such as one with a site icon, does not allow tables until you turn on **Table**. Your own site must [show tables](kit.md#tables) too.

**Add site icon** lets editors put an icon of yours in a text. Give it an ID that stays the same, a name, and the address of the image on your site, such as `/assets/icons/star.svg`. The CMS does not take the file itself. Keep the image where it is, and use a new address when you change the picture, because live pages keep the old one. An icon that a draft uses cannot be removed.

## Let a component hold other components

Give a component type regions when editors should choose what goes inside, such as anything in a tab or an accordion section. When every entry has the same plain fields, a Group is simpler.

**Your site has to show those regions, so [update it first](kit.md#components-inside-components).** Then:

1. Create the inner type, such as Accordion section. Choose **Add region**, and tick what it allows, such as text and images.
2. Create the outer type, such as Accordion, with a region that allows only Accordion section.
3. Allow the outer type in a template.

Components go at most five levels deep.

## Share content between pages

1. Create an item type under **System → Item types**, such as Teacher, and give it fields.
2. Add a **Shared item** or **Shared items** field to a template or component type, and tick Teacher.

Editors then choose teachers in that field, or create them there. See [Shared content](shared-content.md).
