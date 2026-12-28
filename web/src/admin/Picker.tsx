import {
  createMemo,
  createSignal,
  createUniqueId,
  flush,
  For,
  onSettled,
  Show,
  untrack,
} from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { hasWords, searchWords } from "../lib/search";

/** One thing to pick. */
export interface Choice {
  id: string;
  title: string;
  /** What tells it from others of the same title, such as its path. Searched too. */
  detail: string;
  /** Shown at the end of the row, such as a date. */
  note?: string;
  /** Why readers do not see it, when they do not. */
  warning?: string;
  /** The ID of one of the picker's `kinds`. */
  kind?: string;
  /** A heading above the first of several choices in a row that share it. */
  group?: string;
}

type Props = {
  title: string;
  /** In the order to show them. */
  choices: Choice[];
  /** What the choices can be narrowed to, such as templates. One kind shows no menu. */
  kinds?: { id: string; name: string }[];
  /** What a kind is called, such as "Template". */
  kindLabel?: string;
  searchLabel: string;
  /** Shown when there is nothing to choose, before any search. */
  empty: string;
  /** Rows that make what was searched for. They come last. */
  create?: (query: string) => Choice[];
  /** The current choice when picking one. */
  value?: string;
  /** Given, the picker takes several, starts with these and keeps their order. */
  chosen?: string[];
  /** Names a chosen ID that is not among the choices. */
  nameOf?: (id: string) => string;
  /** What one choice and several are called, such as "page" and "pages". */
  nouns?: [one: string, several: string];
  onChoose: (ids: string[]) => void;
  onClose: () => void;
};

// Drawing thousands of rows takes seconds, so the list grows as it is scrolled.
const ROWS = 60;

