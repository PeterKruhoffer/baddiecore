// Builds the marketing and docs site into dist/.
//   node build.mjs           build once; fails on a broken link in the docs
//   node build.mjs --serve   build, then serve dist/ on $PORT (default 4321)
// The docs pages are this repository's own Markdown files, so there is no second copy to update.
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, join, normalize, relative } from "node:path";
import { Marked } from "marked";

const site = import.meta.dirname;
const repo = dirname(site);
const dist = join(site, "dist");
const github = "https://github.com/PeterKruhoffer/baddiecore";

// The docs menu. `section` takes one "## " section of a file instead of all of it.
const menu = {
  "Start here": [
    { slug: "quick-start", label: "Quick start", file: "README.md", section: "Quick start" },
    { slug: "overview", label: "How it fits together", file: "docs/overview.md" },
    { slug: "glossary", label: "Glossary", file: "GLOSSARY.md" },
  ],
  "Edit a site": [{ slug: "editing", label: "Editing and publishing", file: "docs/editing.md" }],
  "Build a site": [
    { slug: "headless", label: "Headless integration", file: "docs/headless.md" },
    { slug: "agents", label: "Agents", file: "docs/agents.md" },
    { slug: "content-cli", label: "Definitions in Git", file: "docs/content-cli.md" },
  ],
  "Run it": [
    { slug: "deployment", label: "Deployment", file: "docs/deployment.md" },
    { slug: "authentication", label: "Authentication", file: "docs/authentication.md" },
    { slug: "development", label: "Development", file: "docs/development.md" },
  ],
  Reference: [{ slug: "api", label: "API contract", file: "CONTRACT.md" }],
};
const pages = Object.values(menu).flat();
const problems = [];

const read = (file) => readFileSync(join(repo, file), "utf8");
const escape = (text) =>
  text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const fill = (template, values) =>
  template.replace(/\{\{(\w+)\}\}/g, (_, name) => {
    if (!(name in values)) throw new Error(`no value for {{${name}}}`);
    return values[name];
  });

