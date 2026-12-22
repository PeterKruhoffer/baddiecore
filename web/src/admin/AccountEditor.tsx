import { createSignal, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { common } from "../common.stylex";
import { Agents } from "./Agents";
import { ErrorAlert } from "./ErrorAlert";

const styles = stylex.create({
  form: { maxWidth: 540 },
  status: { color: "var(--live-ink)" },
});

export function AccountEditor(p: { id: string; isAdmin: boolean; passwords: boolean }) {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [done, setDone] = createSignal(false);
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const form = e.currentTarget as HTMLFormElement;
    const data = new FormData(form);
    const password = String(data.get("password"));
    setError("");
    setDone(false);
    if (password !== String(data.get("confirm"))) {
      setError("The new passwords do not match.");
      return;
    }
    setBusy(true);
    try {
      await api.changePassword(String(data.get("current")), password);
      form.reset();
      setDone(true);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not change password");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section {...stylex.attrs(common.screen)}>
      <header>
        <p {...stylex.attrs(common.eyebrow)}>Settings</p>
        <h1>Account</h1>
        <p {...stylex.attrs(common.muted)}>
          Signed in as <strong>{p.id}</strong>.
        </p>
      </header>
      <Show when={p.passwords}>
        <form {...stylex.attrs(common.panel, styles.form)} onSubmit={submit}>
          <h2>Password</h2>
          <p {...stylex.attrs(common.muted)}>
            Changing your password signs you out on other devices and disconnects your agents.
          </p>
          <input type="hidden" name="username" autocomplete="username" value={p.id} />
          <label {...stylex.attrs(common.label)}>
            Current password
            <input
              {...stylex.attrs(common.control)}
              name="current"
              type="password"
              autocomplete="current-password"
              required
            />
          </label>
          <label {...stylex.attrs(common.label)}>
            New password
            <input
              {...stylex.attrs(common.control)}
              name="password"
              type="password"
              autocomplete="new-password"
              minlength={8}
              required
            />
          </label>
          <label {...stylex.attrs(common.label)}>
            Repeat new password
            <input
              {...stylex.attrs(common.control)}
              name="confirm"
              type="password"
              autocomplete="new-password"
              minlength={8}
              required
            />
          </label>
          {error() && <ErrorAlert message={error()} screen="Account: change password" />}
          {done() && (
            <p {...stylex.attrs(styles.status)} role="status">
              Password changed.
            </p>
          )}
          <button {...stylex.attrs(common.button, common.primary)} disabled={busy()}>
            {busy() ? "Changing…" : "Change password"}
          </button>
        </form>
      </Show>
      <Agents id={p.id} isAdmin={p.isAdmin} />
    </section>
  );
}