const styles = stylex.create({
  dialog: { width: "min(680px, calc(100vw - 32px))", padding: 0, overflow: "hidden" },
  wide: { width: "min(1020px, calc(100vw - 32px))" },
  // Closed dialogs must keep the browser's display: none, so the frame is an element inside.
  frame: {
    display: "flex",
    flexDirection: "column",
    // A field's label, which is bold, may hold the dialog.
    fontWeight: 400,
    height: "min(720px, calc(100vh - 34px))",
  },
  head: { padding: "20px 22px 14px" },
  heading: { fontSize: 20, marginBottom: 12, overflowWrap: "anywhere" },
  tools: { display: "flex", flexWrap: "wrap", gap: 8 },
  search: { flex: "1 1 240px", width: "auto", fontSize: 15 },
  kinds: { flex: "0 1 200px", width: "auto" },
  body: {
    display: "grid",
    flex: 1,
    minHeight: 0,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  split: {
    gridTemplateColumns: {
      default: "minmax(0, 3fr) minmax(0, 2fr)",
      "@media (max-width: 720px)": "minmax(0, 1fr)",
    },
    gridTemplateRows: {
      default: "minmax(0, 1fr)",
      "@media (max-width: 720px)": "minmax(0, 3fr) minmax(0, 2fr)",
    },
  },
  list: { overflowY: "auto", minHeight: 0 },
  group: {
    margin: 0,
    padding: "14px 22px 6px",
    fontSize: 12,
    fontWeight: 600,
    color: "var(--muted)",
  },
  option: {
    display: "flex",
    alignItems: "baseline",
    gap: 12,
    padding: "9px 22px",
    cursor: "pointer",
    scrollMarginBlock: 8,
    backgroundColor: { default: "transparent", ":hover": "var(--row-hover)" },
  },
  active: {
    backgroundColor: { default: "var(--rail-on)", ":hover": "var(--rail-on)" },
    boxShadow: "inset 4px 0 0 var(--cut)",
  },
  position: {
    flex: "0 0 22px",
    alignSelf: "center",
    height: 22,
    lineHeight: "20px",
    textAlign: "center",
    fontSize: 12,
    fontWeight: 700,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--field-line)",
  },
  picked: {
    backgroundColor: "var(--fill)",
    borderColor: "var(--fill)",
    color: "var(--on-fill)",
  },
  text: { flex: 1, minWidth: 0, overflowWrap: "anywhere" },
  title: { display: "block", fontSize: 14, fontWeight: 600 },
  detail: { display: "block", fontSize: 12, color: "var(--muted)" },
  note: { flexShrink: 0, fontSize: 12, color: "var(--muted)", fontVariantNumeric: "tabular-nums" },
  warning: { color: "var(--warn-ink)", fontWeight: 600 },
  nothing: { margin: 0, padding: "18px 22px" },
  chosen: {
    overflowY: "auto",
    minHeight: 0,
    backgroundColor: "var(--surface)",
    borderLeftWidth: { default: 1, "@media (max-width: 720px)": 0 },
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
    borderTopWidth: { default: 0, "@media (max-width: 720px)": 1 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    padding: { default: "12px 16px", "@media (max-width: 720px)": "12px 22px" },
  },
  chosenHeading: { fontSize: 13, fontWeight: 600, margin: "0 0 8px" },
  ordered: { listStyleType: "none", margin: 0, padding: 0 },
  chosenRow: {
    display: "flex",
    alignItems: "center",
    gap: 6,
    padding: "7px 0",
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  chosenName: { flex: 1, minWidth: 0, fontSize: 13, overflowWrap: "anywhere" },
  small: { padding: "4px 8px", opacity: { default: 1, ":is([aria-disabled=true])": 0.4 } },
  foot: {
    display: "flex",
    alignItems: "center",
    flexWrap: "wrap",
    gap: 8,
    padding: "12px 22px",
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  hint: { flex: "1 1 80px", fontSize: 12, color: "var(--muted)" },
  // Phones have no such keys.
  keys: { display: { default: "inline", "@media (max-width: 720px)": "none" } },
});

/**
 * A dialog that searches a long list and picks from it, by keyboard or pointer. PagePicker,
 * ItemPicker and the page editor's list of components are built on it.
 */
export function Picker(p: Props & { open: boolean }) {
  let dialog!: HTMLDialogElement;
  const heading = createUniqueId();
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog, styles.dialog, p.chosen && styles.wide)}
      aria-labelledby={heading}
      onClose={() => p.onClose()}
    >
      <Show when={p.open}>
        <Choosing
          {...p}
          heading={heading}
          show={() => dialog.showModal()}
          close={() => dialog.close()}
        />
      </Show>
    </dialog>
  );
}

