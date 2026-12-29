# Command line

[Back to README](../README.md)

The `baddiecore` program runs the server when you start it without a command. With one, it does a single job and stops. The commands connect straight to the database, without signing in, so point them only at the installation you mean to change.

## Run a command

| Where | How |
| --- | --- |
| With Docker Compose | `docker compose exec cms baddiecore <command>` |
| With Docker Compose, for `status`, `pull` and `push` | `scripts/content <command>` |
| From the source | `cargo run -- <command>` |

All commands except `sitecore` need `DATABASE_URL`, which Compose sets. `export` and `import` read and write the files, so give them the same `BADDIE_MEDIA_STORE` as the server. The program does not read `.env` by itself.

With `docker compose exec`, file names mean files inside the container. [Move from Sitecore](sitecore.md#with-compose) shows how to share a folder with it.

## Commands

| Command | What it does |
| --- | --- |
| `status [folder]` | Lists what changed in the CMS and in the files |
| `pull [folder] [--force]` | Writes templates, component types and item types from the CMS to files |
| `push [folder] [--dry-run] [--force]` | Applies the files to the CMS. `--dry-run` checks them and changes nothing |
| `export <page path> <new package.zip>` | Saves a page, everything below it and what they use |
| `import <package.zip> [--apply] [--force] [--max-size <GB>]` | Shows what a package would change. `--apply` installs it as drafts |
| `sitecore map <folder> <new mapping.yaml> --language <code> [--root <path>]` | Proposes what each Sitecore template and rendering becomes |
| `sitecore convert <folder> <mapping.yaml> <new package.zip>` | Makes a package and a report from a Sitecore export |
| `reset-admin <username>` | Makes someone an administrator and sets their password |
| `--help`, `--version` | Shows the commands, or the version |

- The folder is `baddiecore-content` unless you name another.
- `--force` replaces changes that the command would otherwise keep. With `push`, it also deletes what only the CMS has. Try `push --force --dry-run` first.
- `reset-admin` asks for the password, or reads one line from standard input.
- A command that fails says why and stops with an error, so a script stops too.

The guides show them in use: [Definitions in Git](content-cli.md), [Move pages between installations](move-pages.md), [Move from Sitecore](sitecore.md) and [Recover administrator access](authentication.md#recover-administrator-access).

## Scripts

These come with the Compose files, in `scripts`:

| Script | What it does |
| --- | --- |
| `scripts/backup` | Saves the database and the files, but not `.env`. See [Back up](backup.md#back-up) |
| `scripts/restore <backup folder>` | Puts a backup back. See [Restore](backup.md#restore) |
| `scripts/content <command>` | Runs `status`, `pull` or `push` on the folder in `BADDIE_CONTENT_DIR`, or `baddiecore-content` |
