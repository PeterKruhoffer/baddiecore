import { createEffect, For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { ComponentChange, FieldChange, Names } from "../lib/changes";
import { excerpt } from "../lib/changes";
import { isUnset } from "../lib/fields";
import { Value } from "../components/Renderer";
import { Labelled } from "./FieldList";

const styles = stylex.create({
  list: { listStyle: "none", margin: 0, padding: 0, display: "grid", gap: 8 },
  entry: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderLeftWidth: 4,
    padding: "10px 12px",
    minWidth: 0,
  },
  current: { borderLeftColor: "var(--cut)", backgroundColor: "var(--surface)" },
  head: {
    display: "flex",
    alignItems: "baseline",
    gap: 8,
    width: "100%",
    padding: 0,
    font: "inherit",
    color: "inherit",
    textAlign: "left",
    borderWidth: 0,
    backgroundColor: "transparent",
    cursor: "pointer",
  },
  plain: { cursor: "default" },
  name: { flex: 1, fontWeight: 650, minWidth: 0, overflowWrap: "anywhere" },
  kind: { fontSize: 12, color: "var(--muted)", whiteSpace: "nowrap" },
  fields: { margin: "10px 0 0", display: "grid", gap: 10, fontSize: 13 },
  text: { whiteSpace: "pre-line" },
  added: {
    color: "var(--ink)",
    backgroundColor: "var(--rail-on)",
    textDecoration: "none",
    boxShadow: "0 0 0 1px var(--rail-on)",
  },
  removed: { color: "var(--muted)", textDecoration: "line-through", marginRight: 3 },
  images: { display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" },
  before: { opacity: 0.5 },
  note: { color: "var(--muted)" },
});

/** One thing that changed: the page's own fields together, or a component. */
export interface ChangeEntry {
  name: string;
  kind: ComponentChange["kind"];
  moved?: boolean;
  fields: FieldChange[];
  /** The component to show on the page; the page's own fields have none. */
  component?: string;
}
const kinds = { added: "Added", removed: "Removed", changed: "Changed", moved: "Moved" } as const;

/** What a submission changes, one entry after another, with the words that differ. */
export function ChangeList(p: {
  entries: ChangeEntry[];
  /** The entry that the reviewer is at. */
  current?: number;
  names: Names;
  onShow: (index: number) => void;
}) {
  return (
    <ol {...stylex.attrs(styles.list)}>
      <For each={p.entries}>
        {(entry, index) => (
          <Entry
            entry={entry}
            current={p.current === index()}
            names={p.names}
            onShow={() => p.onShow(index())}
          />
        )}
      </For>
    </ol>
  );
}

function Entry(p: { entry: ChangeEntry; current: boolean; names: Names; onShow: () => void }) {
  let element: HTMLLIElement | undefined;
  createEffect(
    () => p.current,
    (current) => {
      if (current) element?.scrollIntoView({ block: "nearest" });
    },
  );
  return (
    <li
      ref={(node) => {
        element = node;
      }}
      {...stylex.attrs(styles.entry, p.current && styles.current)}
      aria-current={p.current ? "true" : undefined}
    >
      <button
        {...stylex.attrs(styles.head, !p.entry.component && styles.plain)}
        title={p.entry.component && "Show it on the page"}
        onClick={() => p.onShow()}
      >
        <span {...stylex.attrs(styles.name)}>{p.entry.name}</span>
        <span {...stylex.attrs(styles.kind)}>
          {kinds[p.entry.kind]}
          {p.entry.moved && p.entry.kind !== "moved" ? " and moved" : ""}
        </span>
      </button>
      <Show when={p.entry.fields.length}>
        <dl {...stylex.attrs(styles.fields)}>
          <For each={p.entry.fields}>
            {(change) => (
              <Labelled label={change.field.label}>
                <Difference change={change} names={p.names} />
              </Labelled>
            )}
          </For>
        </dl>
      </Show>
    </li>
  );
}

function Difference(p: { change: FieldChange; names: Names }) {
  const image = (value: FieldChange["before"]) => (
    <Value field={p.change.field} value={value} media={p.names.media} fallback="No picture" />
  );
  return (
    <>
      <Show when={p.change.field.kind === "media"}>
        <div {...stylex.attrs(styles.images)}>
          <Show when={!isUnset(p.change.field, p.change.before)}>
            <del {...stylex.attrs(styles.before)} aria-label="Before">
              {image(p.change.before)}
            </del>
            →
          </Show>
          <ins {...stylex.attrs(styles.added)} aria-label="Now">
            {image(p.change.after)}
          </ins>
        </div>
      </Show>
      <span {...stylex.attrs(styles.text)}>
        <For each={excerpt(p.change.parts)}>
          {(part) =>
            part.kind === "added" ? (
              <ins {...stylex.attrs(styles.added)}>{part.text}</ins>
            ) : part.kind === "removed" ? (
              <del {...stylex.attrs(styles.removed)}>{part.text}</del>
            ) : (
              part.text
            )
          }
        </For>
      </span>
      <Show when={p.change.note}>
        <span {...stylex.attrs(styles.note)}> {p.change.note}</span>
      </Show>
    </>
  );
}
