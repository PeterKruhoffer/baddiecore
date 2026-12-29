# Build your first site

[Back to README](../README.md)

In this lesson you connect a Next.js site to Baddiecore, change a page by typing on it, and add a component that you designed yourself. It all runs on your own computer.

You need Baddiecore [installed and running](install.md), with Home published. You also need [Git](https://git-scm.com/downloads) and [Node.js](https://nodejs.org) 22.23.4 or newer. On Windows, use Git Bash.

## 1. Let your site in

In the `baddiecore` folder, add three settings and restart:

```sh
echo "BADDIE_CONTENT_API_KEY=$(openssl rand -hex 32)" >> .env
echo "BADDIE_COMPONENT_API_KEY=$(openssl rand -hex 32)" >> .env
echo "BADDIE_PREVIEW_URL=http://localhost:3001/cms-preview" >> .env
docker compose up -d
```

The two keys let your site read content and add components. The address is where your site will show drafts to editors.

Open `http://localhost:3000`. It now leads to the admin, because your own site is going to show the pages.

## 2. Start your site

Get an example site, and give it the first key:

```sh
cd ..
git clone https://github.com/PeterKruhoffer/baddiecore baddiecore-source
cp -r baddiecore-source/examples/next-pages my-site
cd my-site
npm install ../baddiecore-source/kit
{ grep -v BADDIE_CONTENT_API_KEY .env.example; grep BADDIE_CONTENT_API_KEY ../baddiecore/.env; } > .env
npm run dev
```

Open `http://localhost:3001`. You see Home, drawn by your own site.

## 3. Write on the page

1. Open `http://localhost:3000/admin` and choose **Home**. Your site appears inside the editor.
2. Click the headline and type a new one. **Draft saved** shows at the top.
3. Choose **Publish** and confirm.

![The editor with the example site inside it, and the headline selected](images/first-site-headline.png)

Load `http://localhost:3001` again. Your headline is there.

## 4. Add a page

1. Choose **All pages**, then **New page**.
2. Write the title `About`. The address `about` follows by itself.
3. Choose **Create page**, then **Publish**, and confirm.

Load your site again. **About** is in the menu.

## 5. Add a component of your own

You will make a quote with a text and a name. Baddiecore needs to know its fields, and your site needs to know how it looks.

Leave the site running. In a second terminal, in the `my-site` folder, tell Baddiecore about the fields:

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

It answers with the same definition. Now open `components/Components.tsx`. Replace the line that starts with `type KnownComponent` with these two:

```tsx
type Quote = Component<{ text: string; person?: string }, "quote">;
type KnownComponent = Quote | Hero | TextComponent | Callout | Cards | Teachers | Accordion | AccordionSection;
```

Below `switch (component.type_id) {`, add how it looks:

```tsx
case "quote":
  return (
    <figure>
      <Text as="blockquote" source={component} field="text" />
      <Text as="figcaption" source={component} field="person" />
    </figure>
  );
```

Last, allow it on the page and use it:

1. Load the admin again. Under **System**, click the arrow beside **Templates**, and choose **Homepage**.
2. Tick **Quote** under **Allowed component types**, and choose **Save template**.
3. Open **Home**, choose **+ Add component**, and pick **Quote**.
4. Click the quote and write one. Click the line below it and write a name. Then publish.

![The new quote at the bottom of the page, with the name selected](images/first-site-quote.png)

Load `http://localhost:3001`. Your quote is on your site.

## What you have now

You have a site of your own that editors change on the page, and you know the two halves of a component: fields in Baddiecore, looks in your code. From here you can:

- [Put your site online](put-online.md).
- [Use Astro, TanStack Start or the App Router](edit-on-the-page.md#start-from-an-example) instead.
- [Show images, lists and nested components](kit.md).

## If you get stuck

**The editor stays empty where your site should be.** Check that `npm run dev` still runs, and that you opened the admin at `http://localhost:3000`, not `http://127.0.0.1:3000`.

**`Baddiecore answered 401`:** the two `.env` files hold different keys. Run the line with `grep` in step 2 again, and restart `npm run dev`.

**`No renderer for quote`:** the `case "quote"` is missing from `Components.tsx`.
