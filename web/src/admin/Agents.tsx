import { createSignal, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { copyText } from "../lib/clipboard";
import { createRequest } from "../lib/resource";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { Agent } from "../types";

const styles = stylex.create({
  section: { marginTop: 36, maxWidth: 860 },
  panel: { marginBottom: 18 },
  copyRow: { display: "flex", alignItems: "stretch", gap: 8, marginBlock: 8 },
  code: {
    flex: 1,
    minWidth: 0,
    fontFamily: "monospace",
    fontSize: 12,
    lineHeight: 1.6,
    padding: "9px 12px",
    borderRadius: "var(--radius)",
    backgroundColor: "var(--wash)",
    overflowWrap: "anywhere",
    whiteSpace: "pre-wrap",
  },
  apps: { display: "flex", flexWrap: "wrap", gap: 8, marginBlock: 14 },
  steps: { margin: "0 0 12px", paddingLeft: 20, lineHeight: 1.7, fontSize: 13 },
  link: { display: "inline-block", marginBottom: 12 },
  list: { margin: 0, padding: 0, listStyleType: "none" },
  row: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 12,
    padding: "14px 0",
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  detail: { display: "block", fontSize: 12, lineHeight: 1.6, color: "var(--muted)" },
  tokenForm: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(min(170px, 100%), 1fr))",
    gap: 12,
    alignItems: "end",
  },
});

const name = "baddiecore";
const apps = [
  {
    id: "claude",
    label: "Claude",
    steps: [
      "Open the link below. Claude fills in the name and address.",
      "Add the connector, then choose Connect and approve it here.",
    ],
    link: (url: string) =>
      `https://claude.ai/customize/connectors?${new URLSearchParams({
        modal: "add-custom-connector",
        connectorName: "Baddiecore",
        connectorUrl: url,
      })}`,
  },
  {
    id: "chatgpt",
    label: "ChatGPT",
    steps: [
      "On chatgpt.com/plugins, choose + and add a custom MCP server.",
      "Paste the address above and choose OAuth.",
      "Create it as a plugin, install it, then approve it here.",
    ],
  },
  {
    id: "claude-code",
    label: "Claude Code",
    steps: ["Run this in a terminal. Then run /mcp in Claude Code to sign in."],
    command: (url: string) => `claude mcp add --transport http ${name} ${url}`,
  },
  {
    id: "codex",
    label: "Codex",
    steps: ["Run these in a terminal. The second one opens your browser to sign in."],
    command: (url: string) => `codex mcp add ${name} --url ${url}\ncodex mcp login ${name}`,
  },
  {
    id: "other",
    label: "Other",
    steps: [
      "Add a remote MCP server, also called streamable HTTP, with the address above.",
      "If the app cannot open a browser, create a token below and send it as the header Authorization: Bearer <token>.",
    ],
  },
] satisfies {
  id: string;
  label: string;
  steps: string[];
  link?: (url: string) => string;
  command?: (url: string) => string;
}[];

function CopyText(p: { text: string; label: string }) {
  const [state, setState] = createSignal<"idle" | "copied" | "failed">("idle");
  return (
    <div {...stylex.attrs(styles.copyRow)}>
      <code {...stylex.attrs(styles.code)}>{p.text}</code>
      <button
        {...stylex.attrs(common.button)}
        type="button"
        aria-label={`Copy ${p.label}`}
        onClick={async () => {
          setState((await copyText(p.text)) ? "copied" : "failed");
          setTimeout(() => setState("idle"), 2500);
        }}
      >
        {state() === "copied" ? "Copied" : state() === "failed" ? "Copy failed" : "Copy"}
      </button>
    </div>
  );
}

