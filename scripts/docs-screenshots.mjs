// Takes the screenshots of docs/editors.md again, after the admin has changed:
//   CMS_URL=http://localhost:3000 ADMIN_PASSWORD=<password> node scripts/docs-screenshots.mjs
// Use an empty installation that you can throw away. The script fills it with the pages of a
// library, and stops at the first step that the admin no longer offers as the guide describes.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const { chromium } = createRequire(join(root, "web/package.json"))("@playwright/test");
const cms = process.env.CMS_URL ?? "http://localhost:3000";
const password = process.env.ADMIN_PASSWORD;
const editor = { username: "maria", password: "a-password-for-the-guide" };

let cookie = "";
async function api(method, path, body) {
  const raw = body instanceof Uint8Array;
  const response = await fetch(`${cms}/api${path}`, {
    method,
    headers: { cookie, ...(body && !raw && { "content-type": "application/json" }) },
    body: raw ? body : body && JSON.stringify(body),
  });
  const text = await response.text();
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${text}`);
  cookie ||= response.headers.getSetCookie().map((value) => value.split(";")[0]).join("; ");
  return text && JSON.parse(text);
}

const component = (type_id, fields) => ({ id: crypto.randomUUID(), type_id, region: "main", fields });

async function fill() {
  await api("POST", "/login", { username: "admin", password });
  const { pages } = await api("GET", "/admin/bootstrap");
  if (pages.length !== 1) throw new Error("this installation has content; use an empty one");
  const photo = await api("POST", "/admin/media?filename=reading-room.webp", readFileSync(join(root, "docs/images/library.webp")));
  await api("PUT", `/admin/media/${photo.id}`, { alt: "Two chairs by a window with a view of the harbour" });

  const publish = async (page, title, components) => {
    const saved = await api("PUT", `/admin/pages/${page.id}`, { ...page, title, components });
    return api("POST", `/admin/pages/${page.id}/publish`, { revision: saved.revision });
  };
  const create = async (title, slug, components) =>
    publish(await api("POST", "/admin/pages", { title, slug, template_id: "homepage" }), title, components);
  await publish(pages[0], "Home", [
    component("hero", { eyebrow: "Harbour Library", title: "Find a quiet place to read", body: "Open every day, with a view of the harbour.", image: photo.id }),
    component("text", { title: "New here?", body: "Ask at the desk. A library card is free and takes five minutes." }),
  ]);
  await create("Opening hours", "/opening-hours", [component("text", { title: "Opening hours", body: "Monday to Friday 9 to 19. Weekends 10 to 15." })]);
  await create("Events", "/events", [component("text", { title: "Events", body: "Something happens every week." })]);
  await create("Story time", "/events/story-time", [
    component("hero", { eyebrow: "Every Saturday", title: "Story time for children", body: "We read aloud for half an hour. Bring a cushion.", image: photo.id }),
    component("text", { title: "Good to know", body: "For children from 3 to 6 years, together with an adult." }),
    component("callout", { title: "Come by on Saturday at 10", body: "You do not need a ticket." }),
  ]);
  await create("Reading group", "/events/reading-group", [component("text", { title: "Reading group", body: "We meet on the first Tuesday of the month." })]);

  const organization = await api("GET", "/admin/organization");
  organization.members.push({ id: editor.username, name: "Maria Holm", role: "editor", paths: ["/events"], groups: [] });
  await api("PUT", "/admin/organization", organization);
  await api("PUT", `/admin/members/${editor.username}/password`, { password: editor.password });
}

await fill();

const browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH });
const page = await browser.newPage({
  viewport: { width: 1200, height: 760 },
  deviceScaleFactor: 1.5,
  locale: "en-GB",
  timezoneId: "Europe/Copenhagen",
});
page.setDefaultTimeout(10_000);
const shot = async (name, target = page) => {
  await page.evaluate(() => document.fonts.ready);
  await target.screenshot({ path: join(root, `docs/images/editors-${name}.png`), animations: "disabled" });
  console.log(`docs/images/editors-${name}.png`);
};
const press = (name) => page.getByRole("button", { name, exact: true }).click();
const dialog = page.locator("dialog[open]");

await page.goto(`${cms}/admin`);
await page.getByLabel("Username").fill(editor.username);
await page.getByLabel("Password").fill(editor.password);
await press("Enter workspace");
await page.getByRole("heading", { name: "Work queue" }).waitFor();
await shot("work-queue");

await press("Story time");
await page.getByRole("textbox", { name: "Title *" }).fill("Story time for young children");
await shot("page");

await press("Choose media");
await dialog.getByRole("button", { name: "reading-room.webp" }).waitFor();
await dialog.locator("img").first().evaluate((image) => image.decode());
await shot("choose-image", dialog);
await dialog.getByRole("button", { name: "Cancel" }).click();

await press("Submit for review");
await dialog.getByRole("radio", { name: "At a specific date and time" }).first().waitFor();
await shot("submit", dialog);
await dialog.getByRole("button", { name: /submit/i }).click();
await dialog.waitFor({ state: "hidden" });

// A shorter window, because most of the version would be a photo.
await page.setViewportSize({ width: 1200, height: 440 });
await press("History");
await dialog.getByRole("button", { name: "View" }).first().click();
await dialog.getByRole("button", { name: "Restore into draft" }).waitFor();
await shot("history", dialog);
await dialog.getByRole("button", { name: "Close" }).click();
await page.setViewportSize({ width: 1200, height: 760 });

await page.getByRole("button", { name: "Work queue" }).click();
await press("New page");
await dialog.getByLabel("Title").fill("Book swap");
await dialog.getByLabel("URL segment").fill("book-swap");
await shot("new-page", dialog);
await browser.close();
