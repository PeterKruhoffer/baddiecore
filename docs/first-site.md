# Build your first site

[Back to README](../README.md)

This takes you from nothing to a site of your own that editors change directly on the page. Then you add a component that you designed yourself. It uses the Next.js Pages Router. The three other examples differ only where the text says so.

You need Baddiecore [running on your computer](install.md), [Git](https://git-scm.com/downloads), and [Node.js](https://nodejs.org) 22.23.4 or newer. On Windows, run the commands in Git Bash.

## 1. Let your site read from the CMS

In the `baddiecore` folder, add three settings to `.env` and restart:

```sh
echo "BADDIE_CONTENT_API_KEY=$(openssl rand -hex 32)" >> .env
echo "BADDIE_COMPONENT_API_KEY=$(openssl rand -hex 32)" >> .env
echo "BADDIE_PREVIEW_URL=http://localhost:3001/cms-preview" >> .env
docker compose up -d
```

The first key lets your site read content, and the second lets you add component types from code. The address is the page where editors see their drafts. From now on your own site shows the pages, and `http://localhost:3000` shows only the admin.

## 2. Copy an example

The examples are in the source code. Get it, and put your site next to the `baddiecore` folder:

```sh
cd ..
git clone https://github.com/PeterKruhoffer/baddiecore baddiecore-source
cp -r baddiecore-source/examples/next-pages my-site
cd my-site
npm install ../baddiecore-source/kit
cp .env.example .env
grep BADDIE_CONTENT_API_KEY ../baddiecore/.env
```

The kit is not on npm yet, so this installs it from the folder you downloaded. Open `.env` and set `BADDIE_CONTENT_API_KEY` to the value that the last command shows. Then start the site:

```sh
npm run dev
```

Open `http://localhost:3001`. It shows Home, or "Page not found" if you have not published Home yet.

| Instead of `next-pages` | Copy | A publish shows |
| --- | --- | --- |
| Next.js App Router | `next-app` | At once |
| TanStack Start | `tanstack-start` | At once |
| Astro | `astro` | At once with `npm run dev`, otherwise [when you build](headless.md#show-a-publish-on-your-site) |

With Astro, a page that moves also needs a build before its old address redirects.

## 3. Change the page on the page

1. Open `http://localhost:3000/admin` and choose **Home**. The editor shows your own site.
2. Click the headline and type. The draft saves by itself.
3. Choose **Publish** and confirm.
4. Load `http://localhost:3001` again. It shows your headline.

Choose **All pages**, then **New page**. Write the title `About` and the URL segment `about`, create it, and publish it. It appears in the menu at `/about`.

## 4. Add a component of your own

A component type has two halves: its fields, which the CMS needs to know, and its design, which only your site knows. Here is a quote with a text and a name.

Tell the CMS about the fields. Run this in the `my-site` folder:

```sh
KEY=$(grep BADDIE_COMPONENT_API_KEY ../baddiecore/.env | cut -d= -f2)
curl --fail-with-body -X PUT http://localhost:3000/api/headless/component-types/quote \
  -H "Authorization: Bearer $KEY" -H "Content-Type: application/json" \
  --data '{
    "id": "quote", "name": "Quote", "description": "Something a person said",
    "renderer": "external",
    "fields": [
      {"name": "text", "label": "Text", "kind": "textarea", "required": true},
      {"name": "person", "label": "Person", "kind": "text", "required": false}
    ]
  }'
```

In `components/Components.tsx`, name the fields and add the type to the list of components you know. In TanStack Start the file is `src/components/Components.tsx`, and in Astro `src/components/Components.astro`:

```tsx
type Quote = Component<{ text: string; person?: string }, "quote">;
type KnownComponent = Quote | Hero | TextComponent | Callout | Cards | Teachers | Accordion | AccordionSection;
```

Then add its design to the `switch` in `render`:

```tsx
case "quote":
  return (
    <figure>
      <Text as="blockquote" source={component} field="text" />
      <Text as="figcaption" source={component} field="person" />
    </figure>
  );
```

Astro has a chain of conditions instead. Put yours before the first one:

```astro
{component.type_id === "quote" ? (
  <figure>
    <Text as="blockquote" source={component} field="text" />
    <Text as="figcaption" source={component} field="person" />
  </figure>
) : component.type_id === "hero" ? (
```

Load the admin again, so that it knows the new type. Under **System**, click the arrow beside **Templates** and choose **Homepage**. The word **Templates** itself starts a new template. Allow **Quote** in the region `main`, and save. Now open Home, choose **+ Add component**, and pick Quote. Click the text on the page and write, then publish.

A misspelled field name, such as `field="persn"`, is an error in your editor and when you build.

## 5. Put it on the Internet

[Host the CMS](deployment.md) and give it the HTTPS address of your site in `BADDIE_PREVIEW_URL`, such as `https://example.com/cms-preview`. Host your site anywhere that runs Node.js, with these settings:

| Setting | Value |
| --- | --- |
| `CMS_URL` | The HTTPS address of the CMS, the same one that editors open |
| `BADDIE_CONTENT_API_KEY` | The key the CMS has. Use a new one, not the one from your computer |
| `SITE_URL` | The address of your site, for search engines |

`npm install` needs the kit there too. Until the kit is on npm, copy the `kit` folder into your site, and run `npm install ./kit`.

## Next

- [Read lists of pages and shared items](headless.md#read-published-content-with-the-kit), such as news or a footer.
- [Show images, files, groups and nested components](headless.md#show-fields-with-the-kit).
- [Choose how a publish reaches your site](headless.md#show-a-publish-on-your-site).

## When it does not work

**The editor stays empty where your site should be.** Your site must run, and you must open the admin at exactly the address in your site's `CMS_URL`. `http://127.0.0.1:3000` and `http://localhost:3000` count as different addresses.

**`cmsUrl and key are required`:** your site has no `.env`, or a value in it is empty. Restart `npm run dev` after you change it.

**`Baddiecore answered 401`:** the key in your site's `.env` is not the one in the CMS's `.env`. Run `docker compose up -d` in the `baddiecore` folder after you change that one.

**`No renderer for …`:** the page has a component that your `Components` file does not know. Add it as in step 4.

**The CMS runs on another port:** use that port in `CMS_URL`.
