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


When running locally use orbstack

Run `scripts/check` and see it pass before you say a change is done.

In an Amp orb, `.agents/setup` runs MySQL 8.4 in Docker for the tests: `TEST_DATABASE_URL=mysql://root:test@127.0.0.1:3306 scripts/check`.
