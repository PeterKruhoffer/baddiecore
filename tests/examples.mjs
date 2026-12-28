// Fills a CMS with a small site, then installs, builds and runs each app in examples/ against
// it and checks what a visitor, a search engine and an editor get. `scripts/check examples`
// starts the CMS and runs this. It needs the network.
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

// Apps without a lockfile install only versions published by this date, so a new framework
// release cannot fail an unrelated push. Move it forward when you update the examples.
const INSTALL_DATE = "2026-12-24";
/** `files` are the ones browsers can load. `rebuilds` when a publish shows after a build. */
const APPS = {
  "next-pages": { files: ".next/static" },
  "next-app": { files: ".next/static" },
  "tanstack-start": { files: ".output/public" },
  astro: { files: "dist/client", rebuilds: true },
};
const only = process.argv.slice(2);

const { CMS_URL, BADDIE_ADMIN_PASSWORD, BADDIE_CONTENT_API_KEY, BADDIE_COMPONENT_API_KEY } = process.env;
const SITE_URL = "https://site.example";

// ---- The site

let cookie = "";
/** Sends JSON, or a file, to the CMS as the administrator. */
async function admin(method, path, body) {
  const response = await fetch(`${CMS_URL}/api/${path}`, {
    method,
    headers: { cookie, ...(!Buffer.isBuffer(body) && { "Content-Type": "application/json" }) },
    body: Buffer.isBuffer(body) ? body : body && JSON.stringify(body),
  });
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`);
  cookie ||= response.headers.getSetCookie().map((set) => set.split(";")[0]).join("; ");
  return response.status === 204 ? undefined : response.json();
}

const richText = (text, href) =>
  JSON.stringify({
    type: "doc",
    content: [
      {
        type: "paragraph",
        content: [
          { type: "text", text, ...(href && { marks: [{ type: "link", attrs: { href } }] }) },
        ],
      },
    ],
  });
/** A text with a table: a header row over one row, whose cell holds a link. */
const richTable = (header, cell, href) => {
  const { content } = JSON.parse(richText(cell, href));
  const row = (type, content) => ({ type: "tableRow", content: [{ type, content }] });
  const rows = [row("tableHeader", JSON.parse(richText(header)).content), row("tableCell", content)];
  return JSON.stringify({ type: "doc", content: [{ type: "table", content: rows }] });
};
const component = (type_id, fields, place = { region: "main" }) => ({ id: type_id, type_id, ...place, fields });
const field = (name, kind, more) => ({ name, label: name, kind, required: false, ...more });

const publish = (page) => admin("POST", `admin/pages/${page.id}/publish`, { revision: page.revision });
/** Creates and publishes a page. `more` holds aliases, seo and another template. */
async function createPage(title, slug, fields = {}, more = {}) {
  const page = await admin("POST", "admin/pages", { title, slug, template_id: "homepage", fields, ...more });
  return publish(await admin("PUT", `admin/pages/${page.id}`, { ...page, ...more }));
}

/** Fills the CMS, and returns what the checks need of it. */
async function createSite() {
  for (let attempt = 0; !(await fetch(`${CMS_URL}/health`).catch(() => undefined))?.ok; attempt++) {
    if (attempt === 120) throw new Error("the CMS did not start within 30 seconds");
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  await admin("POST", "login", { username: "admin", password: BADDIE_ADMIN_PASSWORD });
  const png = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
    "base64",
  );
  const image = await admin("POST", "admin/media?filename=sample.png", png);
  await admin("PUT", `admin/media/${image.id}`, { alt: "Sample image" });
  const pdf = await admin("POST", "admin/media?filename=price%20list.pdf", Buffer.from("%PDF-1.4\n"));

  const { component_types, templates, pages } = await admin("GET", "admin/bootstrap");
  const text = component_types.find(({ id }) => id === "text");
  text.fields.push(field("file", "file"));
  await admin("PUT", "admin/component-types/text", text);
  const teacher = await admin("POST", "admin/item-types", {
    name: "Teacher",
    description: "",
    fields: [field("job_title", "text"), field("biography", "richtext"), field("photo", "media")],
  });
  for (const [id, fields, regions] of [
    ["teachers", [field("teachers", "items", { item_types: [teacher.id] })]],
    ["accordion-section", [field("title", "text")], { content: "text" }],
    ["accordion", [field("title", "text")], { sections: "accordion-section" }],
  ]) {
    const type = { id, name: id, description: "", renderer: "external", fields };
    type.regions = Object.entries(regions ?? {}).map(([name, allowed]) => ({
      name,
      allowed_component_types: [allowed],
      max_components: 10,
    }));
    const response = await fetch(`${CMS_URL}/api/headless/component-types/${id}`, {
      method: "PUT",
      headers: { Authorization: `Bearer ${BADDIE_COMPONENT_API_KEY}`, "Content-Type": "application/json" },
      body: JSON.stringify(type),
    });
    if (!response.ok) throw new Error(`registering ${id}: ${await response.text()}`);
  }
  const [template] = templates;
  template.regions[0].allowed_component_types.push("teachers", "accordion");
  // A region with the name of one inside a component, so an app that ignores parent shows its
  // components twice.
  template.regions.push({ name: "content", allowed_component_types: ["text"], max_components: 5 });
  template.fields = [field("nav_title", "text"), field("nav_order", "number"), field("hide_in_nav", "boolean")];
  await admin("PUT", `admin/templates/${template.id}`, template);

  const { id: _, ...copy } = template;
  const article = await admin("POST", "admin/templates", {
    ...copy,
    name: "Article",
    fields: [...template.fields, field("summary", "textarea"), field("picture", "media")],
  });

  let mette = await admin("POST", "admin/items", {
    type_id: teacher.id,
    name: "Mette Holm",
    fields: { job_title: "Head teacher", biography: richText("Teacher biography"), photo: image.id },
  });
  mette = await admin("POST", `admin/items/${mette.id}/publish`, { revision: mette.revision });

  const about = await createPage("About us", "/about", { nav_order: 2, summary: "Page summary", picture: image.id }, {
    aliases: ["/about-old"],
    template_id: article.id,
  });
  await createPage("Courses & prices", "/courses", { nav_title: "Courses", nav_order: 1 });
  await createPage("Team", "/about/team");
  await createPage("Thank you", "/thanks", { hide_in_nav: true });
  await admin("POST", "admin/pages", { title: "Secret plans", slug: "/plans", template_id: "homepage" });

  const home = await admin("PUT", "admin/pages/home", {
    ...pages.find(({ id }) => id === "home"),
    seo: { title: "Sample school", description: "Learn & grow", image: image.id },
    components: [
      component("hero", {
        eyebrow: "Welcome",
        title: "Hero title",
        body: richText("Hero body"),
        button_label: "Read the prices",
        button_url: `/media/${pdf.id}/prices.pdf`,
        image: image.id,
      }),
      component("text", { title: "Text title", body: richText("Text body", `/media/${pdf.id}/terms.pdf`), file: pdf.id }),
      component("callout", { title: "Callout title", body: richTable("Callout header", "Callout body", "/about/team"), button_label: "Sign up", button_url: "/courses" }),
      component("cards", { title: "Cards title", cards: [{ title: "Meet us", body: "Card body", link: about.id }] }),
      component("teachers", { teachers: [mette.id] }),
      component("accordion", { title: "Accordion title" }),
      component("accordion-section", { title: "Section title" }, { region: "sections", parent: "accordion" }),
      { ...component("text", { title: "Nested title", body: "" }, { region: "content", parent: "accordion-section" }), id: "nested" },
    ],
  });
  await publish(home);
  return { image, pdf };
}

/** Changes the front page's first heading in the draft. */
async function retitle(title) {
  const page = await admin("GET", "admin/pages/home");
  page.components[0].fields.title = title;
  return admin("PUT", "admin/pages/home", page);
}

// ---- What each app has to show

/** Adds to `problems` when `found` differs from `wanted`. */
const problems = [];
const expect = (what, found, wanted = true) => {
  const [a, b] = [found, wanted].map((value) => JSON.stringify(value));
  if (a !== b) problems.push(wanted === true ? what : `${what}: ${a}, expected ${b}`);
};

const unescape = (html) =>
  html.replaceAll("&quot;", '"').replaceAll("&#x27;", "'").replaceAll("&#38;", "&").replaceAll("&amp;", "&");
/** The tags of a kind as objects of their attributes. */
const tags = (html, name) =>
  [...html.matchAll(new RegExp(`<${name}\\b([^>]*)>`, "g"))].map(([, attributes]) =>
    Object.fromEntries(
      [...attributes.matchAll(/([\w:-]+)="([^"]*)"/g)].map(([, key, value]) => [key, unescape(value)]),
    ),
  );

/** Checks the components of the front page, live or as a draft. */
function checkComponents(what, raw, { image, pdf }, title) {
  // Frameworks embed the content in scripts as JSON, which visitors never see.
  const html = unescape(raw.replace(/<script[\s\S]*?<\/script>/g, ""));
  expect(`${what} shows rich text as raw JSON`, html.includes('"type":"doc"'), false);
  for (const text of [
    "Welcome", title, "Hero body", "Text title", "Text body", "Callout title", "Callout body",
    "Cards title", "Card body", "Mette Holm", "Head teacher", "Teacher biography",
    "Accordion title", "Section title", "Nested title",
  ])
    expect(`${what} does not show ${text}`, html.includes(text));
  expect(`${what} shows a nested component outside its parent`, html.split("Nested title").length, 2);
  expect(`${what} leaves out an empty region`, /data-baddie-region="content"[^>]*>\s*<\/div>/.test(html));
  expect(`${what} misses a renderer`, html.includes("No renderer"), false);
  expect(`${what} shows a table without its header`, /<th scope="col"[^>]*>(<p>)?Callout header/.test(html));
  expect(`${what} shows a table without its cells`, /<td[^>]*>(<p>)?<a [^>]*>Callout body/.test(html));
  const links = tags(html, "a").map(({ href }) => href);
  // Files download from the CMS, not from the app's own address, and a card follows its page.
  const file = `${CMS_URL}/media/${pdf.id}`;
  for (const href of [`${file}/prices.pdf`, `${file}/terms.pdf`, `${file}/price%20list.pdf`, "/courses", "/about", "/about/team"])
    expect(`${what} has no link to ${href}`, links.includes(href));
  expect(
    `${what}'s images`,
    tags(html, "img").map(({ src, alt }) => [src, alt]),
    [1, 2].map(() => [`${CMS_URL}/media/${image.id}?w=640`, "Sample image"]),
  );
}

