import { For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Component, ComponentType } from "../types";
import { common } from "../common.stylex";
import { placeholders } from "../lib/fields";

/** Names the text that a new component starts with and nobody has replaced. */
export function PlaceholderNotice(p: { components: Component[]; componentTypes: ComponentType[] }) {
  const left = () => placeholders(p.components, p.componentTypes);
  return (
    <Show when={left().length}>
      <div {...stylex.attrs(common.notice, common.warning)} role="status">
        <strong>Placeholder text is still on the page</strong>
        <For each={left()} keyed={false}>
          {(found) => (
            <p>
              “{found().text}” in {found().component}
            </p>
          )}
        </For>
      </div>
    </Show>
  );
}
