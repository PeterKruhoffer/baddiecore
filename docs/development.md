# Development and extensions

[Back to README](../README.md)

## Run locally

Install Git, Docker, [rustup](https://rustup.rs), [Node](https://nodejs.org) and [pnpm](https://pnpm.io/installation). `rust-toolchain.toml` pins the Rust version, and rustup installs it on first use. `.node-version` pins Node, and `web/package.json` pins pnpm. `scripts/check` fails when the Dockerfile drifts from these pins.

The commands below are for a Mac or Linux terminal. On Windows, use Git Bash.

Clone the repository, write passwords to `.env`, and start only the database. If the CMS from [Install](install.md) runs on this computer, stop it with `docker compose stop cms` in its folder, because both use port 3000.

```sh
git clone https://github.com/PeterKruhoffer/baddiecore && cd baddiecore
for name in BADDIE_ADMIN_PASSWORD MYSQL_PASSWORD MYSQL_ROOT_PASSWORD; do
  echo "$name=$(openssl rand -hex 32)"
done > .env
docker compose up -d --wait mysql
```

Start the server. It does not read `.env` by itself, so the first line loads it:

```sh
set -a; . ./.env; set +a
export DATABASE_URL="mysql://baddiecore:$MYSQL_PASSWORD@127.0.0.1:${MYSQL_PORT:-3306}/baddiecore"
cargo run
```

In a second terminal, start the admin:

```sh
pnpm --dir web install --frozen-lockfile
pnpm --dir web run dev
```

Open `http://localhost:5173/admin` and sign in as `admin` with the `BADDIE_ADMIN_PASSWORD` from `.env`. Changes in `web/` show at once; after a change in `src/`, stop `cargo run` and start it again.

Vite+ proxies the API to the Rust server. A production build uses `pnpm --dir web run build`; Rust then serves `web/dist` directly. `.agents/setup` installs dependencies and builds both parts in an Amp orb. Vite+ runs through the project-local `vp` CLI, so no global Vite+ installation is required.

See [Settings](settings.md) for environment variables and [CONTRACT.md](../CONTRACT.md) for the JSON API.

## Checks and tests

Run every check with one command. CI runs the same command.

```sh
scripts/check                     # all steps, with a pass/fail and time per step
scripts/check lint clippy         # only the named steps
CHECK_MYSQL=docker scripts/check  # start a throwaway mysql:8.4 for the API tests
```

The API tests need `TEST_DATABASE_URL` pointing to a disposable MySQL 8.4 server, with credentials allowed to create and drop databases, and no database name or query string, for example `mysql://root:<password>@127.0.0.1:3306`. Each test creates a uniquely named `baddie_test_*` database and drops it afterward. Do not point tests at production.

The browser tests use mock API responses and need no database. They need Chromium, from `pnpm --dir web exec playwright install chromium` or from `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH`. In an orb the script uses agent-browser's Chrome.

The `lint` step catches mistakes that reached this repository before. Each error names its fix.

`scripts/check examples` builds the four apps in `examples/` against a real CMS. It starts this checkout's server with its own database, fills it with a small site, and checks what each app gives visitors, search engines and editors: the pages, the menu, SEO tags, redirects, the sitemap, missing pages, drafts, and when a publish shows. It takes about a minute and a half and downloads packages, so it is not part of `scripts/check`; CI runs it as a separate job. `EXAMPLES="astro next-app" scripts/check examples` checks only those. `INSTALL_DATE` in `tests/examples.mjs` limits which package versions it installs.

## Make a release

`.github/workflows/release.yml` builds a release from a tag. It runs every check, builds the Docker image for Intel and ARM processors, installs it with Compose, and backs it up and restores it. Then it publishes:

- the image, as `ghcr.io/peterkruhoffer/baddiecore:<version>` and `latest`;
- a [GitHub release](https://github.com/PeterKruhoffer/baddiecore/releases) with the notes from `CHANGELOG.md`;
- `baddiecore-compose.tar.gz`, which holds `compose.yaml` with that image and the scripts, for people who do not need the source;
- the program for Linux on Intel and ARM processors, each with the admin and the licenses.

To see that a release would work, choose **Run workflow** on the Release workflow in GitHub's **Actions** tab. That builds and tests everything and publishes nothing.

To publish one:

1. Set the version in `Cargo.toml`, and run `cargo check` so that `Cargo.lock` follows. Raise the middle number when people must do something to upgrade or when there are new features, and the last number for fixes.
2. In `CHANGELOG.md`, give the lines under **Unreleased** a heading with the version, such as `## 0.2.0`.
3. Commit, push, and wait until CI passes. Then run `git tag v0.2.0` and `git push origin v0.2.0`.

A version with a hyphen, such as `0.2.0-rc.1`, becomes a pre-release and does not move `latest`.

### Publish the kit

`kit/` is an npm package of its own, `@baddiecore/kit`, with its own version in `kit/package.json`. Nothing publishes it automatically, and it is not on npm yet.

1. Once: sign in at npmjs.com, create the free organization `baddiecore`, and run `npm login`.
2. Raise the version. Until 1.0, raise the middle number for a change that apps have to follow.
3. Run `scripts/check web-install node-test examples`. It installs the kit in every example the way npm does.
4. In `kit/`, run `npm publish --dry-run` and read the list of files. Then run `npm publish`.

## Test single sign-on

`tests/sso.rs` runs with the other API tests, against a stand-in provider that can also lie, for example with forged and expired tokens. `scripts/check sso` signs in through a real one: it starts Keycloak and MySQL in Docker, closes an account, takes away a group and stops the provider. It takes about three minutes, so it is not part of `scripts/check`; CI runs it as a separate job.

To try it yourself, build the server and the admin and run `node tests/keycloak.mjs --keep`. It prints the address and the people you can sign in as.

## Check the tool descriptions on a model

Agents choose tools by their descriptions, so test a change to them on a real model. `scripts/mcp-cases.mjs` gives Claude Code each request in `tests/mcp-cases.json` and checks which tools it called. It uses your Claude account and costs money, so `scripts/check` does not run it. Use a throwaway site, because the cases edit pages:

```sh
MCP_URL=http://localhost:3000/mcp MCP_TOKEN=<read and write token of an administrator> node scripts/mcp-cases.mjs
```

## Third-party licenses

The image build collects the license texts of everything it ships. `scripts/crate-licenses` prints those of the Rust crates and fails when a crate has no license file. Vite writes those of the bundled JavaScript to `web/dist/third-party-licenses.md`; `web/public/stylex-license.txt` adds the text the StyleX package leaves out. If you hand someone a build made without the Dockerfile, include both. Before adding a dependency, font or image, check that its license allows use in an MIT project.

## Performance

`scripts/perf/run` measures build time, binary size, request speed and memory for this checkout. It builds a release binary, starts a throwaway MySQL with 300 published pages, checks that each route returns the seeded content, drives the routes with a pinned `oha` (installed on first use), and prints one line per measurement. The `uncached_*` lines ask for a new address each time, so the memory cache cannot answer them. A run fails when any request gets an unexpected status or a transport error; raw results go to `$PERF_OUT`. Pass binary paths to compare builds against the same data, for example a binary from `main` and one from your branch. Compare runs only on the same machine type.

`scripts/perf/site` measures how much traffic one machine serves. It publishes a news site of 500 articles with images, authors, categories, related articles and a shared footer, then sends the requests its visitors cause at 10, 50, 100 and 200 connections, five rounds each, while an editor publishes an article every two seconds. It sends each load twice: as visitors would, so most responses come from memory, and with every address unique, so the server builds each response. It prints requests per second, p50, p99, failed requests, the CPU each process used, and the server's binary size and memory. `scripts/perf/seed_site.py` describes the site and the traffic.

## Frontend styles

Component styles live beside their components in `stylex.create` declarations and use `stylex.attrs` for Solid's DOM attributes. Shared controls live in `web/src/common.stylex.ts`; `styles.css` contains only the document reset. `web/src/theme.css` holds the admin's colors as variables for light and dark mode. `web/src/admin/desk.css` holds defaults for elements that many admin screens have, such as headings and the hover of buttons. It is not in a CSS layer, so its rules beat StyleX; write new styles with `stylex.create`, because the `lint` step fails when that file grows. Use explicit color and border properties, and compose conditional styles through `stylex.attrs`. The StyleX plugin runs before Solid and extracts production CSS. Run `pnpm --dir web run fmt` to format the frontend with Vite+.

## Marketing and docs site

`site/` builds the public site as static files, separately from the CMS. Its docs pages are rendered from `docs/`, `CONTRACT.md` and `GLOSSARY.md`, so edit those files and not a copy. `scripts/docs-screenshots.mjs` takes the pictures in the guide for editors again; run it when the admin looks different. Its colors are the admin's, copied from `web/src/theme.css` during the build. The benchmark figures on the landing page come from `site/numbers.json`. The menu is the `menu` list in `site/build.mjs`. A link in the docs to a missing file or heading fails the build, which `scripts/check site` runs. `scripts/check site-test` opens the article editor on the landing page, which runs files from `web/src` and `kit/`, and publishes a change in it.

```sh
pnpm --dir site install
pnpm --dir site run dev      # http://localhost:4321, rebuilds when the docs or the site change
```

Each push to `main` that passes the checks deploys the site to [baddiecore-site.peter-kruhoffer.workers.dev](https://baddiecore-site.peter-kruhoffer.workers.dev). The `deploy-site` job in `.github/workflows/ci.yml` does this with the repository secret `CLOUDFLARE_API_TOKEN`; `site/wrangler.jsonc` holds the Cloudflare settings.

## Add renderers

Add renderer names to the Rust `Renderer` enum, the frontend `RendererName` type, and the `renderers` map in `web/src/components/Renderer.tsx`. Define their fields through the component type editor. Built-in renderers use the keys `title`, `body`, `eyebrow`, `button_label`, and `button_url` where applicable. Hero, text and callout also display a media field named `image` and a file field named `file`. Arbitrary extra fields are stored but need renderer code to display them. Text is escaped; this version does not accept executable templates or raw HTML.

To add a node or mark to rich text, change `src/richtext.rs`, `web/src/admin/RichTextEditor.tsx` and `web/src/components/RichText.tsx` together.

## Supply your own authentication

OpenID Connect is [built in](authentication.md#single-sign-on). To use something else, such as SAML or a reverse proxy that authenticates users, implement `auth::AuthProvider` and pass `Arc::new(your_provider)` to `AppState::open_with_auth` in `src/main.rs`. No content handlers need changing. This is a Rust source extension, not a runtime plugin.

- `authorize(&HeaderMap)` returns an `Editor { id }` after validating identity. Use a stable provider ID, not email. Return 401 for absent or invalid credentials. The CMS resolves local membership inside each content transaction and returns 403 for unknown identities. CMS middleware puts the identity in request extensions and preserves its same-origin mutation checks.
- `routes()` returns a state-bound Axum `Router` for login, logout and callbacks. Match the frontend contract in [CONTRACT.md](../CONTRACT.md). Redirect-based providers can reuse the existing login UI by returning `{"method": "redirect", "label": "..."}` from `GET /api/auth/config` and starting sign-in at `GET /api/login`. Logout may return `{"redirect_url": "..."}` to end a hosted session.
- Your provider owns session expiry, revocation, CSRF protection for its routes, and secure credential storage. If using proxy identity headers, block direct backend access and make the trusted proxy strip client-supplied identity headers before setting its own.
- Add members under Organization using the provider's user IDs. To create the first administrator, run `baddiecore reset-admin <provider-user-id>`. The password it sets is unused by your provider.

CMS routes use `AuthProvider::origin_policy`, which defaults to `BADDIE_ORIGIN` and `BADDIE_SECURE_COOKIE`. Override it with `OriginPolicy::new` for configuration supplied in Rust.

The built-in implementation lives in `src/auth.rs` and `src/auth/`.

## Change the database schema

Startup applies schema changes from the `MIGRATIONS` list in `src/db.rs`. Statement N is version N; the `schema_migrations` table records which versions a database has applied, and each instance runs only the newer ones. The server and CLI apply migrations while holding the shared lock row, so overlapping deployments and CLI runs don't apply a statement twice. Versions 1–10 are the baseline schema. Databases created before versioning adopt the baseline on their next start.

To change the schema, append one SQL statement to the end of `MIGRATIONS`, after a `// N:` comment line with its version. The `lint` step checks the numbers. For example, if the last version is 48:

```rust
const MIGRATIONS: &[&str] = &[
    // ... existing entries, unchanged ...
    // 49: the browser of each session.
    "ALTER TABLE sessions ADD COLUMN user_agent VARCHAR(255) NULL",
    // 50: finds expired sessions.
    "CREATE INDEX sessions_expires ON sessions(expires_at)",
];
```

- Never edit, reorder or remove an entry that has run anywhere. Fix mistakes with a new entry.
- Use one statement per entry. MySQL commits DDL immediately, so a multi-statement entry could apply partly. If a statement fails, startup stops and later entries don't run. Fix the database or the statement before restarting.
- A server can stop after MySQL commits an entry and before it is recorded; the next start then runs the entry again. `is_applied` in `src/db.rs` names the MySQL errors that mean the change is already in place, and a test stops at every entry to check it.
- Give new columns a default or allow NULL, so existing rows and older instances still running during a deployment keep working. Name the columns in every `INSERT` so added columns don't break it.
- Don't alter `cms_lock`; migrations run while holding its lock.
- Write DDL for MySQL 8.4. The tests refuse MariaDB and other MySQL versions.
- Back up the database before deploying a migration.

Versions are list positions, so a fork and upstream can both claim the next number. A database skips every version it has recorded, whatever statement sits there now. When a merge brings upstream entries at versions your databases already applied, keep your applied entries in place and append upstream's statements after them.

To draw components in your own app instead, see [Edit on the page](edit-on-the-page.md).
