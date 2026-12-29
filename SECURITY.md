# Security

## Report a problem

Please do not describe a security problem in a public issue. Report it privately on GitHub: open the [Security tab](https://github.com/PeterKruhoffer/baddiecore/security) and choose **Report a vulnerability**. If that button is not there, open an issue that says only that you have a security problem to report, without any details, and the maintainer will arrange a private place to talk.

Say which version you use, what an attacker can do, and how to repeat it. One person maintains this project in their spare time, so an answer can take some days. You are credited in the release notes unless you prefer not to be.

## Versions that get fixes

Only the newest version on `main` gets security fixes. [Upgrade](docs/backup.md#upgrade) to get them.

## What counts

Problems in the server, the admin, the kit, the example apps, the Docker image and the Compose setup. These are known and by design:

- Every uploaded image is public to anyone who has the address, and so are published pages and PDFs unless someone chose [members only](docs/editing.md#pages-for-members-only) or [closed the PDF](docs/editing.md#keep-a-pdf-for-members).
- Anyone who can connect to the database, or run the command line, has full access.
- The CMS limits wrong passwords per username. Limiting them per visitor is the job of the [proxy in front of it](docs/linux-server.md#limit-sign-in-attempts).
