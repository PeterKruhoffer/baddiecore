# Agents

[Back to README](../README.md)

An AI agent can read and edit your site through the Model Context Protocol (MCP). It signs in as one member and gets that member's role and paths. It works on drafts, so a person still approves everything that goes live.

## Turn it on

Set `BADDIE_MCP=true` on the server and restart it. Also set `BADDIE_ORIGIN` to the public HTTPS address in production, because agents are told to sign in at that address. Claude and ChatGPT connect from their own servers, so they need an address that is reachable from the Internet. Claude Code and Codex also work against `localhost`.

Rate-limit `/api/oauth/*` and `/mcp` at the reverse proxy, as for `/api/login`.

## Connect

Open Account in the admin. **Connect an agent** shows the address and the steps for Claude, ChatGPT, Claude Code, Codex and other apps. The app opens your browser, you sign in if needed, and you choose what it may do:

- **Read and write** changes drafts and submits them for review. For an administrator it also changes templates and component types.
- **Read only** suits an agent that reads text from people you don't know, because such text can try to steer it.

A sign-in lasts 30 days. For scripts, CI and agents without a browser, create a **personal token** in the same place and send it as `Authorization: Bearer <token>`. The token is shown once and lasts up to 90 days.

With [single sign-on](authentication.md#single-sign-on), you sign in with your work account and come back to the approval page. The agent works for as long as your company's sign-in vouches for you, and pauses when it stops. The 30 days of a sign-in and the 90 days of a token still apply.

## What an agent can do

| Tools | Who |
| --- | --- |
| `get_site`, `get_page`, `search`, `get_schema`, `list_media`, `get_history`, `list_items`, `get_item` | Every member, for pages within their paths and all shared items |
| `create_page`, `save_page`, `set_fields`, `preview_link`, `submit_for_review`, `save_item`, `submit_item_for_review` | Members who allowed read and write |
| `save_component_type`, `save_template`, `save_item_type` | Administrators who allowed read and write |

An agent can ask for a publish time and an [expiry](editing.md#expiry) with `submit_for_review`; both take effect only when a person approves. No tool publishes, approves, schedules, unpublishes, deletes or uploads, or changes members, agents, webhooks or keys, whatever the role.

Saves carry the revision the agent read. If someone saved in the meantime, the save fails and the agent has to read again. The admin does the same for templates and component types. A draft has no history, so an agent's save replaces the earlier draft for good; only publications can be restored.

If a pipeline pushes templates and component types from Git, connect agents as editors. The next `push --force` would undo their schema changes. See [Content CLI](content-cli.md).

## Disconnect

Account lists your connected agents, when each was last used, and a Disconnect button. Administrators see everyone's. Changing a password, or removing a member, disconnects that member's agents too.

## Check the tool descriptions on a model

Agents choose tools by their descriptions, so test a change to them on a real model. `scripts/mcp-cases.mjs` gives Claude Code each request in `tests/mcp-cases.json` and checks which tools it called. It uses your Claude account and costs money, so `scripts/check` does not run it. Use a throwaway site, because the cases edit pages:

```sh
MCP_URL=http://localhost:3000/mcp MCP_TOKEN=<read and write token of an administrator> node scripts/mcp-cases.mjs
```
