// Gives a real model each request in tests/mcp-cases.json and checks which MCP tools it
// called. Costs money: it runs Claude Code on your account. See docs/agents.md.
//   MCP_URL=… MCP_TOKEN=… node scripts/mcp-cases.mjs [words in the request]
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";

const { MCP_URL, MCP_TOKEN } = process.env;
if (!MCP_URL || !MCP_TOKEN) {
  console.error("Set MCP_URL and MCP_TOKEN to a throwaway site; the cases edit pages.");
  process.exit(2);
}
const config = {
  mcpServers: {
    baddiecore: { type: "http", url: MCP_URL, headers: { Authorization: "Bearer ${MCP_TOKEN}" } },
  },
};
const filter = process.argv.slice(2).join(" ").toLowerCase();
const cases = JSON.parse(readFileSync(new URL("../tests/mcp-cases.json", import.meta.url), "utf8"));
let failed = 0;
for (const { ask, calls, never } of cases) {
  if (!ask.toLowerCase().includes(filter)) continue;
  const args = ["-p", ask, "--output-format", "stream-json", "--verbose", "--strict-mcp-config"];
  args.push("--mcp-config", JSON.stringify(config), "--allowedTools", "mcp__baddiecore");
  const run = spawnSync("claude", args, { encoding: "utf8", maxBuffer: 1 << 28 });
  if (run.error || run.status !== 0) {
    console.error(run.error?.message ?? (run.stderr || run.stdout));
    process.exit(1);
  }
  const called = run.stdout
    .split("\n")
    .filter(Boolean)
    .flatMap((line) => JSON.parse(line).message?.content ?? [])
    .filter((part) => part.type === "tool_use" && part.name.startsWith("mcp__baddiecore__"))
    .map((part) => part.name.slice("mcp__baddiecore__".length));
  const missing = calls.filter((name) => !called.includes(name));
  const wrong = never.filter((name) => called.includes(name));
  const ok = !missing.length && !wrong.length;
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${ask}\n     called: ${called.join(", ") || "nothing"}`);
  if (missing.length) console.log(`     missing: ${missing.join(", ")}`);
  if (wrong.length) console.log(`     should not call: ${wrong.join(", ")}`);
}
process.exit(failed ? 1 : 0);
