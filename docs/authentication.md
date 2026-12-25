# Authentication

[Back to README](../README.md)

Baddiecore signs editors in with local accounts, and with their work account if you set up [single sign-on](#single-sign-on). It needs no external identity service. With a local account, each organization member signs in with their username (the member ID) and a password. Passwords are stored as Argon2id hashes in MySQL, and sessions are stored there too. Roles and path grants come from the local organization. See [membership and review](editing.md#membership-and-review).

## First administrator

On startup, if no administrator has a password, `BADDIE_ADMIN_PASSWORD` creates the `admin` account, or repairs its administrator role and password. Sign in as `admin`, then add members under Organization. Once an administrator can sign in, the variable is ignored, so changing it later does not change any password. You can remove it after the first sign-in. If no administrator can sign in and the variable is empty, startup stops with an error.

## Members and passwords

Administrators add members under Organization and give each one a username, display name, role and initial password. They can set a new password for any member later; this ends that member's sessions and disconnects their [agents](agents.md). Members change their own password under Account, which needs their current password and signs them out on other devices. Removing a member deletes their password and ends their sessions immediately. Passwords need at least 8 characters. There is no email, invitation or self-service reset flow; an administrator sets the new password.

After 5 failed sign-ins for one username within 15 minutes, further attempts for that username return 429 until the window passes. Browsers that have signed in to that account before are exempt: sign-in leaves a device cookie, and attempts from such a browser have their own limit of 5, so someone guessing from elsewhere cannot lock a member out of a browser they already use. Changing the password revokes every device cookie. This limits guessing, but it is not a substitute for per-client rate limiting of `/api/login` at the reverse proxy.

## Single sign-on

Editors can sign in with their work account through any provider that supports OpenID Connect, such as Microsoft Entra ID, Okta or Keycloak. It has been tested with Keycloak only. For Entra ID, follow [Sign in with Microsoft Entra ID](entra-id.md). For another provider:

1. Register a web application at the provider, with a client secret and the redirect URI `https://<your CMS>/api/login/callback`.
2. Make the provider put each person's groups or roles in the ID token. Without that nobody gets a role.
3. Set `BADDIE_ORIGIN` and the [single sign-on settings](settings.md#single-sign-on), and restart the CMS. Its log shows the redirect URI, and says so if the provider cannot be reached.

The provider must sign ID tokens with RS256 or ES256, which nearly all do. Baddiecore supports one provider at a time.

**Keep one local administrator.** The sign-in screen always offers a password too, so that account is the way in when the provider is down or set up wrongly. The CMS refuses to remove the last administrator who has a password, and [`reset-admin`](#recover-administrator-access) works as before.

### Who gets in, and with which role

`BADDIE_OIDC_ADMINS`, `BADDIE_OIDC_REVIEWERS` and `BADDIE_OIDC_EDITORS` name groups or roles at the provider. Someone in several gets the highest role. **Someone in none of them cannot enter.**

A person becomes a member when they first sign in. Their name and role follow the provider, so you cannot change those under Organization. You still choose which paths an editor may edit. To let the provider choose that too, create a group under Organization, give it paths, and enter the provider's name for it under **Group at the sign-in provider**. People then join and leave the group as they do at the provider.

The CMS recognizes people by the provider's permanent ID, never by name or email address. A local member with the same username stays a separate person, and the new one gets `-2` after the name.

### When someone leaves

Close their account at the provider, or take away their group. While someone is signed in or has an [agent](agents.md) connected, the CMS asks the provider about them every hour. When the provider refuses, or no longer gives them a role, their sessions end and their agents pause. The member and their paths stay in the CMS, so everything works again if they come back. Organization shows when the provider last confirmed each person.

**To end access at once**, also remove the member under Organization. Removing them only there is not enough, because they can sign in again for as long as the provider gives them a role.

If the CMS cannot reach the provider, people who are signed in keep working for up to 12 hours after the provider last confirmed them. The same goes for providers that issue no refresh token: agents then pause 12 hours after their member last signed in.

Changing `BADDIE_OIDC_ISSUER`, or removing the settings, ends access for everyone who signed in through the old provider. To turn one of them into a local member, remove them under Organization and add them again with a password. `reset-admin` does it too, but makes them an administrator.

### What is stored

The database keeps each person's ID at the provider and a refresh token, which is what the hourly question needs. A refresh token works only together with the client secret, which is never in the database. Even so, treat [backups](backup.md) as confidential.

Signing out ends the CMS session, not the session at the provider. On a shared computer, sign out there too.

## Recover administrator access

Run the CLI against the same database:

```sh
docker compose exec cms baddiecore reset-admin <username>
```

It prompts for a password, or reads one line from stdin when stdin is not a terminal. It makes `<username>` an administrator, adding the member if needed, sets the password and ends that account's sessions. The server does not need restarting. Database access is trusted operator access.

## Sessions

Signing in sets an opaque HttpOnly, SameSite=Strict cookie. The database stores only a SHA-256 digest of the token. Sessions expire 12 hours after sign-in and survive server restarts and redeploys. Sign-out deletes the session. Cookies are sent over HTTPS only when `BADDIE_ORIGIN` is an HTTPS address, or when you set `BADDIE_SECURE_COOKIE=true`. Leave both unset for local development over HTTP.

## Supply your own authentication

OpenID Connect is [built in](#single-sign-on). To use something else, such as SAML or a reverse proxy that authenticates users, implement `auth::AuthProvider` and pass `Arc::new(your_provider)` to `AppState::open_with_auth` in `src/main.rs`. No content handlers need changing. This is a Rust source extension, not a runtime plugin.

- `authorize(&HeaderMap)` returns an `Editor { id }` after validating identity. Use a stable provider ID, not email. Return 401 for absent or invalid credentials. The CMS resolves local membership inside each content transaction and returns 403 for unknown identities. CMS middleware puts the identity in request extensions and preserves its same-origin mutation checks.
- `routes()` returns a state-bound Axum `Router` for login, logout and callbacks. Match the frontend contract in [CONTRACT.md](../CONTRACT.md). Redirect-based providers can reuse the existing login UI by returning `{"method": "redirect", "label": "..."}` from `GET /api/auth/config` and starting sign-in at `GET /api/login`. Logout may return `{"redirect_url": "..."}` to end a hosted session.
- Your provider owns session expiry, revocation, CSRF protection for its routes, and secure credential storage. If using proxy identity headers, block direct backend access and make the trusted proxy strip client-supplied identity headers before setting its own.
- Add members under Organization using the provider's user IDs. To create the first administrator, run `baddiecore reset-admin <provider-user-id>`. The password it sets is unused by your provider.

CMS routes use `AuthProvider::origin_policy`, which defaults to `BADDIE_ORIGIN` and `BADDIE_SECURE_COOKIE`. Override it with `OriginPolicy::new` for configuration supplied in Rust.

The built-in implementation lives in `src/auth.rs` and `src/auth/`.
