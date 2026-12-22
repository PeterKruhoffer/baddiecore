# Agents

An AI agent connects to `/mcp`, signs in through the browser or with a personal token, and works as one member on drafts.

## Sub-features

- Browser sign-in: register, approve at `/admin/connect`, trade the code, call a tool.
- Cancel on the approval page returns `error=access_denied`.
- Read-only agents get no write tools.
- Personal tokens, the list of agents, and Disconnect.

## How to get to it (user POV)

Account → Connect an agent. The approval page opens from the agent's app.

## Driving it with agent-browser and curl

Preconditions: a run from `launch.sh`, which sets `BADDIE_MCP=true`.

1. In the browser, sign in and open Account. Expect the address `$BASE_URL/mcp`, five app buttons and an empty list.
2. Create a token with read and write access. Copy it from the status text.
3. `curl -s $BASE_URL/mcp -H "Authorization: Bearer $TOKEN" -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'` lists 13 tools for an admin.
4. Real client check, which needs no model: `claude mcp add --transport http bc $BASE_URL/mcp --header "Authorization: Bearer $TOKEN"`, then `claude mcp list` prints `✔ Connected`. Without the header it prints `Needs authentication`.
5. Choose Disconnect and accept the dialog. The call in step 3 now returns 401.

## Gotchas

- The approval page needs a listening callback address to finish. Without one, the browser shows a connection error after Allow, although the approval worked.
- A code lasts one minute.
