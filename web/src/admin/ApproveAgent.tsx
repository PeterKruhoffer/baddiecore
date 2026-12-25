import { createSignal, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api, ApiError } from "../lib/api";
import { createRequest } from "../lib/resource";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { Icon } from "./Icon";
import { Login } from "./Login";
import "./desk.css";

const styles = stylex.create({
  page: {
    minHeight: "100dvh",
    display: "grid",
    placeItems: "center",
    backgroundColor: "var(--rail)",
  },
  card: { width: "min(460px, 92vw)", padding: "clamp(24px, 5vw, 40px)" },
  heading: {
    fontSize: 26,
    letterSpacing: "-0.03em",
    margin: "30px 0 0",
    fontWeight: 650,
    overflowWrap: "anywhere",
  },
  choices: { borderWidth: 0, margin: "18px 0", padding: 0, display: "grid", gap: 8 },
  choice: {
    display: "flex",
    gap: 10,
    alignItems: "flex-start",
    padding: 12,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius)",
    fontSize: 13,
    lineHeight: 1.5,
    cursor: "pointer",
  },
  detail: { display: "block", color: "var(--muted)" },
  actions: { display: "flex", gap: 8, marginTop: 18 },
  grow: { flex: 1 },
  link: {
    font: "inherit",
    color: "var(--accent)",
    backgroundColor: "transparent",
    borderWidth: 0,
    padding: 0,
    cursor: "pointer",
    textDecoration: "underline",
  },
});

/** Where an app's sign-in arrives. The member decides what the app may do as them. */
export function ApproveAgent() {
  const query = Object.fromEntries(new URLSearchParams(location.search));
  const client = createRequest(() =>
    api.agentClient(query.client_id ?? "", query.redirect_uri ?? ""),
  );
  const signedOut = () => {
    const error = client.error();
    return error instanceof ApiError && error.status === 401;
  };
  const [switching, setSwitching] = createSignal(false);
  const [write, setWrite] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [done, setDone] = createSignal(false);
  const [cancelled, setCancelled] = createSignal(false);
  async function allow() {
    setBusy(true);
    setError("");
    try {
      const { redirect_url } = await api.approveAgent(query, write());
      setDone(true);
      window.location.assign(redirect_url);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    } finally {
      setBusy(false);
    }
  }
  return (
    <Show
      when={!signedOut() && !switching()}
      fallback={<Login onSuccess={() => window.location.reload()} switchAccount={switching()} />}
    >
      <main id="sign-in" {...stylex.attrs(styles.page)}>
        <form
          {...stylex.attrs(common.panel, styles.card)}
          onSubmit={(e) => {
            e.preventDefault();
            void allow();
          }}
        >
          <div class="wordmark">
            <Icon name="brand" />
            Baddiecore
          </div>
          <Show when={client.error()}>
            <h1 {...stylex.attrs(styles.heading)}>This sign-in cannot continue</h1>
            <ErrorAlert
              message={
                client.error() instanceof Error
                  ? (client.error() as Error).message
                  : "Request failed"
              }
              screen="Approve agent"
            />
          </Show>
          <Show when={!client.error() && client.value()}>
            {(app) => (
              <Show
                when={!done() && !cancelled()}
                fallback={
                  <>
                    <h1 {...stylex.attrs(styles.heading)}>{cancelled() ? "Cancelled" : "Done"}</h1>
                    <p {...stylex.attrs(common.muted)} role="status">
                      {/* Cancel stays here: anyone can register an app, so its address may be a trap. */}
                      {cancelled()
                        ? "The app got no access. You can close this tab."
                        : `Return to ${app().name}. You can close this tab.`}
                    </p>
                  </>
                }
              >
                {/* Anyone can register an app under any name, so a web app goes by the host that receives the sign-in. */}
                <h1 {...stylex.attrs(styles.heading)}>
                  Let {app().local ? app().name : app().host} work as you?
                </h1>
                <p {...stylex.attrs(common.muted)}>
                  <Show when={!app().local}>It calls itself {app().name}. </Show>
                  Signed in as <strong>{app().member}</strong>.{" "}
                  <button
                    {...stylex.attrs(styles.link)}
                    type="button"
                    onClick={async () => {
                      const result = await api.logout().catch(() => undefined);
                      if (result?.redirect_url) window.location.assign(result.redirect_url);
                      else setSwitching(true);
                    }}
                  >
                    Use another account
                  </button>
                </p>
                <fieldset {...stylex.attrs(styles.choices)}>
                  <legend {...stylex.attrs(common.label)}>What may it do?</legend>
                  <label {...stylex.attrs(styles.choice)}>
                    <input
                      type="radio"
                      name="access"
                      checked={write()}
                      onChange={() => setWrite(true)}
                    />
                    <span>
                      <strong>Read and write</strong>
                      <span {...stylex.attrs(styles.detail)}>
                        Change drafts and submit them for review. For an administrator, also change
                        templates and component types. It cannot publish or delete.
                      </span>
                    </span>
                  </label>
                  <label {...stylex.attrs(styles.choice)}>
                    <input
                      type="radio"
                      name="access"
                      checked={!write()}
                      onChange={() => setWrite(false)}
                    />
                    <span>
                      <strong>Read only</strong>
                      <span {...stylex.attrs(styles.detail)}>
                        Read drafts, templates and history.
                      </span>
                    </span>
                  </label>
                </fieldset>
                <p {...stylex.attrs(common.notice)}>
                  {app().local
                    ? "The sign-in goes to an app on this computer."
                    : `The sign-in goes to ${app().host}.`}{" "}
                  Allow it only if you just started this. It lasts 30 days, and you can disconnect
                  it under Account.
                </p>
                {error() && <ErrorAlert message={error()} screen="Approve agent" />}
                <div {...stylex.attrs(styles.actions)}>
                  <button
                    {...stylex.attrs(common.button, styles.grow)}
                    type="button"
                    disabled={busy()}
                    onClick={() => setCancelled(true)}
                  >
                    Cancel
                  </button>
                  <button
                    {...stylex.attrs(common.button, common.primary, styles.grow)}
                    disabled={busy()}
                  >
                    Allow
                  </button>
                </div>
              </Show>
            )}
          </Show>
        </form>
      </main>
    </Show>
  );
}
