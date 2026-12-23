# Deployment and operations

[Back to README](../README.md)

## Run in a Linux container

Use Docker Compose on Linux, or OrbStack on macOS. Create an untracked `.env` with `BADDIE_ADMIN_PASSWORD`, `MYSQL_PASSWORD`, and `MYSQL_ROOT_PASSWORD` set to separate long unique passwords. Use URL-safe passwords, for example generated with `openssl rand -hex 32`, because the app password is embedded in `DATABASE_URL`. Then run:

```sh
docker compose up --build -d
```

Open `http://localhost:3000/admin`. Nothing is published initially. Open Home, edit its components, and publish to make `/` available. The CMS container runs as a non-root user. MySQL persists content in the `mysql_data` volume, and uploaded files live in the `media_data` volume. Never run `docker compose down -v` unless you intend to delete that data. Both exposed ports bind to loopback only.

For an Internet-facing installation, put a TLS reverse proxy in front of the loopback-bound port, preserve the original Host header, set `BADDIE_ORIGIN` to the public HTTPS address, and rate-limit `/api/login` at the proxy. Allow request bodies of at least 10 MiB for `/api/admin/media`, the media upload route; some proxies, such as nginx, default to 1 MB. Do not expose the admin login over plain HTTP. `BADDIE_ADMIN_PASSWORD` creates the first `admin` account; sign in as `admin` and add other members under Organization. See [authentication](authentication.md) for accounts, recovery and custom providers. Sessions are stored in MySQL, expire after 12 hours and survive restarts.

Origin checks compare the scheme, host, and effective port. `BADDIE_ORIGIN=https://cms.example.com` pins the browser-facing origin and turns on secure cookies. Without it, the server uses the preserved Host header and requires HTTPS when secure cookies are enabled, HTTP otherwise. Forwarded headers do not override this policy. Repeated failed sign-ins for one username return 429 for 15 minutes. Keep the proxy's per-client login rate limit in place.

## Deploy to Railway

The root Dockerfile builds both the server and frontend. `.railway/railway.ts` declares a `baddiecore` service and a `MySQL` 8.4 database in the linked project, connects `DATABASE_URL` to MySQL's private `MYSQL_URL`, sets `BADDIE_ORIGIN` to the service's Railway domain, enables secure cookies, lets members [connect AI agents](agents.md) with `BADDIE_MCP`, and configures `/health`. The server listens on port 8080; do not set `BADDIE_BIND` on Railway.

With a current Railway CLI, authenticate with `railway login` and create or link the intended project. Set a long unique `BADDIE_ADMIN_PASSWORD` as a shared variable in that project's environment. Keep it out of source control and chat logs. Then review and apply the configuration:

```sh
npm ci --prefix .railway
railway config plan
railway config apply
railway domain --service baddiecore --port 8080
railway up --service baddiecore
```

Create the domain before the first `railway up`: without one, `BADDIE_ORIGIN` is invalid and the server refuses to start. If you add a custom domain, check that `BADDIE_ORIGIN` names the address your visitors use, and redeploy.

Review the target project/environment and plan before applying, especially when linking an existing project. **Do not apply this to a project whose database already runs MySQL 9**: MySQL 8.4 cannot open its data. Export the data with `mysqldump` and import it into a new 8.4 database instead. Applying creates billable services. The configuration has no GitHub source, so uploads deploy the current checkout rather than an older remote branch. Open the resulting HTTPS domain at `/admin` and sign in as `admin`. The configuration also creates a Railway Bucket named `media` for uploaded images and points the CMS at it through `BADDIE_MEDIA_STORE` and the `AWS_*` variables. Railway buckets are private; the CMS serves images itself at `/media/{id}`. Railway's own database backups need its Pro plan; on other plans, schedule `mysqldump` yourself. Test restores either way. The CMS needs no volume.