async function checkSite(open, site, title) {
  const home = await open("/");
  expect("front page's status", home.status, 200);
  checkComponents("front page", home.html, site, title);
  const menu = home.html.match(/<nav[\s\S]*?<\/nav>/)?.[0] ?? "";
  expect("menu", tags(menu, "a").map(({ href }) => href), ["/", "/courses", "/about"]);
  expect("menu's labels", menu.replace(/<[^>]*>/g, " ").trim().split(/\s\s+/), ["Home", "Courses", "About us"]);

  const meta = Object.fromEntries(
    tags(home.html, "meta").map(({ name, property, content }) => [name ?? property, content]),
  );
  expect("title", home.html.match(/<title[^>]*>([^<]*)/)?.[1], "Sample school");
  expect("description", meta.description, "Learn & grow");
  expect("shared title", meta["og:title"], "Sample school");
  expect("shared image", meta["og:image"], `${CMS_URL}/media/${site.image.id}`);
  const canonical = (html) => tags(html, "link").find(({ rel }) => rel === "canonical")?.href;
  // Next.js leaves out the slash of the front page.
  expect("canonical address", canonical(home.html)?.replace(/\/$/, ""), SITE_URL);

  const about = await open("/about");
  expect("a second page's title", about.html.match(/<title[^>]*>([^<]*)/)?.[1], "About us");
  expect("a second page's canonical address", canonical(about.html), `${SITE_URL}/about`);
  expect("a page without a description has one", /name="description"/.test(about.html), false);
  for (const text of ["About us</h1>", "Page summary"])
    expect(`a page with a summary does not show ${text}`, unescape(about.html).includes(text));
  expect("a page's picture", tags(about.html, "img").map(({ src }) => src), [`${CMS_URL}/media/${site.image.id}?w=640`]);
  expect("a page two levels down", (await open("/about/team")).status, 200);

  const moved = await open("/about-old?utm_source=mail");
  expect("an alias does not redirect for good", [301, 308].includes(moved.status));
  // Browsers must not keep it, because editors can move a page back.
  expect("an alias's cache rule", /no-cache|no-store/.test(moved.cache ?? ""));
  expect("an alias leads to", moved.location?.replace(/^https?:\/\/[^/]*/, ""), "/about?utm_source=mail");

  // An unpublished page, a page that never was, and addresses that no page can have.
  for (const path of ["/plans", "/nope", "/favicon.ico", "/about/no%20spaces"]) {
    const missing = await open(path);
    expect(`${path}'s status`, missing.status, 404);
    // The App Router sends its not-found page as data that the browser draws.
    expect(`${path} does not say it is not found`, missing.html.includes("Page not found"));
  }
  const sitemap = await open("/sitemap.xml");
  expect("sitemap's type", sitemap.type?.split(";")[0], "application/xml");
  expect(
    "sitemap",
    [...sitemap.html.matchAll(/<loc>([^<]*)/g)].map(([, url]) => url.slice(SITE_URL.length) || "/").sort(),
    ["/", "/about", "/about/team", "/courses", "/thanks"],
  );
}

