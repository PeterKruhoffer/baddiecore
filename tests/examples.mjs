// Builds and starts each app in examples/, loads one draft from a stand-in CMS and checks
// what a visitor would read. Run it with `scripts/check examples`; it needs the network.
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

// Apps without a lockfile install only versions published by this date, so a new framework
// release cannot fail an unrelated push. Move it forward when you update the examples.
const INSTALL_DATE = "2026-12-22";
const APPS = ["next-pages", "next-app", "tanstack-start", "astro"];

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
const image = {
  id: "sample-image",
  filename: "sample.png",
  content_type: "image/png",
  size: 1024,
  alt: "Sample image",
};
const pdf = {
  id: "sample-pdf",
  filename: "price list.pdf",
  content_type: "application/pdf",
  size: 2048,
  alt: "",
};
const component = (type_id, fields, place = { region: "main" }) => ({ id: type_id, type_id, ...place, fields });
const content = {
  page: {
    id: "sample",
    title: "Sample",
    slug: "/",
    components: [
      component("hero", { title: "Hero title", body: richText("Hero body"), image: image.id }),
      component("text", {
        title: "Text title",
        body: richText("Text body", "/media/linked-pdf/terms.pdf"),
        file: pdf.id,
      }),
      component("teachers", { teachers: ["mette"] }),
      component("accordion", { title: "Accordion title" }),
      component("accordion-section", { title: "Section title" }, { region: "sections", parent: "accordion" }),
      // The page has a region of this name too, so an app that ignores parent shows it twice.
      { ...component("text", { title: "Nested title" }, { region: "content", parent: "accordion-section" }), id: "nested" },
    ],
  },
  template: { id: "sample", regions: [{ name: "main" }, { name: "content" }] },
  component_types: [],
  media: [image, pdf],
  links: [],
  items: [
    {
      id: "mette",
      type_id: "teacher",
      name: "Mette Holm",
      fields: { job_title: "Head teacher", biography: richText("Teacher biography") },
      media: [],
    },
  ],
};
const EXPECTED = [
  "Hero title",
  "Hero body",
  "Text title",
  "Text body",
  "Mette Holm",
  "Head teacher",
  "Teacher biography",
  "Accordion title",
  "Section title",
  "Nested title",
  `/media/${image.id}`,
];

/** What is wrong with a preview page, or undefined. */
function problem(status, html) {
  if (status !== 200) return `HTTP ${status}`;
  // Frameworks embed the draft in scripts as JSON, which visitors never see.
  const visible = html.replace(/<script[\s\S]*?<\/script>/g, "").replaceAll("&quot;", '"');
  if (visible.includes('"type":"doc"')) return "shows rich text as raw JSON";
  const missing = EXPECTED.filter((text) => !visible.includes(text));
  if (missing.length) return `does not show ${missing.join(", ")}`;
  if (visible.split("Nested title").length !== 2) return "shows a nested component outside its parent";
  if (!/data-baddie-region="content"[^>]*>\s*<\/div>/.test(visible)) return "leaves out an empty region";
}

const listen = (server) =>
  new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server.address().port)));
async function freePort() {
  const server = http.createServer();
  const port = await listen(server);
  await new Promise((resolve) => server.close(resolve));
  return port;
}

const cms = http.createServer((_, response) => {
  response.setHeader("Content-Type", "application/json");
  response.end(JSON.stringify(content));
});
const env = {
  ...process.env,
  CMS_URL: `http://127.0.0.1:${await listen(cms)}`,
  BADDIE_CONTENT_API_KEY: "k".repeat(32),
  NEXT_TELEMETRY_DISABLED: "1",
  ASTRO_TELEMETRY_DISABLED: "1",
};
// Files download from the CMS, not from the app's own address.
EXPECTED.push(
  `href="${env.CMS_URL}/media/${pdf.id}/price%20list.pdf"`,
  `href="${env.CMS_URL}/media/linked-pdf/terms.pdf"`,
);

/** Runs npm in `cwd` and throws its output when it fails. */
function npm(cwd, ...args) {
  const run = spawnSync("npm", args, { cwd, env, encoding: "utf8", timeout: 300_000 });
  if (run.status !== 0) throw new Error(`npm ${args[0]} failed\n${run.stdout}\n${run.stderr}`);
}

async function check(app, cwd) {
  const install = existsSync(join(cwd, "package-lock.json"))
    ? ["ci"]
    : ["install", `--before=${INSTALL_DATE}`];
  npm(cwd, ...install, "--no-audit", "--no-fund");
  npm(cwd, "run", "build");
  const port = String(await freePort());
  // Astro's server reads HOST and PORT; the others take flags.
  const flags = app === "astro" ? [] : ["--", "--port", port];
  const server = spawn("npm", ["run", "start", ...flags], {
    cwd,
    env: { ...env, HOST: "localhost", PORT: port },
    detached: true,
    stdio: "ignore",
  });
  try {
    const open = async (path) => {
      const response = await fetch(`http://localhost:${port}${path}`);
      return problem(response.status, await response.text());
    };
    for (let attempt = 0; attempt < 120; attempt++) {
      await new Promise((resolve) => setTimeout(resolve, 250));
      const draft = await open("/cms-preview?token=sample").catch(() => "not listening yet");
      if (draft === "not listening yet") continue;
      if (draft || app !== "next-app") return draft;
      // The admin's View site button opens the published page.
      const published = await open("/");
      return published && `published page: ${published}`;
    }
    return "did not start within 30 seconds";
  } finally {
    process.kill(-server.pid);
  }
}

// Work in a copy, so the check neither uses nor leaves installed packages in the checkout.
const root = mkdtempSync(join(tmpdir(), "baddie-examples-"));
const repo = join(import.meta.dirname, "..");
const source = (path) => !["node_modules", ".next", ".astro", "dist"].includes(basename(path));
let failed = false;
try {
  for (const folder of ["kit", "examples"])
    cpSync(join(repo, folder), join(root, folder), { recursive: true, filter: source });
  for (const app of APPS) {
    const started = Date.now();
    const found = await check(app, join(root, "examples", app)).catch((error) => error.message);
    if (found) failed = true;
    const seconds = Math.round((Date.now() - started) / 1000);
    console.log(`examples/${app}: ${found ?? "ok"} (${seconds}s)`);
  }
} finally {
  cms.close();
  rmSync(root, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
