# Put your site online

[Back to README](../README.md)

You have a site that works on your computer, such as the one from [Build your first site](first-site.md). Now others should see it.

1. **[Host the CMS](deployment.md)** first, because your site reads from it.
2. **Give the CMS two settings** and restart it. `BADDIE_CONTENT_API_KEY` is a new key from `openssl rand -hex 32`, not the one from your computer. `BADDIE_PREVIEW_URL` is the HTTPS address of your site's preview route, such as `https://example.com/cms-preview`.
3. **Bring the kit along.** It is not on npm yet, so copy the `kit` folder into your site and run `npm install ./kit`.
4. **Host your site** anywhere that runs Node.js, with these settings:

   | Setting | Value |
   | --- | --- |
   | `CMS_URL` | The HTTPS address of the CMS, the same one that editors open |
   | `BADDIE_CONTENT_API_KEY` | The key you gave the CMS |
   | `SITE_URL` | The address of your site, for search engines |

5. **Check it.** Open a page in the admin: your site shows inside the editor. Publish a change, and load your site.

If the change does not show, your site may read content only when it builds, as the Astro example does. [Show new content on your site](show-new-content.md) helps you choose how a publish gets there.

Your content starts empty in the new CMS. Bring your [templates and component types](content-cli.md) and your [pages](move-pages.md) over from your computer.

## When it does not work

**The editor stays empty where your site should be.** The editor says why. Often `CMS_URL` is not exactly the address where you opened the admin.

**`cmsUrl and key are required`:** a setting is missing where your site runs.

**`Baddiecore answered 401`:** the site and the CMS hold different keys.