async function checkPreview(open, site, title) {
  await retitle(title);
  const { token } = await admin("POST", "admin/pages/home/preview?edit=true");
  const draft = await open(`/cms-preview?token=${token}`);
  expect("preview's status", draft.status, 200);
  checkComponents("preview", draft.html, site, title);
  expect("preview may be framed by others", draft.csp, `frame-ancestors ${CMS_URL}`);
  expect("preview may be stored", /no-store/.test(draft.cache ?? ""));
  expect("an invalid token's status", (await open("/cms-preview?token=wrong")).status, 404);
  expect("front page shows a draft", (await open("/")).html.includes(title), false);
}

// ---- Running the apps

const env = {
  ...process.env,
  SITE_URL,
  HOST: "localhost", // for Astro's server
  NEXT_TELEMETRY_DISABLED: "1",
  ASTRO_TELEMETRY_DISABLED: "1",
};

/** Runs npm in `cwd` and throws its output when it fails. */
function npm(cwd, ...args) {
  const run = spawnSync("npm", args, { cwd, env, encoding: "utf8", timeout: 300_000 });
  if (run.status !== 0) throw new Error(`npm ${args.join(" ")} failed\n${run.stdout}\n${run.stderr}`);
}

async function freePort() {
  const server = http.createServer();
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  await new Promise((resolve) => server.close(resolve));
  return port;
}

