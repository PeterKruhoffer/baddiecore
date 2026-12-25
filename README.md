# Baddiecore

### The only reason this project exists is because Sitecore, for some reason, have decided not to use AI to rewrite their self hostable version into something that can run on linux 🙃

> This project is AI-generated. And so is everytihing in this README.

A self-hosted CMS you can run in a Linux container and extend in source. It uses a Rust/Axum server, MySQL 8.4, and a Solid 2 editor styled with StyleX.

Editors build pages from templates and reusable components, save drafts, and publish or submit for review. Use the built-in site or fetch published content from your own app through the headless API.

This is an early version. See [current limits](docs/deployment.md#limits) before using it for a production site.

## Quick start

You need [Docker](https://docs.docker.com/get-started/get-docker/). On Mac or Linux, paste this into a terminal:

```sh
mkdir baddiecore &&
curl -fsSL https://github.com/PeterKruhoffer/baddiecore/releases/latest/download/baddiecore-compose.tar.gz | tar -xz &&
cd baddiecore &&
for name in BADDIE_ADMIN_PASSWORD MYSQL_PASSWORD MYSQL_ROOT_PASSWORD; do
  echo "$name=$(openssl rand -hex 32)"
done > .env &&
chmod 600 .env &&
docker compose up -d
```

This downloads the latest release and starts it. Open `http://localhost:3000/admin`, sign in as `admin` with the `BADDIE_ADMIN_PASSWORD` from `.env`, and publish Home to make `/` available.

[Install](docs/install.md) has the commands for Windows and what to do when something goes wrong. To put Baddiecore on the Internet, see [Host it](docs/deployment.md).

## Documentation

- [Install](docs/install.md) starts Baddiecore on Windows, Mac or Linux.
- [How Baddiecore fits together](docs/overview.md) explains the parts and how a page goes live.
- [Host it](docs/deployment.md) compares the ways to host it, with a guide for [a Linux server with HTTPS](docs/linux-server.md), [Railway](docs/railway.md), [Azure](docs/azure.md) and [AWS](docs/aws.md), and lists the limits of this version.
- [Back up, restore and upgrade](docs/backup.md) has a script for each.
- [Settings](docs/settings.md) lists every setting, and where images and PDFs can be kept.
- [Authentication](docs/authentication.md) covers local accounts, single sign-on, administrator recovery, and custom providers. [Sign in with Microsoft Entra ID](docs/entra-id.md) has the steps for Entra ID, formerly Azure AD.
- [Guide for editors](docs/editors.md) shows the everyday tasks, with pictures.
- [Editing and publishing](docs/editing.md) covers pages, templates, route aliases, permissions, reviews, and moving pages between installations as zip packages.
- [Build your first site](docs/first-site.md) goes from an example to a site of your own that editors change on the page.
- [Headless integration](docs/headless.md) covers content API keys, draft preview, editing components inside your Next.js, TanStack Start or Astro app, publication webhooks and registering your app's component types.
- [Agents](docs/agents.md) covers connecting Claude, ChatGPT, Codex and other AI agents over MCP, and what they may do.
- [Content CLI](docs/content-cli.md) covers syncing templates and component types with Git, including deletions. Each database keeps one sync record shared by all checkouts and branches, so read [branches and multiple checkouts](docs/content-cli.md#branches-and-multiple-checkouts) before pushing from more than one.
- [Move from Sitecore](docs/sitecore.md) covers exporting a site, mapping its templates and renderings, and importing its pages and media.
- [Development and extensions](docs/development.md) covers local setup, tests, styles, and renderers.
- [API contract](CONTRACT.md) defines the JSON models and endpoints.

## Contributing

Bug reports, corrections and code are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems [privately](SECURITY.md). [CHANGELOG.md](CHANGELOG.md) says what changed in each version.

## License

Baddiecore is open source under the [MIT License](LICENSE). You can use, change, share and sell it, also in closed-source products, as long as copies of the code keep the license text. That includes the [`kit`](kit) and the apps in [`examples`](examples).

Two folders hold other people's work under their own licenses: the fonts in `site/src/fonts` ([SIL Open Font License](site/src/fonts/OFL.txt)) and the agent skills in `.agents/skills/pstack` ([MIT](.agents/skills/pstack/LICENSE)). The Docker image carries the licenses of the libraries it includes in `/app/licenses` and `/app/web`.