Railway's current [Infrastructure as Code](https://docs.railway.com/infrastructure-as-code) replaces the deprecated `railway.toml` format. See [Railway's agent setup guide](https://railway.com/agents) for CLI authentication and agent integration.

This version requires MySQL 8.4. It creates tables and seeds a new database on startup. It does not import an existing SQLite database. Back up any old SQLite `content` volume and migrate its content separately before switching an existing site; do not delete that volume.

## Server configuration

`DATABASE_URL` is required. Unless its query string sets them, the server opens database connections on demand (`pool_min=1`) and reuses them without a reset (`reset_connection=false`); `pool_max` must stay at least 32. `BADDIE_ADMIN_PASSWORD` is required until an administrator has a password. See [authentication](authentication.md) for account settings, and [headless integration](headless.md) for API keys, `BADDIE_PREVIEW_URL`, and the `BADDIE_WEBHOOK_URL` and `BADDIE_WEBHOOK_SECRET` webhook settings. `BADDIE_MCP=true` lets members [connect AI agents](agents.md); it is off by default.

`BADDIE_BIND` overrides the listener; otherwise `PORT` selects `0.0.0.0:$PORT`, falling back to `127.0.0.1:3000` when absent. `BADDIE_STATIC` defaults to `web/dist`, and `BADDIE_SECURE_COOKIE` to true when `BADDIE_ORIGIN` is an HTTPS address and false otherwise. The Docker image sets `PORT=3000` and `BADDIE_STATIC=/app/web`. `BADDIE_DB` is no longer used. `/health` checks database access.

The built-in site is on until you set `BADDIE_PREVIEW_URL`; see [headless integration](headless.md#keep-pages-off-the-cmss-own-address). `BADDIE_LANG` sets its `<html lang>`, such as `da` or `en-GB`, and defaults to `en`. The canonical links, Open Graph URLs, `/sitemap.xml` and `/robots.txt` use `BADDIE_ORIGIN` when set and the request's Host otherwise, so set `BADDIE_ORIGIN` to the public origin in production.

### Media storage

MySQL keeps media metadata such as filenames and alt text. The images and PDFs go to the media store that `BADDIE_MEDIA_STORE` names:

| Value | Store |
| --- | --- |
| unset | The `media` folder in the working directory, `/app/media` in the Docker image. Mount a volume there; compose mounts `media_data`. One instance only. |
| `file:///var/lib/baddiecore/media` | A folder at an absolute path. |
| `s3://bucket` or `s3://bucket/prefix` | AWS S3 or any S3-compatible store, such as Cloudflare R2, Railway Buckets, Hetzner, Backblaze B2, Garage or SeaweedFS. Set `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_REGION`, plus `AWS_ENDPOINT` for stores other than AWS. |
| `az://container` or `az://container/prefix` | Azure Blob Storage. Set `AZURE_STORAGE_ACCOUNT_NAME`. On App Service, Container Apps or AKS, give the app a managed identity with the Storage Blob Data Contributor role on the container instead of a key; otherwise set `AZURE_STORAGE_ACCOUNT_KEY`. |

The CMS reads every other `AWS_*` or `AZURE_*` setting its storage library supports, such as `AWS_VIRTUAL_HOSTED_STYLE_REQUEST` or `AZURE_STORAGE_USE_EMULATOR`. A bucket or container can stay private, because browsers load images and PDFs through the CMS under `/media/`. Those responses never change, so a CDN in front of the site, such as Azure Front Door or Cloudflare, can cache them for a year. Serving a file reads only the media store, never MySQL. On Azure App Service, the container's own disk is wiped on restart, so use Blob Storage there.

## Backups and operating limits

Back up MySQL with `mysqldump --single-transaction` or Railway's database backups (Pro plan), and back up the media store separately: the `media_data` volume or folder with a file backup tool, or the bucket with its provider's versioning, replication or backups. Database backups contain media metadata but not the files. Files never change after upload, so incremental file backups stay small. Test restores of both before relying on backups. Tables use InnoDB. Database transactions serialize validation and writes through a lock row, including during overlapping deployments. Startup applies pending [schema migrations](development.md#change-the-database-schema) under the same lock; back up before upgrading.

Current limits include no image resizing, no uploads other than images and PDFs (so no video, SVG or office documents), localization, or plugin loading. On the built-in site the server writes each page's title, description and other head tags, but the page body renders in the browser. API clients that update templates or component types without `If-Match` can overwrite a newer version. A weekly run measures performance. Admin and CLI operations are serialized; public content and health checks do not take the CMS lock. The server runs at most 16 editorial and 12 public database jobs at once. Further editorial jobs get 503 immediately; further public reads queue, and get 503 after one second. Responses with published content stay in memory, up to 32 MB per server, until something goes live or comes offline. After you restore or edit the database by hand, readers can see the old content for up to 60 seconds; restart the server to show the change at once. Sign-in and session queries queue for 4 dedicated connections.
