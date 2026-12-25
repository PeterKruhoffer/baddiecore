import { For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { isUnset } from "../lib/fields";
import { Value, type Resolved } from "../components/Renderer";
import type { Field, Fields } from "../types";

const styles = stylex.create({
  list: { margin: 0, display: "grid", gap: 14 },
  label: { fontSize: 12, fontWeight: 600, color: "var(--muted)", marginBottom: 3 },
  value: { margin: 0, lineHeight: 1.55, overflowWrap: "anywhere", whiteSpace: "pre-line" },
  unset: { fontSize: 12, color: "var(--muted)", margin: "14px 0 0" },
});

/** A label above its value, in a FieldList or another `<dl>`. */
export function Labelled(p: { label: string; children: JSX.Element }) {
  return (
    <div>
      <dt {...stylex.attrs(styles.label)}>{p.label}</dt>
      <dd {...stylex.attrs(styles.value)}>{p.children}</dd>
    </div>
  );
}

/** Fields as people read them, for the admin's own panels. Unset ones are named at the end. */
export function FieldList(
  p: Resolved & { fields: Field[]; values: Fields; children?: JSX.Element },
) {
  const unset = () => p.fields.filter((field) => isUnset(field, p.values[field.name]));
  return (
    <>
      <dl {...stylex.attrs(styles.list)}>
        {p.children}
        <For each={p.fields.filter((field) => !isUnset(field, p.values[field.name]))}>
          {(field) => (
            <Labelled label={field.label}>
              <Value
                field={field}
                value={p.values[field.name]}
                media={p.media}
                links={p.links}
                items={p.items}
              />
            </Labelled>
          )}
        </For>
      </dl>
      <Show when={unset().length}>
        <p {...stylex.attrs(styles.unset)}>
          Not set:{" "}
          {unset()
            .map((field) => field.label)
            .join(", ")}
        </p>
      </Show>
    </>
  );
}
