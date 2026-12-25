import { For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";

const styles = stylex.create({
  list: {
    listStyleType: "none",
    margin: 0,
    padding: 0,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--field-line)",
    borderRadius: "var(--radius)",
    backgroundColor: "var(--field)",
  },
  row: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "6px 12px",
    padding: "8px 10px",
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  name: { minWidth: 0, overflowWrap: "anywhere", fontSize: 13 },
  detail: { display: "block", fontWeight: 400, fontSize: 12, color: "var(--muted)" },
  notLive: { color: "var(--warn-ink)" },
  actions: { display: "flex", flexWrap: "wrap", gap: 6 },
});

/** The pages or shared items that a field holds, in order, with buttons to move and remove them. */
export function ChosenList(p: {
  ids: string[];
  describe: (id: string) => { name: string; detail?: string; live: boolean };
  many: boolean;
  /** Adds a button that opens the thing itself. */
  open?: { label: string; onOpen: (id: string) => void };
  onChange: (ids: string[]) => void;
}) {
  function move(index: number, delta: number) {
    const next = [...p.ids];
    [next[index], next[index + delta]] = [next[index + delta], next[index]];
    p.onChange(next);
  }
  return (
    <Show
      when={p.ids.length}
      fallback={<span {...stylex.attrs(common.muted)}>Nothing chosen</span>}
    >
      <ul {...stylex.attrs(styles.list)}>
        <For each={p.ids}>
          {(id, index) => {
            const name = () => p.describe(id).name;
            return (
              <li {...stylex.attrs(styles.row)}>
                <span {...stylex.attrs(styles.name)}>
                  {name()}
                  <span {...stylex.attrs(styles.detail)}>{p.describe(id).detail}</span>
                  <Show when={!p.describe(id).live}>
                    <span {...stylex.attrs(styles.detail, styles.notLive)}>
                      Not live. Readers don't see it until it is published.
                    </span>
                  </Show>
                </span>
                <span {...stylex.attrs(styles.actions)}>
                  <Show when={p.many}>
                    <button
                      {...stylex.attrs(common.button)}
                      type="button"
                      disabled={index() === 0}
                      aria-label={`Move ${name()} up`}
                      onClick={() => move(index(), -1)}
                    >
                      ↑
                    </button>
                    <button
                      {...stylex.attrs(common.button)}
                      type="button"
                      disabled={index() === p.ids.length - 1}
                      aria-label={`Move ${name()} down`}
                      onClick={() => move(index(), 1)}
                    >
                      ↓
                    </button>
                  </Show>
                  <Show when={p.open}>
                    {(open) => (
                      <button
                        {...stylex.attrs(common.button)}
                        type="button"
                        aria-label={`Edit ${name()}`}
                        onClick={() => open().onOpen(id)}
                      >
                        {open().label}
                      </button>
                    )}
                  </Show>
                  <button
                    {...stylex.attrs(common.button, common.danger)}
                    type="button"
                    aria-label={`Remove ${name()}`}
                    onClick={() => p.onChange(p.ids.filter((other) => other !== id))}
                  >
                    Remove
                  </button>
                </span>
              </li>
            );
          }}
        </For>
      </ul>
    </Show>
  );
}
