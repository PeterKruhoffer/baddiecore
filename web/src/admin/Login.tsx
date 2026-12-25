import { createSignal, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { createRequest } from "../lib/resource";
import { leaveForProvider } from "../lib/signIn";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { Icon } from "./Icon";
const styles = stylex.create({
  login: {
    minHeight: "100dvh",
    display: "grid",
    placeItems: "center",
    backgroundColor: "var(--rail)",
  },
  card: {
    width: "min(426px, 92vw)",
    padding: "clamp(24px, 5vw, 40px)",
  },
  heading: { fontSize: 30, letterSpacing: "-0.04em", margin: "30px 0 0", fontWeight: 650 },
  full: {
    marginTop: 14,
    fontWeight: 600,
    paddingBlock: 12,
    width: "100%",
    opacity: { default: 1, ":disabled": 0.5 },
    cursor: { default: "pointer", ":disabled": "not-allowed" },
  },
  other: {
    font: "inherit",
    fontSize: 13,
    color: "var(--accent)",
    backgroundColor: "transparent",
    borderWidth: 0,
    display: "block",
    margin: "14px auto 0",
    padding: 6,
    cursor: "pointer",
    textDecoration: { default: "none", ":hover": "underline" },
  },
});
const failures: Record<string, string> = {
  access:
    "Your account has no access here. Ask an administrator for it, or sign in with another account.",
  provider:
    "Single sign-on is not working right now. Try again later, or use a password if you have one.",
  attempt: "That sign-in took too long or was already used. Try again.",
};
export function Login(p: { onSuccess: () => void; switchAccount?: boolean }) {
  const config = createRequest(api.authConfig);
  const [username, setUsername] = createSignal("");
  const [password, setPassword] = createSignal("");
  const failure = new URLSearchParams(window.location.search).get("auth_error");
  const [error, setError] = createSignal(
    failure === null
      ? ""
      : (failures[failure] ??
          "Sign-in failed. Try again or ask your administrator to check your access."),
  );
  const [busy, setBusy] = createSignal(false);
  // With single sign-on, few people have a password, so the form stays out of the way.
  const [asked, setAsked] = createSignal(false);
  const singleSignOn = () => config.value()?.single_sign_on;
  const passwordForm = () => config.value()?.method === "password" && (asked() || !singleSignOn());
  function leave() {
    setBusy(true);
    leaveForProvider(!!p.switchAccount || failure === "access");
  }
  // Coming back with the browser's Back button shows this page as it was left.
  window.addEventListener("pageshow", (e) => e.persisted && setBusy(false));
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (config.value()?.method === "redirect") return leave();
    if (!passwordForm()) return;
    setBusy(true);
    setError("");
    try {
      await api.login(username(), password());
      p.onSuccess();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not sign in");
    } finally {
      setBusy(false);
    }
  }
  return (
    <main id="sign-in" {...stylex.attrs(styles.login)}>
      <form {...stylex.attrs(common.panel, styles.card)} onSubmit={submit}>
        <div class="wordmark">
          <Icon name="brand" />
          Baddiecore
        </div>
        <h1 {...stylex.attrs(styles.heading)}>Welcome back.</h1>
        <p {...stylex.attrs(common.muted)}>Sign in to shape your site.</p>
        <Show when={singleSignOn() && !asked()}>
          {error() && <ErrorAlert message={error()} screen="Sign in" />}
          <button
            type="button"
            {...stylex.attrs(common.button, common.primary, styles.full)}
            disabled={busy()}
            onClick={leave}
          >
            {busy() ? "Opening sign-in…" : singleSignOn()}
          </button>
          <button
            type="button"
            {...stylex.attrs(styles.other)}
            onClick={() => {
              setError("");
              setAsked(true);
            }}
          >
            Use a password
          </button>
        </Show>
        <Show when={passwordForm()}>
          <label {...stylex.attrs(common.label)}>
            Username
            <input
              {...stylex.attrs(common.control)}
              autofocus
              autocomplete="username"
              required
              value={username()}
              onInput={(e) => setUsername(e.currentTarget.value)}
            />
          </label>
          <label {...stylex.attrs(common.label)}>
            Password
            <input
              {...stylex.attrs(common.control)}
              type="password"
              autocomplete="current-password"
              required
              value={password()}
              onInput={(e) => setPassword(e.currentTarget.value)}
            />
          </label>
        </Show>
        <Show when={config.error()}>
          <p {...stylex.attrs(common.error)} role="alert">
            Could not load sign-in options.
          </p>
          <button
            {...stylex.attrs(common.button)}
            type="button"
            onClick={() => void config.refetch()}
          >
            Retry
          </button>
        </Show>
        <Show when={!singleSignOn() || asked()}>
          {error() && <ErrorAlert message={error()} screen="Sign in" />}
          <button
            {...stylex.attrs(common.button, common.primary, styles.full)}
            disabled={busy() || config.loading() || !config.value()}
          >
            {config.loading()
              ? "Loading sign-in…"
              : config.error()
                ? "Sign-in unavailable"
                : busy()
                  ? "Signing in…"
                  : config.value()?.method === "redirect"
                    ? config.value()?.label || "Sign in"
                    : "Enter workspace"}
          </button>
        </Show>
        <Show when={singleSignOn() && asked()}>
          <button
            type="button"
            {...stylex.attrs(styles.other)}
            onClick={() => {
              setError("");
              setAsked(false);
            }}
          >
            {singleSignOn()} instead
          </button>
        </Show>
      </form>
    </main>
  );
}
