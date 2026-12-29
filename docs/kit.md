# The kit

[Back to README](../README.md)

`@baddiecore/kit` reads content, shows it and lets editors change it on the page. It is for Next.js, TanStack Start and Astro, with plain functions for any other framework.

## Install

The kit is not on npm yet. Install it from a copy of this repository, or copy the [`kit`](../kit) folder into your app:

```sh
npm install --install-links <path to this repository>/kit
```

Use the kit of the same version as your CMS.

| Module | Holds |
| --- | --- |
| `@baddiecore/kit/server` | [Functions that read](#functions-that-read) pages, items and drafts. For your server only |
| `@baddiecore/kit/react` | `<BaddieComponent>`, `<Region>`, `<BaddieBridge>`, `<SharedItem>`, `<Text>`, `<RichText>`, `<Image>` and `<File>` for Next.js and TanStack Start |
| `@baddiecore/kit/<name>.astro` | The same eight components for Astro, one file each, such as `@baddiecore/kit/Text.astro` |
| `@baddiecore/kit/fields` | [Plain functions](#build-your-own-components) behind the components, for any framework, and [`seo`](read-content.md#write-the-pages-head) |
| `@baddiecore/kit/rich-text` | `richTextHtml(value, {icons, cmsUrl})` turns [rich text](#rich-text) into HTML with all text escaped |
| `@baddiecore/kit/bridge` | `startBridge({cmsOrigin})` for [editing on the page](edit-on-the-page.md) in any other framework. Bundle it with your app: it loads the rich-text editor as a separate file, and only on preview pages |

## Functions that read

| Function | Returns |
| --- | --- |
| `fetchPage({slug})` | The live page at a path, or null. It also finds a page by [an old address](read-content.md#redirect-old-addresses) |
| `fetchPages()` | Every live page without its components, with its `aliases`, for static routes and a sitemap |
| `queryPages({parent, under, template, where, sort, fields, limit, offset})` | [Pages filtered by path and page fields](read-content.md#list-pages-by-their-page-fields), for menus and lists |
| `fetchItem({id, token})` | One [shared item](read-content.md#use-shared-items), or null |
| `queryItems({type, where, sort, fields, limit, offset, token})` | Shared items filtered by type and fields |
| `fetchPreview({cmsUrl, key, token})` | A draft, or null for an invalid or expired token |
| `previewHeaders(cmsUrl)` | The headers of a [preview route](edit-on-the-page.md#add-it-to-a-site-you-have) |
| `sitemap(pages, siteUrl)` | The XML of a sitemap, from what `fetchPages` returns |

The first five also take `cmsUrl`, `key` and `init`, which holds more options for `fetch`, such as Next.js's `{next: {revalidate: 60}}`.

In `where`, name a field with one value, a list of accepted values, or a range of `gt`, `gte`, `lt` and `lte`. A field that is `undefined` or an empty list is left out, so an optional filter needs no `if`.

## Show fields

`Text`, `RichText`, `Image` and `File` show one field each and let editors change it on the page. `source` is what the field belongs to: a component, a group entry, a shared item or the page itself. They work the same on published pages, where the marks do nothing:

```jsx
import { BaddieComponent, File, Image, RichText, Text } from "@baddiecore/kit/react";

function Hero({ component, content, cmsUrl }) {
  return (
    <BaddieComponent component={component}>
      <Text as="h1" className="title" source={component} field="title" />
      <RichText source={component} field="body" cmsUrl={cmsUrl} />
      <Image source={component} field="photo" media={content.media} cmsUrl={cmsUrl} />
      <File source={component} field="brochure" media={content.media} cmsUrl={cmsUrl} />
    </BaddieComponent>
  );
}
```

`as` picks the element or component to render, a `span` for `Text` and a `div` for `RichText` by default. Every other prop goes to that element, so `<Text as="a" href="/book" …>` is a link whose label is edited on the page. `Image` takes its alt text from the media library; pass `alt` to replace it. See [image sizes](#image-sizes) for what it loads. `File` is a link that downloads the PDF and shows its filename; give it children to show something else. `cmsUrl` is the public address of the CMS, because visitors' browsers load images and PDFs from there. **Pass it to `RichText` too**, or links to PDFs point at your app instead of the CMS. Pass `RichText` the field's `icons` when it has any.

**An empty field is hidden from visitors and shown to editors**, as its label or as a box to put an image in.

A `url` or `page` field holds where something leads, so it is not shown. `href` turns it into an address, and editors change it in the component's settings:

```jsx
import { href } from "@baddiecore/kit/fields";

<Text
  as="a"
  href={href(component, "button_url", { links: content.links, cmsUrl })}
  source={component}
  field="button_label"
/>
```

It returns undefined while the field is empty or names a page that is not live.

For a group field, `groupEntries` turns each entry into a `source` of its own:

```jsx
import { groupEntries } from "@baddiecore/kit/fields";

groupEntries(component, "cards").map((card) => (
  <li key={card.path}>
    <Text as="h3" source={card} field="title" />
  </li>
))
```

For the page's own fields, such as an article's headline, summary and top picture, `pageSource` makes a `source` of the page. `title` is the page title:

```jsx
import { pageSource } from "@baddiecore/kit/fields";

const article = pageSource(content);

<Text as="h1" source={article} field="title" />
<Text as="p" source={article} field="summary" />
<Image source={article} field="picture" media={content.media} cmsUrl={cmsUrl} />
```

In TypeScript, name your component's fields and a misspelled one, or one that does not hold text, is a type error. A plain `Component` accepts any name.

```tsx
import type { Component } from "@baddiecore/kit/server";

type Hero = Component<{ title: string; body?: string; photo?: string; brochure?: string }, "hero">;
```

## Image sizes

`Image` loads a WebP copy that suits the visitor's screen, and sets `width` and `height`, so the page does not jump while the image loads. It is as large as the first of these that is set:

1. The `width` or `height` that you pass. With one of them, the other follows from the image's shape.
2. The field's **Display size**, which an administrator sets on the component type, item type or template.
3. The image's own size.

**Your stylesheet needs `img { max-width: 100%; height: auto; }`**, as the examples have. Without `height: auto`, an image that your CSS makes narrower keeps its full height. Pass `sizes` when your layout shows the image narrower than that size, and `loading="lazy"` for images further down.

An image on a page that was published before the CMS recorded sizes has no `width` and `height` until the page is published again. It still loads a copy.

## Components inside components

`Region` renders the components in one region, in order, with the function you give it. Use it for each of the page's regions, and in every component that has regions of its own, with that component as `parent`:

```jsx
import { BaddieComponent, Region, Text } from "@baddiecore/kit/react";

function Components({ content, region, parent }) {
  return (
    <Region content={content} name={region} parent={parent}>
      {(component) => (
        <BaddieComponent component={component}>
          {component.type_id === "accordion-section" ? (
            <details>
              <summary><Text source={component} field="title" /></summary>
              <Components content={content} region="content" parent={component} />
            </details>
          ) : (
            <YourComponent component={component} />
          )}
        </BaddieComponent>
      )}
    </Region>
  );
}

content.template.regions.map(({ name }) => (
  <Components key={name} content={content} region={name} />
))
```

`Region` is a `div`, or what `as` says, with `data-baddie-region="<region name>"`. The mark is what lets editors add to an empty region or drop something in it, so render the region while it is empty too, and put nothing else inside the element. In TypeScript, name a component's regions to have them checked: `Component<{ title: string }, "accordion-section", "content">`.

In the JSON, `page.components` stays one flat list. A nested component names its container in `parent`, and `region` is then a region of that container:

```json
[
  { "id": "a1", "type_id": "accordion", "region": "main", "fields": { "title": "Questions" } },
  { "id": "s1", "type_id": "accordion-section", "region": "sections", "parent": "a1", "fields": { "title": "Prices" } },
  { "id": "t1", "type_id": "text", "region": "content", "parent": "s1", "fields": { "title": "What it costs" } }
]
```

**Update your app before you add regions to a component type.** An app that filters components by `region` alone shows a nested one on the page itself when the names match, and leaves it out when they do not.

Some content starts out of sight, such as a closed accordion or the second tab. When an editor selects something in it, or drags over it, it has to show. The bridge opens `<details>` by itself. For tabs and carousels that run on your own state, listen for `baddie-reveal`, which the bridge fires on the component's element and which bubbles:

```js
panel.addEventListener("baddie-reveal", () => showTab(index));
```

A tab's label and its panel can both carry the tab's `componentAttributes`, so clicking the label selects the tab.

## Shared items

Wrap each shared item in `SharedItem`, and show its fields with the same kit components. The field `name` is the item's name:

```jsx
{sharedItems(component, "teachers", content.items).map((teacher) => (
  <SharedItem key={teacher.id} item={teacher}>
    <Text as="h3" source={teacher} field="name" />
    <Text as="p" source={teacher} field="job_title" />
  </SharedItem>
))}
```

`SharedItem` is a `div` with `data-baddie-item="<item id>"`. Put that attribute on your own element if the `div` is in the way. It also works outside every component, such as in a footer.

Edits save to the item's own draft, and a toolbar tells the editor that the content is shared. Publishing the page does not publish the item.

The editor opens your preview route with a token that shows item drafts, marked `unpublished: true` when they differ from what is live. If your app loads items separately, such as a footer, pass that token on: `GET /api/headless/items/{id}?token=<token>`. Otherwise editors see the live footer and not their changes to it.

## Build your own components

The components above are thin wrappers around the functions in `@baddiecore/kit/fields`. When they do not fit, or your framework has none, use the functions. Each returns what to show and the `attributes` to spread on the element that shows it:

| Function | Returns |
| --- | --- |
| `text(source, field)` | `{value, attributes}` |
| `richText(source, field, {icons, cmsUrl})` | `{html, attributes}`, with all text escaped |
| `image(source, field, {media, cmsUrl, width, height, loading})` | `{src, alt, width, height, img, attributes}`. `src`, `width` and `height` are those of the file in the library, for a tool that makes its own copies. `img` holds the attributes of an `<img>` that loads a WebP copy from the CMS, with `srcSet` spelled as in React. `src` and `img` are undefined while no image is chosen |
| `file(source, field, {media, cmsUrl})` | `{href, filename, size, attributes}`, with `size` in bytes; `href` is undefined while no PDF is chosen |
| `href(source, field, {links, cmsUrl})` | The address that a `url` or `page` field leads to, or undefined |
| `groupEntries(source, field)` | A group's entries, each usable as a `source` above |
| `pageSource(content)` | The page's own fields, usable as a `source` above |
| `region(content, name, parent)` | `{components, attributes}`: the components in a region of the page, or of the component `parent`, instead of `Region`'s `div` |
| `componentAttributes(component)` | The attributes for a component's root element, instead of `BaddieComponent`'s `div` |
| `sharedItems(source, field, content.items)` | The live shared items a field names, each usable as a `source` above, with `id` and `media` |
| `sharedItemAttributes(item)` | The attributes for the element that shows a shared item, instead of `SharedItem`'s `div` |

`Image` leaves the work to the CMS. To let Next.js or your host make the copies instead, use its own image component, with the CMS host allowed in `images.remotePatterns`:

```jsx
import NextImage from "next/image";
import { image } from "@baddiecore/kit/fields";

function Photo({ source, field, media, cmsUrl }) {
  const { src, alt, width = 1200, height = 800, attributes } = image(source, field, { media, cmsUrl });
  if (!src) return <span {...attributes} />;
  return <NextImage src={src} alt={alt} width={width} height={height} {...attributes} />;
}
```

Or a heading in Svelte: `<h1 {...title.attributes}>{title.value}</h1>`, with `title` from `text(component, "title")`.

## The marks

The components above write these for you, and they do nothing on published pages. If a `div` breaks your layout, spread `componentAttributes(component)` on the component's own root element instead of using `BaddieComponent`. To write them by hand:

| Attribute | Goes on |
| --- | --- |
| `data-baddie-component="<component id>"` | The root element of each component |
| `data-baddie-field="<field name>"` | Each element that shows a text, textarea, rich-text, media or file field. It must hold that field and nothing else. In a group, use `<group>/<index>/<field>`, such as `cards/0/title` |
| `data-baddie-region="<region name>"` | The element that holds the components of a region. Without it, editors cannot add to an empty region |
| `data-baddie-page` | An element that shows a field of the page itself, beside `data-baddie-field` |
| `data-baddie-item="<item id>"` | An element that shows a shared item |
| `data-baddie-interactive` | A control that [keeps working](edit-on-the-page.md#keep-a-control-working-while-editors-edit) while editors edit |

## Rich text

A rich-text field holds a JSON document, or plain text if it was last saved before the field was rich text. Do not print the value as it is. `RichText` and `richText` above handle both and accept only site paths and http(s), `mailto:` and `tel:` links. For rich text that editors do not change on the page, call `richTextHtml(value, {cmsUrl})` from `@baddiecore/kit/rich-text`.

Links to files in the media library are stored as CMS paths, such as `/media/<id>/price-list.pdf`. The kit puts `cmsUrl` before them. If you render rich text yourself, or show a URL field that may hold such a path, do the same. A link opens in a new tab only when its `new_tab` attribute is true. Ignore `target`, which the editor writes on links by itself. A link to a page of the site already has the page's current published address in `href`, and is left out while the page is not live.

### Tables

A table comes as a `table` in a `div` that scrolls sideways when the table is wider than the screen. Header cells are `th` with a `scope`. Give `table`, `th` and `td` borders and padding in your own stylesheet, as the examples do. If your site breaks long words with `overflow-wrap: anywhere`, set `overflow-wrap: normal` on `th` and `td`, or columns shrink to one letter on a phone.

When an editor turns on **Striped rows**, the `table` gets a `data-striped` attribute. Your stylesheet decides how that looks, and without a rule for it nothing changes. This rule skips the header row, also while someone edits the table on the page:

```css
table[data-striped] tr:nth-child(even of :has(> td)) {
  background: #f6f3ec;
}
```

**Tables need the kit files of version 0.2.0 or newer.** Those of version 0.1.0 leave a table out and show the text around it. If you render the JSON yourself, add `table`, `tableRow`, `tableHeader` and `tableCell` before editors use them, and `attrs.striped` on the table, or turn off **Table** in the rich text options of your fields.

### The format of rich text

The field is a string that holds a [Tiptap](https://tiptap.dev) document:

```json
{"type":"doc","content":[{"type":"paragraph","content":[
  {"type":"text","text":"Hello","marks":[{"type":"bold"}]}]}]}
```

| Kind | Names |
| --- | --- |
| Blocks | `paragraph`, `heading` at levels 2 and 3, `bulletList`, `orderedList`, `listItem`, `blockquote`, `table` with `tableRow`, `tableHeader` and `tableCell` |
| In a line | `text`, `hardBreak`, and `icon` with `attrs: {id}` |
| Marks | `bold`, `italic`, `underline`, `strike`, and `link` with a safe `href` |

A table stands directly in `doc`. Its rows have the same number of cells, and a cell holds paragraphs and lists. Content goes at most 20 levels deep. An empty document does not count as a value in a required field.

A field definition says what editors may use, also when you send it [from your app](edit-on-the-page.md#tell-the-cms-about-your-components) or keep it [in Git](content-cli.md):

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

Look up an icon's address in the definition that came with the page, because a published page keeps the icons it was published with.
