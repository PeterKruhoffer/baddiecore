# Move pages between installations

[Back to README](../README.md)

Move pages from one installation to another, such as from test to production, with a zip file called a content package. It holds the pages, all pages below them, and the templates, types and shared items they use. Only administrators can do this.

**Nothing goes live.** The pages arrive as drafts, and you publish them as usual. Pages and items keep their IDs, so a newer package updates the same ones.

Bring changes to templates and types over [through Git](content-cli.md) first. If you do not use Git, the command line below brings them along.

| | In the browser | On the command line |
| --- | --- | --- |
| Size | 1 MB, which holds a lot of text | 2 GB, or more if you allow it |
| Images and PDFs | Left out | Included |
| Templates and types | Adds the ones that are missing | Also updates the ones it brought earlier |
| Edits made on the target | Replaced in the draft | Kept, and listed |

## In the browser

1. In **All pages**, choose **Export** on a row. The `/` row exports the whole site, with every shared item.
2. On the other installation, choose **Import package**, pick the zip, and choose **Install package**.

If something does not fit, nothing is installed and the message says why. A page that uses an image or PDF which the target lacks is refused. Remove those before you export and choose them again in the new drafts, or use the command line.

## On the command line

Run the commands where the server's `DATABASE_URL` and `BADDIE_MEDIA_STORE` are set, because they read and write the files directly:

```sh
baddiecore export /news news.zip          # /news, every page below it, and all they use
baddiecore import news.zip                # show what would change, and change nothing
baddiecore import news.zip --apply        # install it as drafts, all or nothing
```

A package may unpack to 2 GB, with 64 MB of text, which is roughly 15,000 articles. For a larger one that you trust, `--max-size 8` allows 8 GB with 256 MB of text.

You can import the same package, or a newer one, again:

- What did not change is left alone.
- What changed in the package is updated, with a new draft revision.
- What someone changed or deleted in the CMS since the last import is kept and listed. `--force` replaces it with the package's version.

An import never deletes. Readers and editors can use the site while it runs, but saving waits until it is done.

## Who can read an imported page

A package says whom each page and component is for. A package from before that setting, or one made by hand, may not say. Then a page you already have keeps its setting, and a new one gets the setting of the nearest page above it.

Version 0.1.0 refuses packages from a newer version.
