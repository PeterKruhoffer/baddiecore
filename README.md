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

The [docs site](https://baddiecore-site.peter-kruhoffer.workers.dev/docs) has the same pages with a menu.

- **Start here:** [Install](docs/install.md), [How Baddiecore fits together](docs/overview.md), [Glossary](GLOSSARY.md)
- **Edit a site:** [Guide for editors](docs/editors.md), [Text, tables and components](docs/write-text.md), [Images and PDFs](docs/images-and-pdfs.md), [Shared content](docs/shared-content.md), [Review pages](docs/review.md), [Schedule, take down and restore](docs/schedule.md), [Organize pages](docs/organize-pages.md), [Pages for members](docs/members-only.md)
- **Set it up for editors:** [Templates and component types](docs/templates.md), [Roles](docs/roles.md), [Authentication](docs/authentication.md), [Microsoft Entra ID](docs/entra-id.md), [Agents](docs/agents.md), [Definitions in Git](docs/content-cli.md), [Move pages between installations](docs/move-pages.md), [Move from Sitecore](docs/sitecore.md)
- **Build a site:** [Build your first site](docs/first-site.md), [Put your site online](docs/put-online.md), [Read content](docs/read-content.md), [Edit on the page](docs/edit-on-the-page.md), [Show new content on your site](docs/show-new-content.md), [Pages for members on your site](docs/members-on-your-site.md)
- **Run it:** [Host it](docs/deployment.md), [Linux server](docs/linux-server.md), [Railway](docs/railway.md), [Azure](docs/azure.md), [AWS](docs/aws.md), [Back up, restore and upgrade](docs/backup.md)
- **Look it up:** [Settings](docs/settings.md), [Command line](docs/command-line.md), [The kit](docs/kit.md), [API contract](CONTRACT.md)
- **Change Baddiecore:** [Development](docs/development.md)

## Contributing

Bug reports, corrections and code are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems [privately](SECURITY.md). [CHANGELOG.md](CHANGELOG.md) says what changed in each version.

## License

Baddiecore is open source under the [MIT License](LICENSE). You can use, change, share and sell it, also in closed-source products, as long as copies of the code keep the license text. That includes the [`kit`](kit) and the apps in [`examples`](examples).

Two folders hold other people's work under their own licenses: the fonts in `site/src/fonts` ([SIL Open Font License](site/src/fonts/OFL.txt)) and the agent skills in `.agents/skills/pstack` ([MIT](.agents/skills/pstack/LICENSE)). The Docker image carries the licenses of the libraries it includes in `/app/licenses` and `/app/web`.