/** Code with its comments dimmed. */
function code(text, language = "") {
  const comment = /^(sh|bash|yaml|dotenv)$/.test(language)
    ? /(^|\s)(#.*)$/gm
    : /^(js|jsx|ts|tsx|rust)$/.test(language)
      ? /(^|\s)(\/\/.*)$/gm
      : null;
  const html = escape(text);
  return `<pre tabindex="0"><code>${comment ? html.replace(comment, "$1<i>$2</i>") : html}</code></pre>`;
}

/** The anchor GitHub gives a heading, so links work there and here. */
const anchor = (text) =>
  text.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").trim().replace(/\s/g, "-");

function render(page) {
  let source = read(page.file).replace(/^\[Back to README\].*$/m, "");
  if (page.section) {
    const start = source.indexOf(`## ${page.section}\n`);
    if (start < 0) throw new Error(`${page.file} has no section "${page.section}"`);
    const end = source.indexOf("\n## ", start);
    source = source.slice(start + 1, end < 0 ? undefined : end);
  }
  page.anchors = new Set();
  page.links = [];
  page.contents = [];

  const marked = new Marked({
    renderer: {
      heading({ tokens, depth, text }) {
        const html = this.parser.parseInline(tokens);
        const plain = html.replace(/<[^>]+>/g, "");
        if (depth === 1) {
          page.title = plain;
          return "";
        }
        let id = anchor(text.replace(/[`*]/g, ""));
        for (let i = 1; page.anchors.has(id); i++) id = `${anchor(text)}-${i}`;
        page.anchors.add(id);
        if (depth === 2) page.contents.push([id, plain]);
        return `<h${depth} id="${id}"><a href="#${id}">${html}</a></h${depth}>\n`;
      },
      link({ href, tokens }) {
        return `<a href="${escape(resolve(page, href))}">${this.parser.parseInline(tokens)}</a>`;
      },
      image({ href, text }) {
        const file = join(dirname(page.file), href);
        mkdirSync(join(dist, "docs"), { recursive: true });
        cpSync(join(repo, file), join(dist, "docs", href));
        return `<a class="figure" href="/docs/${href}"><img src="/docs/${href}" alt="${escape(text)}"></a>`;
      },
      code: ({ text, lang }) => code(text, lang),
    },
  });
  const html = marked.parse(source);
  page.title ??= page.section;
  // Wide tables scroll on their own instead of widening the page.
  page.html = html.replace(/<table>[\s\S]*?<\/table>/g, '<div class="scroll" tabindex="0">$&</div>');
}

/** Where a link in a Markdown file goes on this site: another page, GitHub or elsewhere. */
function resolve(page, href) {
  if (/^[a-z]+:/i.test(href)) return href;
  const [path, hash = ""] = href.split("#");
  const file = path ? normalize(join(dirname(page.file), path)) : page.file;
  const target = path ? pages.find((p) => p.file === file) : page;
  if (target) {
    if (hash) page.links.push({ target, hash, href });
    return `${target === page ? "" : `/docs/${target.slug}`}${hash && `#${hash}`}`;
  }
  if (!existsSync(join(repo, file))) problems.push(`${page.file}: ${href} does not exist`);
  const kind = existsSync(join(repo, file)) && statSync(join(repo, file)).isDirectory() ? "tree" : "blob";
  return `${github}/${kind}/main/${file}${hash && `#${hash}`}`;
}

/** The admin's colors, so the site and the CMS cannot drift apart. */
function colors() {
  const tokens = read("web/src/theme.css").match(/^ {2}--[\w-]+: light-dark\(.*\);$/gm) ?? [];
  if (!tokens.length) throw new Error("web/src/theme.css has no light-dark() colors");
  return `:root {\n${tokens.join("\n")}\n  --focus: var(--cut);\n}\n`;
}

function build() {
  rmSync(dist, { recursive: true, force: true });
  cpSync(join(site, "src"), dist, { recursive: true, filter: (file) => extname(file) !== ".html" });
  const template = (name) => readFileSync(join(site, "src", name), "utf8");
  const write = (path, html) => {
    mkdirSync(dirname(join(dist, path)), { recursive: true });
    writeFileSync(join(dist, path), html);
  };
  write("colors.css", colors());

  pages.forEach(render);
  for (const page of pages)
    for (const { target, hash, href } of page.links)
      if (!target.anchors.has(hash)) problems.push(`${page.file}: ${href} has no such heading`);
  if (problems.length) throw new Error(`broken links in the docs:\n  ${problems.join("\n  ")}`);

  const nav = (current) =>
    Object.entries(menu)
      .map(([group, items]) => {
        const links = items.map((p) => `<li><a href="/docs/${p.slug}"${p === current ? ' aria-current="page"' : ""}>${p.label}</a></li>`);
        return `<h2>${group}</h2><ul>${links.join("")}</ul>`;
      })
      .join("");
  for (const page of pages)
    write(
      `docs/${page.slug}.html`,
      fill(template("docs.html"), {
        github,
        nav: nav(page),
        title: page.title,
        body: page.html,
        source: `${github}/blob/main/${page.file}`,
        contents:
          page.contents.length > 1
            ? `<nav class="contents" aria-label="On this page"><h2>On this page</h2><ul>${page.contents.map(([id, text]) => `<li><a href="#${id}">${text}</a></li>`).join("")}</ul></nav>`
            : "",
      }),
    );
  write("docs/index.html", '<!doctype html><meta http-equiv="refresh" content="0;url=/docs/quick-start"><a href="/docs/quick-start">Quick start</a>');
  write("index.html", fill(template("index.html"), { github }));
  write("404.html", template("404.html"));
}

const start = performance.now();
build();
console.log(`built ${pages.length + 2} pages in ${Math.round(performance.now() - start)} ms`);

if (process.argv.includes("--serve")) {
  const types = { ".html": "text/html; charset=utf-8", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".mp4": "video/mp4", ".jpg": "image/jpeg", ".webp": "image/webp", ".vtt": "text/vtt" };
  createServer((request, response) => {
    const path = normalize(decodeURIComponent(new URL(request.url, "http://x").pathname));
    const file = [path, `${path}.html`, join(path, "index.html")]
      .map((p) => join(dist, p))
      .find((p) => !relative(dist, p).startsWith("..") && existsSync(p) && statSync(p).isFile());
    const body = readFileSync(file ?? join(dist, "404.html"));
    const headers = { "content-type": types[extname(file ?? "404.html")] ?? "text/plain", "cache-control": "no-store", "accept-ranges": "bytes" };
    // Safari and seeking in Chrome need byte ranges for video.
    const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.range ?? "");
    if (file && range) {
      const from = Number(range[1]);
      const to = range[2] ? Math.min(Number(range[2]), body.length - 1) : body.length - 1;
      response.writeHead(206, { ...headers, "content-range": `bytes ${from}-${to}/${body.length}` });
      return response.end(body.subarray(from, to + 1));
    }
    response.writeHead(file ? 200 : 404, headers).end(body);
  }).listen(process.env.PORT ?? 4321, () => console.log(`http://localhost:${process.env.PORT ?? 4321}`));
}
