# Move from Sitecore

[Back to README](../README.md)

You can move pages, their shared content and their files out of Sitecore in four steps: export the items as YAML, let `baddiecore sitecore map` propose what each template and rendering becomes, convert, and import. You can repeat all four while editors keep working in Sitecore, and the import updates the same pages.

Nothing disappears silently. Each conversion writes a report that names every piece of content the package does not hold, and where it was.

## Try it on the sample

`tests/sitecore` holds a small made-up Danish magazine in Sitecore's format. These commands convert it without a database:

```sh
mkdir -p sitecore
baddiecore sitecore map tests/sitecore sitecore/mapping.yaml --language da
baddiecore sitecore convert tests/sitecore sitecore/mapping.yaml sitecore/pilot.zip
```

Read `sitecore/mapping.yaml` and `sitecore/pilot.zip.report.md`, then [import](#import) the package into an installation you can throw away.

In a checkout of this repository, write `cargo run --` for `baddiecore`. Without Rust, run the commands in the CMS image, as [With Compose](#with-compose) shows.

## Export from Sitecore

The converter reads the YAML files that Sitecore Content Serialization writes with `dotnet sitecore ser pull`, and those of Unicorn. It does not read Sitecore packages (`.zip`) or the older `.item` files.

Serialize these four parts of the `master` database, each with everything below it:

| Part | Path | Why |
| --- | --- | --- |
| Content | `/sitecore/content/<your site>` | The pages and the content they show |
| Templates | `/sitecore/templates/Project`, `Feature` and `Foundation`, or wherever yours are | Field names, field types and the standard layout of each page type |
| Renderings | `/sitecore/layout/Renderings` | The names of the components |
| Media | `/sitecore/media library/<your folder>` | The images and PDFs |

Add `/sitecore/system/Aliases` if you use aliases. A module file for Sitecore Content Serialization looks like this:

```json
{
  "namespace": "Pilot",
  "items": {
    "includes": [
      { "name": "content", "path": "/sitecore/content/Magazine", "database": "master" },
      { "name": "templates", "path": "/sitecore/templates/Project/Magazine", "database": "master" },
      { "name": "renderings", "path": "/sitecore/layout/Renderings/Project/Magazine", "database": "master" },
      { "name": "media", "path": "/sitecore/media library/Magazine", "database": "master" }
    ]
  }
}
```

Export the templates even if they seem unimportant. Most pages get their layout from their template's standard values, so without them the converter finds pages with no components.

The export has everything in those branches, drafts and unpublished items included. Treat it as you treat the database.

## Propose a mapping

```sh
baddiecore sitecore map <export directory> mapping.yaml --language da
```

The file lists each template and rendering the site uses, how often, and what it would become. If the export holds several sites, the proposal takes the one with the most pages and names the others; choose with `--root "/sitecore/content/Magazine/Home"`.

| In Sitecore | In Baddiecore |
| --- | --- |
| An item with components | A page. The start page takes over the CMS's Home page |
| Its template | A template with page fields and regions |
| A rendering | A component type with the `external` renderer, which your frontend draws |
| A placeholder | A region, also inside components |
| A data source that one page shows | The fields of that component |
| A data source that several pages show | A shared item |
| Items below a data source, such as slides | A group field with an entry for each |
| An item that a field points to | A page or a shared item |
| A media item | A file in the media library |
| An alias | A route alias, which redirects |

Now edit the file. It is the content model that editors will work with, so this is where the time goes:

```yaml
language: da
root: /sitecore/content/Magazine/Home
hosts: [www.magazine.example]           # links to the old address become links to pages
time_zone: Europe/Copenhagen            # Sitecore stores midnight in Denmark as the day before

templates:
  Article:
    page: article                       # or item: article, or skip: true
    title: Headline                     # the field with the page title
    seo: {title: MetaTitle, description: MetaDescription}
    fields:
      Body: {name: body, kind: richtext, label: Body text}
      Author: {name: author, kind: item}
      Old flag: {skip: true}

renderings:
  Fact box:
    component: fact-box
    fields:
      Text: {name: text, kind: richtext}
      Read more: {name: read_more, kind: url, text: read_more_text}
    parameters:
      Colour: {name: colour, kind: select}
  Tracking script: {skip: true}
```

- Two templates may become the same page template, and two renderings the same component type.
- When a rendering is skipped, the components inside it move to where it was.
- Kinds are `text`, `textarea`, `richtext`, `boolean`, `number`, `date`, `media`, `file`, `url`, `page`, `pages`, `item`, `items` and `select`.
- `placeholders: {old-name: main}` renames a region.
- Use an ID as the key when several templates share a name.

Avoid the IDs `hero`, `text`, `callout` and `cards` for components. A new installation has starter types with those IDs. The import keeps them, and your pages would not fit them.

## Convert and read the report

```sh
baddiecore sitecore convert <export directory> mapping.yaml pilot.zip
```

`pilot.zip.report.md` has five parts:

- **Who could read it in Sitecore**: the pages, items and files that were not for every visitor. See [Member-only pages](#member-only-pages).
- **Content that is not in the package**, grouped by reason, with a line for each place.
- **Unused parts of the export**: how many items and files no page uses, by branch.
- **Styling and details that changed**, such as colors in the text. The words are in the package.
- **Addresses that change.** Paths hold only `a`–`z`, digits, `-` and `_`, so `/løn og karriere` becomes `/loen-og-karriere`. Redirect the old addresses in your frontend or proxy.

Correct the mapping, delete the package and its report, and convert again until what remains is what you accept.

These never carry over:

- Merged cells, colors and tables inside tables. Tables in rich text arrive as [tables](write-text.md#add-a-table), with merged cells split and a table inside another one as lines of text. A table that only arranged text on the page becomes paragraphs. The report lists each of them.
- Images and embeds in rich text. The images are in the media library, so an editor can place them.
- Personalization (you can make [versions of a component](members-only.md#show-visitors-different-versions-of-a-component) by hand), tests, workflow states, security, publishing limits and older versions.
- Languages other than the one you convert.
- Files other than PDFs and PNG, JPEG, GIF, WebP and AVIF images, and files over 10 MB. SVG is not accepted.

### Member-only pages

**A page that not every visitor could read arrives [for members only](members-only.md), whatever role it needed.** Your site has to check that a visitor is signed in before it shows one. Nothing else is protected: shared items and the content of components show on every page that uses them. Images and PDFs are public as soon as they are imported, to anyone who has their address. You can [close a PDF](members-only.md#keep-a-pdf-for-members) afterwards. Sitecore roles do not become [member groups](members-only.md#keep-a-page-for-certain-members), so set those up in the editor.

`convert` therefore warns when the export's access rules kept visitors out, and the report lists each page, shared item, file and component:

- **Only for visitors who signed in**: a rule denies reading to Anonymous or Everyone, or stops the rights they had from above.
- **With rules for certain roles or users**: a rule names a role such as `extranet\Member`. The export does not say who is in it, so check who could read the page, and choose **Everyone** on it in the editor if anyone could.

The converter sees only rules on items in the export. Include the site's top item, because rules there apply to everything below it. It cannot see rules in your site's own code, or a field of your own such as "Members only". Check for those before you publish, and set `skip: true` for templates whose shared items or files were for members.

## Import

A package may unpack to 2 GB, with 64 MB of text, which is roughly 15,000 articles. For a larger site, `--max-size 8` allows 8 GB with 256 MB of text.

Run this where the server's `DATABASE_URL` and `BADDIE_MEDIA_STORE` are set, and [back up](backup.md) an installation that holds work first:

```sh
baddiecore import pilot.zip             # show what would change, and change nothing
baddiecore import pilot.zip --apply     # install it as drafts, all or nothing
```

Everything arrives as drafts, so nothing is public until you publish it. Tick the pages under **All pages** to publish many at once.

An import replaces the Home page only while nobody has edited it. If the output lists `page /` as kept, someone has, or the installation is from before this feature. Run it with `--force` to replace Home. Use `--force` only while no other imported page has been edited here, because it replaces those too.

To bring over later changes, export, convert to a new file with the same mapping, and import again. Pages keep their Sitecore IDs, so only what changed is updated. Pages that an editor has changed in Baddiecore are kept and listed. Pages deleted in Sitecore stay until you delete them. You can change the rest of the mapping between imports, but a shared item cannot get another item type. See [how repeated imports work](move-pages.md#on-the-command-line).

## With Compose

Put the export in `sitecore/export` in the repository folder. The CMS image has the commands:

```sh
docker compose run --rm --no-deps --user "$(id -u):$(id -g)" --volume "$PWD/sitecore:/work" \
  cms baddiecore sitecore map /work/export /work/mapping.yaml --language da
docker compose run --rm --no-deps --user "$(id -u):$(id -g)" --volume "$PWD/sitecore:/work" \
  cms baddiecore sitecore convert /work/export /work/mapping.yaml /work/pilot.zip
docker compose run --rm --volume "$PWD/sitecore:/work:ro" \
  cms baddiecore import /work/pilot.zip
```

Leave out `--user` for the import, which writes to the media volume as the server does.

## Size and time

A made-up magazine of 5,000 articles and 1,000 images of 200 KB, 21,000 files in all, took this long on two cores with the database on the same machine:

| Step | Time | Memory |
| --- | --- | --- |
| Map, which reads the files from disk first | 6 s | 50 MB |
| Convert | 5 s | 51 MB |
| Import, or show what would change | 17 s | 143 MB |
| Import again with no changes | 3 s | 144 MB |

These commands run beside the server, whose own memory they do not use. While `--apply` runs, readers and editors can open pages, but a save waits until the import is done. An import that is interrupted changes nothing and can simply run again.

`node scripts/sitecore-sample.mjs <directory> 5000 1000 200` writes the same export for a trial of your own.
