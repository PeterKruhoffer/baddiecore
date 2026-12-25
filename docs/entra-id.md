# Sign in with Microsoft Entra ID

[Back to README](../README.md)

With this set up, your editors sign in to the CMS with their work account. Microsoft Entra ID, which used to be called Azure AD, decides who gets in and with which role. When someone leaves the company and their account is closed, they lose the CMS too.

**This guide has not been tried in a real Microsoft tenant.** It follows Microsoft's documentation as of December 2026. The CMS reads Microsoft's public sign-in addresses correctly, but nobody has signed in through them yet. Complete sign-ins were tested with Keycloak, another provider that uses the same standard. Try it with a test account before you depend on it, and please [open an issue](https://github.com/PeterKruhoffer/baddiecore/issues) if a step is wrong.

You need:

- a CMS with an `https://` address, or `http://localhost` to try it out
- an Entra account with the role **Cloud Application Administrator**, or a colleague in IT who has it. Send them steps 1 to 4, and ask for the client ID, the tenant ID and the client secret.

## 1. Register the CMS

1. Open the [Microsoft Entra admin center](https://entra.microsoft.com) and choose **Entra ID** > **App registrations** > **New registration**.
2. Give it a name that editors will recognize, such as `Website CMS`.
3. Under **Supported account types**, choose **Single tenant only**. The CMS does not work with the other choices.
4. Choose **Register**. From the **Overview** page, note the **Application (client) ID** and the **Directory (tenant) ID**.
5. Choose **Authentication** > **Add Redirect URI** > **Web**. Enter your CMS's address followed by `/api/login/callback`, such as `https://cms.example.com/api/login/callback`, and choose **Configure**.

## 2. Create a client secret

1. In the registration, choose **Certificates & secrets** > **Client secrets** > **New client secret**.
2. Pick when it expires. Microsoft allows at most 24 months and recommends less than 12.
3. Copy the **Value**, not the Secret ID. Microsoft shows it only once.

**Put the expiry date in a calendar.** When the secret expires, nobody can sign in with their work account until you create a new one, set it and restart the CMS. Local accounts keep working.

Microsoft recommends certificates over secrets in production. Baddiecore supports only secrets for now, so check that your IT department accepts that.

## 3. Create the roles

In the registration, choose **App roles** > **Create app role**, and create these three. Choose **Users/Groups** as the allowed member types.

| Display name | Value | What they may do |
| --- | --- | --- |
| CMS administrator | `cms-admin` | Everything, including members and templates |
| CMS reviewer | `cms-reviewer` | Edit all pages and approve what others submit |
| CMS editor | `cms-editor` | Edit the pages they have access to, and submit them for review |

## 4. Give people a role

1. Go to **Entra ID** > **Enterprise apps** and choose the CMS. This is another page than the registration.
2. Choose **Users and groups** > **Add user**, pick people or groups, pick a role, and choose **Assign**.

Giving a role to a group needs Entra ID P1 or P2. Only direct members of the group count, not members of a group inside it. Someone with several roles gets the highest.

People without a role cannot enter the CMS, so you can stop here. To also stop them on Microsoft's side, set **Properties** > **Assignment required?** to **Yes**. An administrator must then [approve the app for everyone](https://learn.microsoft.com/entra/identity/enterprise-apps/grant-admin-consent), because Microsoft no longer lets people do that themselves.

## 5. Tell the CMS

Add these [settings](settings.md#single-sign-on). With Docker Compose they go in `.env`:

```dotenv
BADDIE_ORIGIN=https://cms.example.com
BADDIE_OIDC_ISSUER=https://login.microsoftonline.com/<tenant-id>/v2.0
BADDIE_OIDC_CLIENT_ID=<client-id>
BADDIE_OIDC_CLIENT_SECRET=<secret-value>
BADDIE_OIDC_CLAIM=roles
BADDIE_OIDC_ADMINS=cms-admin
BADDIE_OIDC_REVIEWERS=cms-reviewer
BADDIE_OIDC_EDITORS=cms-editor
BADDIE_OIDC_LABEL=Sign in with Microsoft
```

Restart the CMS, with `docker compose up -d` for Compose. The log then shows `single sign-on is on` and the redirect URI, which must be the one from step 1. If the CMS cannot reach Microsoft, or the tenant ID is wrong, the next line says so.

If you [host the CMS on Azure](azure.md), keep the secret out of the plain settings:

```sh
az containerapp secret set --resource-group $NAME --name $NAME --secrets oidc-secret=<secret-value>
az containerapp update --resource-group $NAME --name $NAME --set-env-vars \
  BADDIE_OIDC_CLIENT_SECRET=secretref:oidc-secret \
  BADDIE_OIDC_ISSUER=https://login.microsoftonline.com/<tenant-id>/v2.0 \
  BADDIE_OIDC_CLIENT_ID=<client-id> BADDIE_OIDC_CLAIM=roles BADDIE_OIDC_ADMINS=cms-admin \
  BADDIE_OIDC_REVIEWERS=cms-reviewer BADDIE_OIDC_EDITORS=cms-editor \
  "BADDIE_OIDC_LABEL=Sign in with Microsoft"
```

## 6. Try it

1. Open `/admin` in a private window and choose **Sign in with Microsoft**.
2. In another browser, sign in with the local `admin` account, under **Use a password**. Open **Organization**: the person from step 1 is there, with the role from Entra.
3. Give editors the paths they may edit, such as `/news`. Until then an editor sees no pages.
4. Try a colleague without a role. They should be told that they have no access.

**Keep the local `admin` account** and its password in a password manager. It is the way in when Microsoft is down or the secret has expired.

## Let Entra choose the pages too

You can skip giving out paths by hand. Create one more app role per area, such as one with the value `news`, and assign it to people beside their CMS role. Then, under **Organization** in the CMS, create a group with the path `/news` and enter `news` under **Group at the sign-in provider**. People join and leave that group with the role in Entra.

## When someone leaves

Close their account in Entra. The CMS asks Microsoft about everyone who is signed in, or has an [agent](agents.md) connected, once an hour. They lose both within about an hour, or within 12 hours if Microsoft cannot be reached. Their pages and history stay.

To end access faster, do both of these:

1. In Entra, under **Users**, choose the person, clear **Account enabled**, save, and choose **Revoke sessions**.
2. In the CMS, under **Organization**, remove the member. That ends their access at once.

Removing someone only in the CMS is not enough. They still have a role in Entra, so they can sign in again as a new member.

Microsoft's documentation does not promise a signed answer to the hourly question. If the answer is unsigned, a **changed role** takes effect at the next sign-in instead of within the hour, and connected agents pause 12 hours after each sign-in. A closed account still loses access within the hour. The server's log then says `the ID token is signed with "none"`.

## Use groups instead of app roles

App roles are easier to read and need no extra setup in the token. If your organization prefers its existing groups:

1. In the registration, choose **Token configuration** > **Add groups claim** > **Groups assigned to the application**, and assign the groups under **Enterprise apps**.
2. Leave out `BADDIE_OIDC_CLAIM`, and set `BADDIE_OIDC_ADMINS`, `BADDIE_OIDC_REVIEWERS` and `BADDIE_OIDC_EDITORS` to the groups' **Object IDs**. Entra sends IDs, not names.

With **Security groups** instead, Entra leaves out the groups of everyone who is in more than 200, and they cannot enter.

## When it does not work

The sign-in page says little on purpose. The reason is in the CMS's log, on a line that starts with `single sign-on failed`.

| What you see | What to do |
| --- | --- |
| Microsoft shows `AADSTS50011` | The redirect URI from step 1 is not exactly the one in the CMS's log. A change can take five minutes to work. |
| Microsoft asks for an administrator's approval | An administrator must approve the app once; see step 4. |
| The log says `calls itself` | `BADDIE_OIDC_ISSUER` must hold your tenant ID, not `common` or `organizations`, and end with `/v2.0`. |
| The log says `answered 400 Bad Request` for an address that ends in `openid-configuration` | The tenant ID in `BADDIE_OIDC_ISSUER` is wrong. |
| The log says `AADSTS7000215` | The secret is wrong. You may have copied its ID instead of its value. |
| The log says `AADSTS7000222` | The secret has expired. Create a new one, as in step 2. |
| The log says `has no "roles" claim` | The person has no app role yet, or has it only through a group inside a group. |
| The log says `check this server's clock` | The server's clock is more than a minute wrong. |

Keep the app registration. People are recognized by an ID that Microsoft makes per registration, so with a new one, everyone becomes a new member and administrators must give out paths again.
