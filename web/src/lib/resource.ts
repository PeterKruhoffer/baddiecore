import { createEffect, createSignal } from "solid-js";
export function createRequest<T>(load: () => Promise<T>) {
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
  createEffect(
    () => true,
    () => void refetch(),
  );
  return { value, error, loading, refetch, update };
}
