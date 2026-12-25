// The docs name every setting, route, webhook event and MCP tool that the code has, and no other.
import assert from "node:assert/strict";
import { globSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";

const repo = join(import.meta.dirname, "..");
const read = (file) => readFileSync(join(repo, file), "utf8");
const readAll = (...patterns) =>
  patterns.flatMap((pattern) => globSync(pattern, { cwd: repo })).map(read).join("\n");
const all = (text, pattern) => new Set([...text.matchAll(pattern)].map((match) => match[1]));

const rust = readAll("src/**/*.rs");
const docs = readAll("docs/*.md", "README.md", "CONTRACT.md");

/** Fails with one line per name that only one side has. */
function assertSame(code, documented, inCode, inDocs) {
  const problems = [
    ...[...code].filter((name) => !documented.has(name)).map((name) => `${name} is in ${inCode}, not in ${inDocs}`),
    ...[...documented].filter((name) => !code.has(name)).map((name) => `${name} is in ${inDocs}, not in ${inCode}`),
  ];
  assert.equal(problems.length, 0, problems.sort().join("\n"));
}

test("docs/settings.md lists the settings that the server and compose.yaml read", () => {
  const server = all(rust, /\b(?:setting|var)\(\s*"([A-Z_]+)"/g);
  const compose = all(read("compose.yaml"), /\$\{([A-Z_]+)/g).add("COMPOSE_PROFILES");
  const table = all(read("docs/settings.md"), /^\| `([A-Z_]+)` \|/gm);
  assertSame(new Set([...server, ...compose]), table, "src/ or compose.yaml", "a table in docs/settings.md");
});

test("compose.yaml passes on every setting that .env can hold for the server", () => {
  // The image sets these to match its own ports and folders.
  const fixed = ["PORT", "BADDIE_BIND", "BADDIE_STATIC"];
  const section = read("docs/settings.md").split("## Only for Docker Compose")[0];
  const media = read("docs/settings.md").split("## Media storage")[1];
  const wanted = [...all(section, /^\| `([A-Z_]+)` \|/gm), ...all(media, /`((?:AWS|AZURE)_[A-Z_]+)(?:=true)?`/g)];
  const passed = all(read("compose.yaml"), /^ {6}([A-Z_]+):/gm);
  assert.deepEqual(wanted.filter((name) => !fixed.includes(name) && !passed.has(name)), []);
});

test("the docs name no setting that does not exist", () => {
  const known = all(rust + readAll("scripts/{content,backup,restore}"), /\b(BADDIE_[A-Z_]+)/g);
  assert.deepEqual([...all(docs, /\b(BADDIE_[A-Z_]+[A-Z])/g)].filter((name) => !known.has(name)), []);
});

test("CONTRACT.md lists the routes and methods that the server has", () => {
  const normal = (path) => path.replace(/\{[^}]*\}/g, "{}");
  const routes = new Set();
  for (const file of globSync("*.rs", { cwd: join(repo, "src") })) {
    const source = read(`src/${file}`);
    // Two routers are nested below a path: all of src/headless.rs, and `admin` in src/lib.rs.
    const admin = source.indexOf("let admin = ");
    const adminEnd = source.indexOf(";", admin);
    const prefix = (at) =>
      file === "headless.rs" ? "/api/headless" : admin >= 0 && at > admin && at < adminEnd ? "/api/admin" : "";
    for (const start of source.matchAll(/\.route\(\s*"([^"]+)"\s*,/g)) {
      // The rest of the call, up to its closing parenthesis.
      let depth = 1;
      let end = start.index + start[0].length;
      while (depth > 0) depth += { "(": 1, ")": -1 }[source[end++]] ?? 0;
      const handlers = source.slice(start.index + start[0].length, end);
      for (const [, method] of handlers.matchAll(/\b(get|post|put|delete|patch)\(/g))
        routes.add(`${method.toUpperCase()} ${prefix(start.index)}${normal(start[1])}`);
    }
  }
  const contract = new Set();
  for (const line of read("CONTRACT.md").split("\n"))
    if (line.startsWith("- `"))
      for (const [, method, path] of line.matchAll(/`(GET|POST|PUT|DELETE|PATCH) (\/[^`?\s]*)/g))
        contract.add(`${method} ${normal(path)}`);
  // Only a sign-in provider of your own has this one.
  contract.delete("GET /api/login");
  assertSame(routes, contract, "src/", "CONTRACT.md");
});

test("the docs list the webhook events that the server sends", () => {
  const events = all(rust, /"((?:page|component|item)\.(?:un)?published|review\.[a-z_]+)"/g);
  const named = (file) => all(read(file), /\b((?:page|component|item)\.(?:un)?published|review\.[a-z_]+)\b/g);
  assertSame(events, named("CONTRACT.md"), "src/", "CONTRACT.md");
  assertSame(events, named("docs/headless.md"), "src/", "docs/headless.md");
});

test("docs/agents.md lists the MCP tools", () => {
  // tests/api.rs compares mcp-tools.json with what the server sends.
  const tools = new Set(JSON.parse(read("tests/mcp-tools.json")).tools.map((tool) => tool.name));
  const table = read("docs/agents.md").split("## What an agent can do")[1].split("\n## ")[0];
  const rows = table.split("\n").filter((line) => line.startsWith("| `")).join("\n");
  assertSame(tools, all(rows, /`([a-z_]+)`/g), "tests/mcp-tools.json", "the table in docs/agents.md");
});
