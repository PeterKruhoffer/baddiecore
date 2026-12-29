# Settings

[Back to README](../README.md)

Baddiecore reads its settings from environment variables when it starts. With Docker Compose, put them in `.env`, one `NAME=value` per line, and run `docker compose up -d` after a change. Only `DATABASE_URL` is always required, and Compose fills it in for you. An empty value counts as not set.

## The server

| Setting | What it does | When not set |
| --- | --- | --- |
| `DATABASE_URL` | The MySQL 8.4 database, as `mysql://user:password@host:3306/database`. See [connect to MySQL](#connect-to-mysql). | The server does not start |
| `BADDIE_ADMIN_PASSWORD` | Creates the first account, `admin`, with this password. It works only while no administrator has a password, so changing it later does nothing. Use at least 8 characters. See [first administrator](authentication.md#first-administrator). | The server does not start until an administrator can sign in |
| `BADDIE_ORIGIN` | The address in the browser, such as `https://cms.example.com`, without a path. The CMS uses it in canonical links, the sitemap and agent sign-in, and refuses changes sent from other addresses. **Set it on every installation that others can reach.** | The CMS trusts the `Host` of each request |
| `BADDIE_SECURE_COOKIE` | `true` sends sign-in cookies over HTTPS only; `false` allows HTTP. | On when `BADDIE_ORIGIN` starts with `https://`, otherwise off |
| `BADDIE_LANG` | The language of the built-in site, such as `da` or `en-GB`, for screen readers and search engines. | `en` |
| `BADDIE_MEDIA_STORE` | Where images and PDFs are kept. See [media storage](#media-storage). | The folder `media`, which is `/app/media` in the Docker image |

## Your own frontend

| Setting | What it does | When not set |
| --- | --- | --- |
| `BADDIE_CONTENT_API_KEY` | The key your frontend [reads published content](headless.md#configure-api-keys) with. At least 32 characters. | The content API refuses every request |
| `BADDIE_COMPONENT_API_KEY` | The key your frontend [registers component types](headless.md#register-your-apps-component-types) with. At least 32 characters, and not the content key. | The API for registering refuses every request |
| `BADDIE_PREVIEW_URL` | The [preview route](headless.md#preview-drafts-in-your-app) of your frontend. Needs `BADDIE_CONTENT_API_KEY`. **It also turns off the built-in site**, because your frontend is then the site. | Editors work on the built-in rendering, and the built-in site is on |
| `BADDIE_WEBHOOK_URL` | The address that hears about every change to published content. See [webhooks](headless.md#refresh-your-app-when-content-changes). | No webhooks |
| `BADDIE_WEBHOOK_SECRET` | Signs the webhooks. At least 32 characters. Set it together with `BADDIE_WEBHOOK_URL`. | No webhooks |
| `BADDIE_REVIEW_WEBHOOK_URL` | The address that hears about submissions and decisions, such as a Microsoft Teams channel. See [tell a chat about reviews](headless.md#tell-a-chat-about-reviews). | Only an open admin tells people |

## Single sign-on

These let editors [sign in with their work account](authentication.md#single-sign-on). Set the first three together with at least one of the lists, and set `BADDIE_ORIGIN`. The server does not start when some are missing.

| Setting | What it does | When not set |
| --- | --- | --- |
| `BADDIE_OIDC_ISSUER` | The address of your OpenID Connect provider, exactly as the provider writes it. | Only local accounts can sign in |
| `BADDIE_OIDC_CLIENT_ID` | The ID that the provider gave the CMS. | Required with the issuer |
| `BADDIE_OIDC_CLIENT_SECRET` | The secret that the provider gave the CMS. | Required with the issuer |
| `BADDIE_OIDC_ADMINS` | The groups or roles at the provider whose people become administrators, separated by commas. | Nobody becomes one through the provider |
| `BADDIE_OIDC_REVIEWERS` | The same for reviewers. | Nobody becomes one through the provider |
| `BADDIE_OIDC_EDITORS` | The same for editors. | Nobody becomes one through the provider |
| `BADDIE_OIDC_CLAIM` | The part of the provider's ID token that lists a person's groups or roles. | `groups` |
| `BADDIE_OIDC_LABEL` | The text on the sign-in button. | `Sign in with your work account` |

## AI agents

| Setting | What it does | When not set |
| --- | --- | --- |
| `BADDIE_MCP` | `true` lets members [connect AI agents](agents.md). | Off |

## Ports and files

You rarely need these with Docker.

| Setting | What it does | When not set |
| --- | --- | --- |
| `PORT` | The server listens on this port, on every network address. | `3000` in the Docker image |
| `BADDIE_BIND` | The exact address and port to listen on, such as `127.0.0.1:4000`. Used instead of `PORT`. | `127.0.0.1:3000` when `PORT` is not set either |
| `BADDIE_STATIC` | The folder with the built admin and site. | `web/dist`, and `/app/web` in the Docker image |

## Only for Docker Compose

`compose.yaml` reads these from `.env`. The program itself does not know them.

| Setting | What it does | When not set |
| --- | --- | --- |
| `MYSQL_PASSWORD` | The password that the CMS uses for its database. It becomes part of `DATABASE_URL`, so use letters and digits only. MySQL keeps the value from its first start. | Compose stops with an error |
| `MYSQL_ROOT_PASSWORD` | The password of the database's own administrator. | Compose stops with an error |
| `COMPOSE_PROFILES` | `https` also starts Caddy, which serves `BADDIE_ORIGIN` over HTTPS. See [host it on a Linux server](linux-server.md). | Only the CMS and MySQL start |
| `CMS_PORT` | The port on this computer for the CMS. | `3000` |
| `MYSQL_PORT` | The port on this computer for MySQL. | `3306` |

## Connect to MySQL

Baddiecore needs MySQL 8.4 and an empty database. It creates its tables on the first start, and updates them when you [upgrade](backup.md#upgrade).

A password with characters such as `@`, `/` or `#` must be percent-encoded in the URL. Letters and digits need nothing.

To encrypt the connection, add one of these to the end of `DATABASE_URL`. Without them the connection is not encrypted, which is fine inside one machine or a private Docker network.

| Add | For |
| --- | --- |
| `?danger_skip_domain_validation=false` | A server with a certificate from a public authority, such as Azure Database for MySQL. The connection is encrypted and the certificate fully checked. The name is the MySQL driver's: `true` would skip a check, and `false` keeps it. |
| `?root_cert_path=/path/to/ca.pem` | A server with a certificate from an authority of its own, such as Amazon RDS. The file holds that authority's certificate. |

Parameters of other programs, such as `ssl-mode` or `sslmode`, stop the server with a message that names them. The server opens connections when it needs them, up to `pool_max`, which is 100 unless the URL sets it and must be at least 32.

When MySQL does not answer at startup, the server logs `waiting for MySQL` and tries again every second. A connection whose MySQL machine or network vanished fails after about 15 seconds. To change that, set `tcp_connect_timeout_ms`, `tcp_keepalive_time_ms` or `tcp_user_timeout_ms`. The server asks MySQL to end connections that are idle for 60 seconds, so when one of several servers dies during a save, the others can save again after a minute.

## Media storage

MySQL keeps the names and descriptions of images and PDFs. The files themselves go to the place that `BADDIE_MEDIA_STORE` names:

| Value | Where the files go |
| --- | --- |
| not set | The folder `media` where the program runs. In the Docker image that is `/app/media`; put a volume there, as Compose does with `media_data`. For one server only. |
| `file:///var/lib/baddiecore/media` | A folder with a full path. |
| `s3://bucket` or `s3://bucket/folder` | Amazon S3, or a store that works the same way, such as Cloudflare R2, Railway Buckets, Hetzner, Backblaze B2, Garage or SeaweedFS. |
| `az://container` or `az://container/folder` | Azure Blob Storage. |

**S3** needs `AWS_REGION`. On EC2, ECS or Fargate, give the machine or task a role that may read, write and delete in the bucket; no key is needed. Elsewhere, set `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`. For a store other than Amazon's, also set `AWS_ENDPOINT` to its address. If the store puts the bucket name in the host name, include it in `AWS_ENDPOINT` and set `AWS_VIRTUAL_HOSTED_STYLE_REQUEST=true`.

**Azure** needs `AZURE_STORAGE_ACCOUNT_NAME`. On App Service, Container Apps, AKS or a virtual machine, give the app a managed identity with the role Storage Blob Data Contributor; no key is needed. If you made the identity yourself (user-assigned), set `AZURE_CLIENT_ID` to its client ID. Elsewhere, set `AZURE_STORAGE_ACCOUNT_KEY`.

The storage library knows more `AWS_*` and `AZURE_*` settings, listed in its documentation for [S3](https://docs.rs/object_store/latest/object_store/aws/enum.AmazonS3ConfigKey.html) and [Azure](https://docs.rs/object_store/latest/object_store/azure/enum.AzureConfigKey.html). Compose passes on only the ones named above; add others to `compose.yaml`.

The bucket or container can stay private, because browsers get the files from the CMS, under `/media/`. A file never changes, so a CDN in front of the CMS, such as Cloudflare or Azure Front Door, can keep it for a year.

The CMS does not move files when you change this setting. See [move files to a bucket](backup.md#move-files-to-a-bucket).

### How images are stored

**An uploaded PNG or JPEG becomes a WebP, and the uploaded file is not kept.** The WebP has the same width and height and looks the same, at about half the size for photos and less for most screenshots. Keep your own copy of files you may want to edit again. An image over 25 megapixels is made smaller, to 25.

Uploading also removes what cameras and editing programs write into a file, such as the place, the time and the camera. Only the color profile stays, because without it colors look wrong.

**Version 0.1.0 stores every image exactly as uploaded, the place included**, and visitors can read it there. On that version, remove the place before you upload a photo.

Some images keep their format: GIF, WebP and AVIF, animated PNG, CMYK JPEG, progressive JPEG over 25 megapixels, damaged files, and any PNG or JPEG that would be larger as WebP. They lose the same information, **except GIF and AVIF, which are stored exactly as uploaded**.

Images that were in the library before the CMS converted uploads do not change, and neither do files that come with an imported package or Sitecore export. Visitors still get smaller copies of them. To convert one and remove its information, upload it again and choose the new file.

### Smaller copies of images

Visitors get PNG, JPEG and WebP images as WebP copies of 640, 1600 or 2400 pixels wide, whichever suits their screen. The CMS makes a copy the first time someone asks for it, which takes up to about a second, and keeps it beside the image as `<id>-640`, `<id>-1600` or `<id>-2400`. Deleting an image deletes its copies, and a copy that you delete yourself is made again. An animation, a damaged image and an image whose copy would not be smaller are served as they are.

The CMS works on one image at a time, uploads included. An upload takes up to about 3.5 seconds and 100 to 200 MB of memory for that moment, and a progressive JPEG of 24 megapixels about 220 MB. A smaller copy takes 10 to 60 MB.