/** Connects AI agents to this member's account, and lists the connected ones. */
export function Agents(p: { id: string; isAdmin: boolean }) {
  const request = createRequest(api.agents);
  const [appId, setAppId] = createSignal(apps[0].id);
  const app = () => apps.find((app) => app.id === appId())!;
  const [created, setCreated] = createSignal<{ id: string; token: string }>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setError("");
    try {
      await action();
      await request.refetch();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy(false);
    }
  }
  function disconnect(agent: Agent) {
    if (confirm(`Disconnect ${agent.name}? It stops working at once.`))
      void run(async () => {
        await api.removeAgent(agent.id);
        if (created()?.id === agent.id) setCreated(undefined);
      });
  }
  return (
    <section {...stylex.attrs(styles.section)} aria-labelledby="agents-heading">
      <h2 id="agents-heading" {...stylex.attrs(common.heading)}>
        Connect an agent
      </h2>
      <p {...stylex.attrs(common.muted)}>
        An AI agent works as you, with your role and paths. It changes drafts
        {p.isAdmin && ", templates and component types"} and submits pages for review. It cannot
        publish.
      </p>
      <Show when={request.error()}>
        <ErrorAlert
          message={
            request.error() instanceof Error ? (request.error() as Error).message : "Request failed"
          }
          screen="Account: agents"
        />
      </Show>
      <Show when={request.value()}>
        {(value) => (
          <>
            <Show
              when={value().url}
              fallback={
                <p {...stylex.attrs(common.notice)}>
                  Agents are off. Set BADDIE_MCP=true on the server to turn them on.
                </p>
              }
            >
              {(url) => (
                <>
                  <div {...stylex.attrs(common.panel, styles.panel)}>
                    <strong>Address</strong>
                    <CopyText text={url()} label="address" />
                    <div {...stylex.attrs(styles.apps)} role="group" aria-label="Your app">
                      <For each={apps}>
                        {(item) => (
                          <button
                            {...stylex.attrs(common.button, appId() === item.id && common.selected)}
                            type="button"
                            aria-pressed={appId() === item.id ? "true" : "false"}
                            onClick={() => setAppId(item.id)}
                          >
                            {item.label}
                          </button>
                        )}
                      </For>
                    </div>
                    <ol {...stylex.attrs(styles.steps)}>
                      <For each={app().steps}>{(step) => <li>{step}</li>}</For>
                    </ol>
                    <Show when={app().command}>
                      {(command) => <CopyText text={command()(url())} label="command" />}
                    </Show>
                    <Show when={app().link}>
                      {(link) => (
                        <a
                          {...stylex.attrs(common.button, common.primary, styles.link)}
                          href={link()(url())}
                          target="_blank"
                          rel="noreferrer"
                        >
                          Open {app().label} ↗
                        </a>
                      )}
                    </Show>
                  </div>
                  <form
                    {...stylex.attrs(common.panel, styles.panel)}
                    onSubmit={(e) => {
                      e.preventDefault();
                      const form = e.currentTarget;
                      const data = new FormData(form);
                      void run(async () => {
                        const result = await api.createAgentToken({
                          name: String(data.get("name")),
                          write: data.get("access") === "write",
                          days: Number(data.get("days")),
                        });
                        setCreated(result);
                        form.reset();
                      });
                    }}
                  >
                    <strong>Personal token</strong>
                    <p {...stylex.attrs(common.muted)}>
                      For scripts, CI and agents without a browser.
                    </p>
                    <div {...stylex.attrs(styles.tokenForm)}>
                      <label {...stylex.attrs(common.label)}>
                        Token name
                        <input
                          {...stylex.attrs(common.control)}
                          name="name"
                          maxlength={100}
                          placeholder="CI"
                          required
                        />
                      </label>
                      <label {...stylex.attrs(common.label)}>
                        Access
                        <select {...stylex.attrs(common.control)} name="access">
                          <option value="read">Read only</option>
                          <option value="write">Read and write</option>
                        </select>
                      </label>
                      <label {...stylex.attrs(common.label)}>
                        Expires after
                        <select {...stylex.attrs(common.control)} name="days">
                          <option value="30">30 days</option>
                          <option value="90">90 days</option>
                          <option value="365">1 year</option>
                        </select>
                      </label>
                    </div>
                    <button {...stylex.attrs(common.button)} disabled={busy()}>
                      Create token
                    </button>
                    <Show when={created()}>
                      {(created) => (
                        <div role="status">
                          <p>Copy the token now. It is not shown again.</p>
                          <CopyText text={created().token} label="token" />
                        </div>
                      )}
                    </Show>
                  </form>
                </>
              )}
            </Show>
            {error() && <ErrorAlert message={error()} screen="Account: agents" />}
            <div {...stylex.attrs(common.panel)}>
              <strong>{p.isAdmin ? "Connected agents, all members" : "Connected agents"}</strong>
              <ul {...stylex.attrs(styles.list)} aria-label="Connected agents">
                <For
                  each={value().agents}
                  fallback={<li {...stylex.attrs(styles.row, common.muted)}>None yet.</li>}
                >
                  {(agent) => (
                    <li {...stylex.attrs(styles.row)}>
                      <span>
                        <strong>{agent.name}</strong>
                        <span {...stylex.attrs(styles.detail)}>
                          {p.isAdmin && `${agent.member_id === p.id ? "You" : agent.member_id} · `}
                          {agent.kind === "token" ? "Token" : "Browser sign-in"} ·{" "}
                          {agent.write ? "Read and write" : "Read only"}
                        </span>
                        <span {...stylex.attrs(styles.detail)}>
                          {agent.last_used_at === null
                            ? "Never used"
                            : `Last used ${formatTime(agent.last_used_at)}`}{" "}
                          · Expires {formatTime(agent.expires_at)}
                        </span>
                      </span>
                      <button
                        {...stylex.attrs(common.button)}
                        type="button"
                        aria-label={`Disconnect ${agent.name}`}
                        disabled={busy()}
                        onClick={() => disconnect(agent)}
                      >
                        Disconnect
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </div>
          </>
        )}
      </Show>
    </section>
  );
}
