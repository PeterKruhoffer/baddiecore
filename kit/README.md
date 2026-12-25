# @baddiecore/kit

Show content from [Baddiecore](https://github.com/PeterKruhoffer/baddiecore), a CMS you host yourself, in your own site, and let editors change it directly on the page. For Next.js, TanStack Start and Astro, with plain functions for any other framework. Typed throughout.

```sh
npm install @baddiecore/kit
```

```tsx
import { BaddieComponent, Region, RichText, Text } from "@baddiecore/kit/react";
import { fetchPage } from "@baddiecore/kit/server";

const cmsUrl = process.env.CMS_URL!;
// Call this on the server: the key must not reach the browser.
const content = await fetchPage({ cmsUrl, key: process.env.BADDIE_CONTENT_API_KEY!, slug: "/about" });

const page = content && (
  <Region content={content} name="main">
    {(component) => (
      <BaddieComponent component={component}>
        <Text as="h2" source={component} field="title" />
        <RichText source={component} field="body" cmsUrl={cmsUrl} />
      </BaddieComponent>
    )}
  </Region>
);
```

| Import | For |
| --- | --- |
| `@baddiecore/kit/server` | Reading pages, listings, shared items and drafts from the CMS, and writing a sitemap |
| `@baddiecore/kit/react` | React components that show a field and let editors change it |
| `@baddiecore/kit/Text.astro`, `Region.astro` and so on | The same components for Astro |
| `@baddiecore/kit/fields` | The functions behind the components, for any framework, and `seo` for a page's `<head>` |
| `@baddiecore/kit/rich-text` | Rich text as HTML |
| `@baddiecore/kit/bridge` | Editing on the page, on your preview route |

- [Build your first site](https://github.com/PeterKruhoffer/baddiecore/blob/main/docs/first-site.md) goes from nothing to a page that editors can change.
- [Headless integration](https://github.com/PeterKruhoffer/baddiecore/blob/main/docs/headless.md) describes everything in the kit.
- [Four complete sites](https://github.com/PeterKruhoffer/baddiecore/tree/main/examples) to copy from.