function Choosing(p: Props & { heading: string; show: () => void; close: () => void }) {
  let input!: HTMLInputElement;
  let list!: HTMLDivElement;
  const id = createUniqueId();
  const [query, setQuery] = createSignal("");
  const [kind, setKind] = createSignal("");
  const [limit, setLimit] = createSignal(ROWS);
  const many = untrack(() => p.chosen !== undefined);
  const [chosen, setChosen] = createSignal(untrack(() => p.chosen ?? []));
  /** Those with the words in their title come before those with some only in the detail. */
  const found = createMemo(() => {
    const words = searchWords(query());
    const found = p.choices.filter(
      (choice) =>
        (!kind() || choice.kind === kind()) && hasWords(`${choice.title} ${choice.detail}`, words),
    );
    if (!words.length || found.some((choice) => choice.group)) return found;
    const titled = new Set(found.filter((choice) => hasWords(choice.title, words)));
    return [...titled, ...found.filter((choice) => !titled.has(choice))];
  });
  const matches = createMemo(() => [
    ...found(),
    ...((query().trim() && p.create?.(query())) || []),
  ]);
  const [active, setActive] = createSignal(
    untrack(() =>
      Math.max(
        0,
        p.choices.findIndex((choice) => choice.id === p.value),
      ),
    ),
  );
  const shown = createMemo(() => matches().slice(0, Math.max(limit(), active() + 1)));
  const optionId = (index: number) => `${id}-${index}`;
  const reveal = (index: number) =>
    document.getElementById(optionId(index))?.scrollIntoView({ block: "nearest" });
  onSettled(() => {
    p.show();
    reveal(active());
  });
  function goTo(index: number) {
    setActive(index);
    flush();
    reveal(index);
  }
  function restart() {
    setActive(0);
    setLimit(ROWS);
    list.scrollTop = 0;
  }
  function pick(choice: Choice | undefined) {
    if (!choice) return;
    if (many)
      return setChosen(
        chosen().includes(choice.id)
          ? chosen().filter((other) => other !== choice.id)
          : [...chosen(), choice.id],
      );
    p.onChoose([choice.id]);
    p.close();
  }
  function finish() {
    p.onChoose(chosen());
    p.close();
  }
  function move(choice: string | undefined, by: number) {
    const from = choice === undefined ? -1 : chosen().indexOf(choice);
    if (from < 0 || !chosen()[from + by]) return;
    const next = [...chosen()];
    [next[from], next[from + by]] = [next[from + by], next[from]];
    setChosen(next);
  }
  function onKeyDown(e: KeyboardEvent) {
    // An input method, such as one for Japanese, uses these keys itself while composing.
    if (e.isComposing) return;
    const last = matches().length - 1;
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[e.key];
    if (step !== undefined) {
      e.preventDefault();
      if (e.altKey) return move(matches()[active()]?.id, Math.sign(step));
      return goTo(Math.max(0, Math.min(last, active() + step)));
    }
    if (e.key !== "Enter") return;
    // The field may sit inside a form, which Enter would submit.
    e.preventDefault();
    if (many && (e.ctrlKey || e.metaKey)) return finish();
    pick(matches()[active()]);
    // So that typing starts the search for the next one.
    if (many) input.select();
  }
  const named = (id: string) =>
    p.choices.find((choice) => choice.id === id)?.title ?? p.nameOf?.(id) ?? id;
  return (
    <div {...stylex.attrs(styles.frame)}>
      <div {...stylex.attrs(styles.head)}>
        <h2 id={p.heading} {...stylex.attrs(common.heading, styles.heading)}>
          {p.title}
        </h2>
        <div {...stylex.attrs(styles.tools)}>
          <input
            ref={(element) => {
              input = element;
            }}
            {...stylex.attrs(common.control, styles.search)}
            type="search"
            role="combobox"
            autofocus
            autocomplete="off"
            spellcheck={false}
            aria-label={p.searchLabel}
            placeholder={p.searchLabel}
            aria-expanded="true"
            aria-controls={`${id}-list`}
            aria-activedescendant={matches().length ? optionId(active()) : undefined}
            onInput={(e) => {
              setQuery(e.currentTarget.value);
              restart();
            }}
            onKeyDown={onKeyDown}
          />
          <Show when={(p.kinds?.length ?? 0) > 1}>
            <select
              {...stylex.attrs(common.control, styles.kinds)}
              aria-label={p.kindLabel}
              onChange={(e) => {
                setKind(e.currentTarget.value);
                restart();
                input.focus();
              }}
            >
              <option value="">Every {p.kindLabel?.toLowerCase()}</option>
              <For each={p.kinds}>{(kind) => <option value={kind.id}>{kind.name}</option>}</For>
            </select>
          </Show>
        </div>
      </div>
      <div {...stylex.attrs(styles.body, many && styles.split)}>
        <div
          ref={(element) => {
            list = element;
          }}
          {...stylex.attrs(styles.list)}
          id={`${id}-list`}
          role="listbox"
          aria-label={p.title}
          aria-multiselectable={many ? "true" : undefined}
          onScroll={() => {
            if (
              list.scrollTop + list.clientHeight * 2 > list.scrollHeight &&
              limit() < matches().length
            )
              setLimit(limit() + ROWS);
          }}
        >
          <For
            each={shown()}
            fallback={
              <p {...stylex.attrs(common.muted, styles.nothing)}>
                {p.choices.length ? "Nothing matches. Try fewer words." : p.empty}
              </p>
            }
          >
            {(choice, index) => {
              const position = () => chosen().indexOf(choice.id) + 1;
              const picked = () => position() > 0;
              return (
                <>
                  <Show when={choice.group && choice.group !== shown()[index() - 1]?.group}>
                    <p {...stylex.attrs(styles.group)} role="presentation">
                      {choice.group}
                    </p>
                  </Show>
                  <div
                    {...stylex.attrs(styles.option, active() === index() && styles.active)}
                    id={optionId(index())}
                    role="option"
                    aria-selected={(many ? picked() : choice.id === p.value) ? "true" : "false"}
                    // Keeps the caret in the search field, so typing and arrows go on working.
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => {
                      goTo(index());
                      pick(choice);
                    }}
                  >
                    <Show when={many}>
                      <span
                        {...stylex.attrs(styles.position, picked() && styles.picked)}
                        aria-hidden="true"
                      >
                        {position() || ""}
                      </span>
                    </Show>
                    <span {...stylex.attrs(styles.text)}>
                      <span {...stylex.attrs(styles.title)}>{choice.title}</span>
                      <span {...stylex.attrs(styles.detail)}>{choice.detail}</span>
                    </span>
                    <Show when={choice.warning}>
                      <span {...stylex.attrs(styles.note, styles.warning)}>{choice.warning}</span>
                    </Show>
                    <Show when={choice.note}>
                      <span {...stylex.attrs(styles.note)}>{choice.note}</span>
                    </Show>
                  </div>
                </>
              );
            }}
          </For>
        </div>
        <Show when={many}>
          <section {...stylex.attrs(styles.chosen)} aria-label="Chosen">
            <h3 {...stylex.attrs(styles.chosenHeading)}>Chosen, in this order</h3>
            <Show when={!chosen().length}>
              <p {...stylex.attrs(common.muted)}>Nothing yet.</p>
            </Show>
            <ol {...stylex.attrs(styles.ordered)}>
              <For each={chosen()}>
                {(id, index) => (
                  <li {...stylex.attrs(styles.chosenRow)}>
                    <span {...stylex.attrs(styles.chosenName)}>
                      {index() + 1}. {named(id)}
                    </span>
                    {/* Not disabled at the ends, which would drop the focus while moving a row. */}
                    <button
                      {...stylex.attrs(common.button, styles.small)}
                      type="button"
                      aria-disabled={index() === 0 ? "true" : "false"}
                      aria-label={`Move ${named(id)} up`}
                      onClick={() => move(id, -1)}
                    >
                      ↑
                    </button>
                    <button
                      {...stylex.attrs(common.button, styles.small)}
                      type="button"
                      aria-disabled={index() === chosen().length - 1 ? "true" : "false"}
                      aria-label={`Move ${named(id)} down`}
                      onClick={() => move(id, 1)}
                    >
                      ↓
                    </button>
                    <button
                      {...stylex.attrs(common.button, common.danger, styles.small)}
                      type="button"
                      aria-label={`Remove ${named(id)}`}
                      onClick={() => {
                        setChosen(chosen().filter((other) => other !== id));
                        input.focus();
                      }}
                    >
                      ×
                    </button>
                  </li>
                )}
              </For>
            </ol>
          </section>
        </Show>
      </div>
      <div {...stylex.attrs(styles.foot)}>
        <span {...stylex.attrs(styles.hint)}>
          <span role="status">{found().length.toLocaleString()} found</span>
          <span {...stylex.attrs(styles.keys)}>
            {many
              ? " · ↑ ↓ and Enter to choose · Alt+↑ ↓ to reorder · Ctrl+Enter when done"
              : " · ↑ ↓ and Enter to choose"}
          </span>
        </span>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => p.close()}>
          Cancel
        </button>
        <Show when={many}>
          <button {...stylex.attrs(common.button, common.primary)} type="button" onClick={finish}>
            Use {chosen().length || "no"} {p.nouns?.[chosen().length === 1 ? 0 : 1]}
          </button>
        </Show>
      </div>
    </div>
  );
}
