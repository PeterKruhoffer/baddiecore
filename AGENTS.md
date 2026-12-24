# Baddiecore
is a cms you can run in a linux container on your own server. The idea is that users can self host and extend or modify the cms, since they will have the code.

# Glossay.
- you: the agent/ai working on this project
- me: the person talking to the agent
- user: the people/agents that will run this cms on their own servers
- editors: the peopple/agents that will setup pages and put content and copy on to those pages.

CMS terms, the names Baddiecore uses for them, and common dictation errors are in `GLOSSARY.md`.

# Philosphy
Always favor simplicity, simplicity will be a great benefit as the project grows and gets extended.
Strong combosale primitives, that allow you and the users to extend the project simply.

# Patterns
Move code you change toward these. When a script or lint can check one, add it to `scripts/check` and delete the line here.

- Names: use the `GLOSSARY.md` name in code too, the same in Rust and the admin. An `item` is only ever a shared item; a row of a group field is an entry.
- Files: one subject per file, named in a `//!` header, as in `src/store.rs`. Add code to the file that owns its subject, and split a file that has gained a second one.
- Comments: write only a reason or limit the code cannot show, such as the `tap_io` comment in `src/main.rs`. Delete comments that repeat the code, and update the ones your change makes wrong.
- Helpers: look in `src/db.rs`, `src/ids.rs` and `web/src/lib/` before writing one. On the second copy, move it there and use it in both places.
- Copies to keep: `examples/` (people copy one app), `kit/` (ships without `web/`), `web/src/types.ts` (mirrors the API) and applied migrations.
- Reads: use `read_as` in a handler that writes nothing, as `src/history.rs` does. `run_as` holds the lock every writer waits for.
- Queries: select the rows you need, as `uses::users` does through the `item_uses` table. `load_all` on pages, items or snapshots, or one query per ID in a loop, gets slower as the site grows.
- Admin data: load with `createRequest`, run actions through one function that owns busy and error state, as `run` in `SharedContent.tsx` does, and wrap a computed list that is read more than once in `createMemo`, as `WorkQueue.tsx` does.
- Admin status labels: compute each status in one function that returns its key and label, as `itemStatus` in `web/src/lib/fields.ts` does.
- Admin styles: write StyleX beside the component, with colors from `web/src/theme.css`. Add nothing to `desk.css`, and never select on `aria-label`, because rewording a label then changes the design.

When running locally use orbstack

Run `scripts/check` and see it pass before you say a change is done.

In an Amp orb, `.agents/setup` runs MySQL 8.4 in Docker for the tests: `TEST_DATABASE_URL=mysql://root:test@127.0.0.1:3306 scripts/check`.
