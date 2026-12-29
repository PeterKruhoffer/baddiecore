# Host it

[Back to README](../README.md)

Baddiecore is one Docker image that needs a MySQL 8.4 database and a place for images and PDFs. It runs anywhere that runs Linux containers.

| Where | Good when |
| --- | --- |
| [Your own computer](install.md) | You want to try it, or build a site with it |
| [A Linux server](linux-server.md) | You want one machine with a fixed price. Docker Compose runs everything, with HTTPS |
| [Railway](railway.md) | You want someone else to run the servers, with few steps |
| [Azure](azure.md) | Your organization uses Azure. Uses Container Apps, managed MySQL and Blob Storage |
| [AWS](aws.md) | Your organization uses AWS. Uses EC2 and S3, and RDS if you want |

On other hosts, run the image `ghcr.io/peterkruhoffer/baddiecore:latest`, send traffic to port 3000, check `/health`, and fill in the [settings](settings.md).

## Before others can reach it

The guides above do most of this. Check it on any other host.

- **HTTPS.** Put a proxy with a certificate in front, and never offer the sign-in page over plain HTTP. The proxy must pass on the original `Host` header.
- **`BADDIE_ORIGIN`** is the public `https://` address. The CMS ignores headers such as `X-Forwarded-Host`.
- **Uploads.** The proxy must accept requests of at least 10 MB. nginx stops at 1 MB unless told otherwise.
- **Sign-in attempts.** Limit how often one visitor can call `/api/login`, and `/api/oauth/*` and `/mcp` if [agents](agents.md) may connect. The CMS limits attempts per username, not per visitor. The Linux guide has an [nginx example](linux-server.md#limit-sign-in-attempts).
- **Backups** of both the database and the files, and [one restore](backup.md#restore) to see that they work.
- **Always on.** Hosts that stop a program when nobody visits also stop scheduled publishing. Keep at least one instance running.

## Run several servers

Several servers can share one database, with files in S3 or Azure Blob Storage instead of a folder. Sign-ins work on all of them, a change that goes live shows on all of them, and a scheduled page is published once. Only the count of wrong passwords is kept per server.

When you upgrade, wait until every server runs the new version before anyone shares a preview link. A server with version 0.1.0 ignores the [visitor](members-only.md#preview-as-a-visitor) that the link was made for.

## Limits

This is an early version.

- **Files:** images and PDFs up to 10 MB. No video, SVG or office documents. PNG and JPEG are [stored as WebP](images-and-pdfs.md#what-happens-to-an-uploaded-image).
- **Members:** a page can be for [members only](members-only.md), but your own site does the sign-in. Images stay public, and so does a PDF unless an editor closes it.
- **Languages:** one language per installation.
- **The built-in site** writes each page's title, description and other head tags on the server, but draws the page itself in the browser. For a site that must be complete without JavaScript, use [your own site](first-site.md).
- **Extensions** are changes to the source; there is no plugin system.
- **Busy servers:** one server works on at most 16 editing requests and 12 uncached public reads at once. More editing requests wait for up to 10 seconds, and more reads for up to a second, before they get status 503. Writes happen one at a time.
- **Memory:** published content stays in memory, up to 32 MB per server, until something goes live or offline. After you change the database by hand, readers can see the old content for up to 60 seconds; restart the server to show the change at once. After you change page fields in `snapshots`, also delete the page's rows in `live_fields` and set its `indexed` to 0 before you restart, because listings find pages through that table. After you change a draft in `pages` or `items`, raise the `revision` in its data, or the CMS may let someone delete a file that the draft uses.
- **API clients** that change templates or component types without `If-Match` can overwrite a newer version.
