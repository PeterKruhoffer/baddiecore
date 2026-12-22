# How Baddiecore fits together

[Back to README](../README.md)

Baddiecore is one Rust binary and one MySQL database. The binary serves the editor, the public site, a headless API, and a CLI. Every write goes through the same validation code in one locked transaction.

## Architecture and data flow

![Architecture: clients, the baddiecore binary, and MySQL](architecture.svg)

- **Five ways in.** Visitors use the public routes. Your app uses the headless API with a Bearer key. Editors use the admin API with a session cookie. AI agents use `/mcp`, when it is on, with a token that acts as one member. Operators run the CLI, which connects straight to MySQL with `DATABASE_URL`.
- **One write path.** Admin requests, CLI imports, component type registration, and the scheduled publisher all call the domain core in `src/`. It validates drafts against templates and component types and writes inside a transaction that holds the `cms_lock` row. `src/store.rs` is the only module that writes `pages` rows.
- **Reads skip the lock.** The public site and headless API read published snapshots, not drafts, so editing never changes the live site until someone publishes. The one exception is headless preview, which reads a single draft for a holder of the content key and a signed preview token.
- **Publishing makes a snapshot.** A snapshot stores the page together with its template and component types. Later edits to drafts or definitions leave it unchanged.

## Feature map

![Feature map grouped by area](features.svg)

| Area | Doc |
| --- | --- |
| Authoring, publishing, media, packages | [Editing and publishing](editing.md) |
| People and access | [Authentication](authentication.md) |
| Delivery to your own app | [Headless integration](headless.md) |
| AI agents over MCP | [Agents](agents.md) |
| Definitions in Git | [Content CLI](content-cli.md) |
| Operations | [Deployment and operations](deployment.md) |
| Extending in source | [Development and extensions](development.md) |
| JSON models and endpoints | [API contract](../CONTRACT.md) |
