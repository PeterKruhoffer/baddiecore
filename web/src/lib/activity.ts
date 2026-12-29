import { createMemo, createSignal } from "solid-js";
import type { Activity, Opened, Person } from "../types";
import { api } from "./api";

/** How often to ask. The server counts a tab as gone when it is silent for two minutes. */
const EVERY = 15_000;

const same = (a: Opened | undefined, b: Opened | undefined) =>
  a?.kind === b?.kind && a?.id === b?.id;

/**
 * Tells the server what this tab has open, and hears who else has what open, whether the draft
 * here was saved since, and whether anyone submitted, decided on or published something. That
 * last calls `onNews`, which is tried again at the next round when it fails.
 */
export function createActivity(first: Opened | undefined, onNews: () => Promise<void>) {
  // Not crypto.randomUUID, which is missing where the admin is opened over plain HTTP.
  const tab = Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
  type Answer = Pick<Activity, "open" | "draft"> & { about?: Opened };
  const [answer, setAnswer] = createSignal<Answer>({ open: [], draft: null });
  let open = first;
  let started = false;
  let asking = false;
  let last: string | undefined;
  let seen: string | undefined;
  async function ask() {
    if (!started || asking) return;
    asking = true;
    let about: Opened | undefined;
    do {
      about = open;
      const now = await api.activity(tab, about);
      if (!now) continue;
      const { page_history, item_history, open: elsewhere, draft } = now;
      // Most answers say nothing new, and then nothing on the screen has to be worked out again.
      const text = JSON.stringify([about, elsewhere, draft]);
      if (text !== last) setAnswer({ about, open: elsewhere, draft });
      last = text;
      const history = `${page_history}/${item_history}`;
      const told =
        seen === undefined ||
        history === seen ||
        (await onNews().then(
          () => true,
          () => false,
        ));
      if (told) seen = history;
      // Someone who opened another page meanwhile should not wait for the next round.
    } while (!same(about, open));
    asking = false;
  }
  /** Says that this tab shows nothing any more. The next round takes that back. */
  const leave = () => api.activity(tab, undefined);
  /** Asks from now on, until the function it returns is called. */
  function start() {
    const returned = () => {
      if (document.visibilityState === "visible") void ask();
    };
    const closed = () => void leave();
    // A tab that the browser kept for its Back button comes back without loading again.
    const restored = (event: PageTransitionEvent) => {
      if (event.persisted) void ask();
    };
    started = true;
    void ask();
    const timer = setInterval(() => void ask(), EVERY);
    document.addEventListener("visibilitychange", returned);
    window.addEventListener("pagehide", closed);
    window.addEventListener("pageshow", restored);
    return () => {
      started = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", returned);
      window.removeEventListener("pagehide", closed);
      window.removeEventListener("pageshow", restored);
    };
  }
  const people = createMemo(() => {
    const found = new Map<string, Person[]>();
    for (const { kind, id, by } of answer().open) {
      const key = `${kind}/${id}`;
      found.set(key, [...(found.get(key) ?? []), by]);
    }
    return found;
  });
  return {
    /** Who has a page or shared item open in another tab, also this member. */
    people: ({ kind, id }: Opened) => people().get(`${kind}/${id}`) ?? [],
    /** The stored draft of what this tab has open, as of the last answer. */
    draft: (opened: Opened) => (same(answer().about, opened) ? answer().draft : null),
    show(next: Opened | undefined) {
      if (same(open, next)) return;
      open = next;
      void ask();
    },
    ask,
    leave,
    start,
  };
}
