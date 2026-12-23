# Baddiecore

### The only reason this project exists is because Sitecore, for some reason, have decided not to use AI to rewrite their self hostable version into something that can run on linux 🙃

> This project is AI-generated. And so is everytihing in this README.

A self-hosted CMS you can run in a Linux container and extend in source. It uses a Rust/Axum server, MySQL 8.4, and a Solid 2 editor styled with StyleX.

Editors build pages from templates and reusable components, save drafts, and publish or submit for review. Use the built-in site or fetch published content from your own app through the headless API.

This is an early version. See [current limits](docs/deployment.md#backups-and-operating-limits) before using it for a production site.

## Quick start

Use Docker Compose on Linux, or OrbStack on macOS.

1. Get the code:

   ```sh
   git clone https://github.com/PeterKruhoffer/baddiecore
   cd baddiecore
   ```

2. Create an untracked `.env` in the repository root with separate long, unique passwords:

   ```dotenv
   BADDIE_ADMIN_PASSWORD=<admin-password>
   MYSQL_PASSWORD=<database-password>
   MYSQL_ROOT_PASSWORD=<database-root-password>
   ```

   Generate each password separately with `openssl rand -hex 32`. Keep the database password URL-safe because Compose embeds it in `DATABASE_URL`.

3. Start the CMS and database:

   ```sh
   docker compose up --build -d
   ```

4. Open `http://localhost:3000/admin`, sign in as `admin`, and publish Home to make `/` available.

MySQL stores content in the `mysql_data` volume and uploaded images and PDFs live in the `media_data` volume. **`docker compose down -v` deletes that data.** To keep them in S3, R2 or Azure Blob Storage instead, see [media storage](docs/deployment.md#media-storage). Before exposing the CMS to the Internet, follow the [TLS, cookie, and proxy setup](docs/deployment.md#run-in-a-linux-container).

## Documentation

- [How Baddiecore fits together](docs/overview.md) has an architecture diagram and a feature map. Start here.
- [Deployment and operations](docs/deployment.md) covers containers, Railway, server configuration, backups, and limits.
- [Authentication](docs/authentication.md) covers local accounts, administrator recovery, and custom providers.
- [Editing and publishing](docs/editing.md) covers pages, templates, route aliases, permissions, reviews, and moving pages between installations as zip packages.
- [Headless integration](docs/headless.md) covers content API keys, draft preview, editing components inside your Next.js, TanStack Start or Astro app, publication webhooks and registering your app's component types.
- [Agents](docs/agents.md) covers connecting Claude, ChatGPT, Codex and other AI agents over MCP, and what they may do.
- [Content CLI](docs/content-cli.md) covers syncing templates and component types with Git, including deletions. Each database keeps one sync record shared by all checkouts and branches, so read [branches and multiple checkouts](docs/content-cli.md#branches-and-multiple-checkouts) before pushing from more than one.
- [Development and extensions](docs/development.md) covers local setup, tests, styles, and renderers.
- [API contract](CONTRACT.md) defines the JSON models and endpoints.

## License

Baddiecore is open source under the [MIT License](LICENSE). You can use, change, share and sell it, also in closed-source products, as long as copies of the code keep the license text. That includes the [`kit`](kit) and the apps in [`examples`](examples).

Two folders hold other people's work under their own licenses: the fonts in `site/src/fonts` ([SIL Open Font License](site/src/fonts/OFL.txt)) and the agent skills in `.agents/skills/pstack` ([MIT](.agents/skills/pstack/LICENSE)). The Docker image carries the licenses of the libraries it includes in `/app/licenses` and `/app/web`.
