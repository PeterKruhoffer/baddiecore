# Roles

[Back to README](../README.md)

Every member has one role. Administrators choose it under **Organization**, unless [single sign-on](authentication.md#who-gets-in-and-with-which-role) does.

Each role can do everything that the one before it can.

**Editors** work within [their paths](#paths). There they can:

- read, create, edit and move drafts, and submit them for review
- take a live page offline, and set when it expires.

They can also edit every shared item, upload files, and close a PDF to the public.

**Reviewers** can do that on all pages, and also:

- approve pages and shared items, or request changes, also when they submitted them themselves
- cancel a schedule, and postpone or remove an expiry
- take a shared item offline
- open a closed PDF to more people.

**Administrators** can also:

- publish and schedule without a review
- move live pages to a new address at once
- delete, and use the trash
- change templates, component types and item types
- manage members, groups, webhooks and packages.

An [AI agent](agents.md) has the role of the member who connected it, but can never publish, approve or delete.

## Paths

Administrators give each editor paths, directly or through a group.

- `/news` covers `/news` and everything below it, such as `/news/story`. It does not cover `/newspaper`.
- `/` covers every page. An editor without paths sees no pages.
- Capital letters count: `/News` is another path.
- A path stays the same when pages move. To move a page, an editor needs both the old and the new place, for every page that moves along.
- Shared items have no path, so every editor can edit them.
- An editor cannot change a file that a page outside their paths uses.

A change of role or paths counts from the member's next click. The last administrator cannot be removed.
