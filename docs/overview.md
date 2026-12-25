# How Baddiecore fits together

[Back to README](../README.md)

Baddiecore is one program, a MySQL database, and a place to keep images and PDFs. The program serves the admin where editors work, a built-in public site, an API for your own frontend, and a connection for AI agents. The [glossary](../GLOSSARY.md) explains the words used here.

## Architecture

![Visitors, your frontend, editors, AI agents and a Git repository each reach the Baddiecore program their own way. It keeps content in MySQL and files in a media store.](architecture.svg)

- **Five ways in.** Visitors open the built-in site. Your frontend reads the headless API with an API key. Editors sign in to the admin. AI agents use `/mcp`, when you turn it on, with a token that acts as one member. The command line connects straight to MySQL.
- **One way to write.** The admin, AI agents, the command line and the scheduled publisher all use the same code in `src/`. It checks permissions, templates and component types, and saves in a transaction that holds the `cms_lock` row, so two writes never mix. `src/store.rs` is the only module that writes `pages` rows. Your frontend can write one thing, its own [component types](headless.md#register-your-apps-component-types), and those take the same way.
- **Readers see only what is published.** The built-in site and the headless API read published versions and never wait for an editor who is saving. The exception is [preview](headless.md#preview-drafts-in-your-app), which shows one draft to your frontend when it has both the API key and a preview token.
- **Two places hold your content.** MySQL holds everything except the bytes of images and PDFs. Those live in the [media store](settings.md#media-storage): a folder, S3 or Azure Blob Storage. Back up both.

## How a page goes live

1. An administrator defines a template and the component types it allows.
2. An editor creates a page and fills it with components. Every save is a draft that visitors cannot see.
3. The editor submits the page for review, and a reviewer approves it. An administrator can publish without a review.
4. The page goes live at once, or at the time the editor chose. What goes live is a frozen copy, called a snapshot, of the page with its template and component types.
5. The built-in site and the headless API serve that copy. Later changes to the draft or the template do not touch it until someone publishes again.

## What it does, and where to read more

| Area | What it covers |
| --- | --- |
| [Guide for editors](editors.md) | The everyday tasks, with pictures, for people who are not developers |
| [Editing and publishing](editing.md) | Pages, components, shared items, images and PDFs, rich text, reviews, scheduling, expiry, history, route aliases, moving pages between installations |
| [Headless integration](headless.md) | Reading content from your own frontend, listing and filtering pages, preview, editing on the page, webhooks, registering component types |
| [Agents](agents.md) | Connecting Claude, ChatGPT, Codex and others over MCP, and what they may do |
| [Definitions in Git](content-cli.md) | Keeping templates, component types and item types in Git |
| [Authentication](authentication.md) | Accounts, passwords, single sign-on, sessions, recovering access, your own sign-in |
| [Microsoft Entra ID](entra-id.md) | Letting editors sign in with their Microsoft work account |
| [Host it](deployment.md) | Guides for a Linux server, Railway, Azure and AWS, and the limits of this version |
| [Back up, restore and upgrade](backup.md) | Scripts, managed databases, going back to an older version |
| [Settings](settings.md) | Every setting, connecting to MySQL, media storage |
| [Development](development.md) | Running from source, tests, adding renderers, changing the database |
| [API contract](../CONTRACT.md) | Every route and JSON model |
