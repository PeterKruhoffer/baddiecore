# Contributing

Bug reports, corrections to the docs and code are all welcome.

## Report a bug or suggest something

[Open an issue](https://github.com/PeterKruhoffer/baddiecore/issues/new/choose). For a bug, say what you did, what you expected and what happened. **Report security problems privately**, as [SECURITY.md](SECURITY.md) describes.

## Change the code

1. For anything larger than a small fix, open an issue first, so that we agree on the idea before you spend time on it. Simplicity counts for more here than the number of features.
2. Fork the repository and set it up as [Development](docs/development.md) describes.
3. Read `AGENTS.md`. It lists the patterns the code follows, for people and for AI agents. `GLOSSARY.md` lists the words to use.
4. Make one change per pull request. Add a test when the change could break later without anyone noticing.
5. Update the docs in `docs/` and `CONTRACT.md` when behavior changes, and add a line to `CHANGELOG.md` when people who run Baddiecore would notice.
6. Run `CHECK_MYSQL=docker scripts/check` and see it pass. CI runs the same checks.

You may use AI tools. Baddiecore is itself written with them. Read and test what they produce before you send it, because you answer for it.

To correct the docs, edit the file on GitHub: every page of the docs site links to its source at the bottom.

By sending a pull request you agree that your work is published under the project's [MIT License](LICENSE).

Be kind and stick to the subject. The maintainer may close issues and remove comments that do not.