/** Starts the built app, passes `run` a function that opens a path, and stops the app. */
async function serve(cwd, run) {
  const port = String(await freePort());
  const server = spawn("npm", ["start"], { cwd, env: { ...env, PORT: port }, detached: true, stdio: "ignore" });
  const open = async (path) => {
    const response = await fetch(`http://localhost:${port}${path}`, { redirect: "manual" });
    const [type, location, csp, cache] = [
      "content-type",
      "location",
      "content-security-policy",
      "cache-control",
    ].map((name) => response.headers.get(name));
    const html = await response.text();
    expect(`${path} holds the content key`, html.includes(BADDIE_CONTENT_API_KEY), false);
    return { status: response.status, html, type, location, csp, cache };
  };
  try {
    for (let attempt = 0; ; attempt++) {
      if (await fetch(`http://localhost:${port}/nope`).catch(() => undefined)) break;
      if (attempt === 120) throw new Error("did not start within 30 seconds");
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    await run(open);
  } finally {
    process.kill(-server.pid);
  }
}

async function check(app, cwd, site) {
  const { files, rebuilds } = APPS[app];
  const install = existsSync(join(cwd, "package-lock.json")) ? ["ci"] : ["install", `--before=${INSTALL_DATE}`];
  npm(cwd, ...install, "--no-audit", "--no-fund");
  const before = `Hero title before ${app}`;
  const after = `Hero title after ${app}`;
  await publish(await retitle(before));
  npm(cwd, "run", "build");
  for (const file of readdirSync(join(cwd, files), { recursive: true, withFileTypes: true }))
    if (file.isFile())
      expect(
        `${file.name} holds the content key`,
        readFileSync(join(file.parentPath, file.name)).includes(BADDIE_CONTENT_API_KEY),
        false,
      );
  const shows = async (open, title) => (await open("/")).html.includes(title);
  await serve(cwd, async (open) => {
    await checkSite(open, site, before);
    await checkPreview(open, site, after);
    await publish(await admin("GET", "admin/pages/home"));
    expect("a publish shows at once", await shows(open, after), !rebuilds);
  });
  if (!rebuilds) return;
  npm(cwd, "run", "build");
  await serve(cwd, async (open) => expect("a publish shows after a build", await shows(open, after)));
}

// Work in a copy, so the check neither uses nor leaves installed packages in the checkout.
const root = mkdtempSync(join(tmpdir(), "baddie-examples-"));
const repo = join(import.meta.dirname, "..");
const skip = ["node_modules", ".next", ".output", ".astro", "dist", ".env"];
const source = (path) => !skip.includes(basename(path));
let failed = false;
try {
  const site = await createSite();
  for (const folder of ["kit", "examples"])
    cpSync(join(repo, folder), join(root, folder), { recursive: true, filter: source });
  for (const app of only.length ? only : Object.keys(APPS)) {
    const started = Date.now();
    problems.length = 0;
    await check(app, join(root, "examples", app), site).catch((error) => problems.push(error.message));
    if (problems.length) failed = true;
    const seconds = Math.round((Date.now() - started) / 1000);
    console.log(`examples/${app}: ${problems.length ? problems.join("\n  ") : "ok"} (${seconds}s)`);
  }
} finally {
  rmSync(root, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
