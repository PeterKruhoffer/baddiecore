import { createEffect, createSignal } from "solid-js";

export const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : "Request failed";

/** Runs one action at a time. `error` says why the last one failed, until the next one starts. */
export function createAction(initialError = "") {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal(initialError);
  /** Returns whether the action ran and succeeded. */
  async function run(action: () => Promise<unknown>) {
    if (busy()) return false;
    setBusy(true);
    setError("");
    try {
      await action();
      return true;
    } catch (e) {
      setError(errorMessage(e));
      return false;
    } finally {
      setBusy(false);
    }
  }
  return { busy, setBusy, error, setError, run };
}

/**
 * Loads when the screen opens, and again whenever `when` changes, which skips a load by returning
 * a falsy value. The last value stays while the next one loads.
 */
export function createRequest<T>(load: () => Promise<T>, when: () => unknown = () => true) {
  const [value, setValue] = createSignal<T>();
  const [error, setError] = createSignal<unknown>();
  const [loading, setLoading] = createSignal(true);
  async function refetch() {
    setLoading(true);
    setError(undefined);
    try {
      const result = await load();
      setValue(() => result);
    } catch (e) {
      setError(e);
    } finally {
      setLoading(false);
    }
  }
  /** Changes the loaded value in place, when a full reload would tell nothing new. */
  const update = (change: (value: T) => T) =>
    setValue((current) => (current === undefined ? current : change(current)));
  createEffect(when, (ready) => {
    if (ready) void refetch();
  });
  return { value, error, setError, loading, refetch, update };
}
