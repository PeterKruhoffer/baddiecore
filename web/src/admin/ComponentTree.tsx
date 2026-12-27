import { createMemo, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type { ComponentType, MemberGroup } from "../types";
import { common } from "../common.stylex";
import { componentsIn, countIn, hasVersions, neverShown, without } from "../lib/components";
import { shownToLabel } from "../lib/fields";
import type { ComponentEdits } from "./componentEdits";
import type { PageDraft } from "./pageDraft";

const styles = stylex.create({
  region: {
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    padding: "15px 0",
  },
  between: { display: "flex", justifyContent: "space-between" },
  small: { color: "var(--muted)" },
  componentRow: { display: "flex", backgroundColor: "var(--surface)", gap: 4 },
  componentMain: {
    flex: 1,
    textAlign: "left",
    backgroundColor: "color-mix(in srgb, var(--level) 9%, var(--paper))",
  },
  component: {
    margin: "10px 0",
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderLeftWidth: 4,
    borderLeftColor: "var(--level)",
    borderRadius: "var(--radius)",
    overflow: "hidden",
  },
  selectedComponent: { borderColor: "var(--accent)" },
  fields: { padding: "4px 16px 14px" },
  inside: { padding: "0 8px 0 14px" },
  componentStatus: { display: "flex", alignItems: "center", gap: 6, padding: "6px 8px" },
  shownTo: { marginLeft: 10, fontWeight: 400, color: "var(--muted)" },
});

/** The regions of the page as a form: their components, those inside them, and tools for each. */
export function ComponentTree(p: {
  edit: PageDraft;
  components: ComponentEdits;
  componentTypes: ComponentType[];
  memberGroups: MemberGroup[];
  /** The component whose fields are open. */
  selected?: string;
  busy: boolean;
  /** The inputs for one component. */
  fields: (id: string) => JSX.Element;
  onSelect: (id?: string) => void;
  /** Asks what to add to the region with a key. */
  onAdd: (place: string) => void;
  /** Takes one component off the live page. */
  onUnpublish: (id: string) => void;
}) {
  let dragged: string | undefined;
  /** The components that publishing would include. */
  const shown = createMemo(
    () => new Set(without(p.edit.draft().components, (b) => b.hidden === true).map((b) => b.id)),
  );
  /** The regions of the page, or of one component, with their components and tools. */
  const structure = (parent?: string): JSX.Element => (
    // Rows follow keys, since every edit makes new places.
    <For
      each={p.components
        .places()
        .filter((place) => place.parent === parent)
        .map(({ key }) => key)}
    >
      {(key) => {
        const place = () => p.components.places().find((place) => place.key === key);
        const { region, label, level } = untrack(place)!;
        const inPlace = () => componentsIn(p.edit.draft().components, region.name, parent);
        return (
          <div
            {...stylex.attrs(styles.region)}
            role="group"
            aria-label={label}
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => {
              e.stopPropagation();
              if (dragged) p.components.drop(dragged, { region: key });
            }}
          >
            <div {...stylex.attrs(styles.between)}>
              <strong>{region.name}</strong>
              <small {...stylex.attrs(styles.small)}>
                {countIn(p.edit.draft().components, region.name, parent)}/{region.max_components}
              </small>
            </div>
            <For each={inPlace().map((b) => b.id)}>
              {(id) => {
                const component = () => p.edit.draft().components.find((b) => b.id === id)!;
                const def = untrack(() =>
                  p.componentTypes.find((c) => c.id === component().type_id)!,
                );
                return (
                  <div
                    {...stylex.attrs(
                      styles.component,
                      p.selected === id && styles.selectedComponent,
                    )}
                    style={{ "--level": `var(--level-${level})` }}
                    data-component-id={id}
                  >
                    <div {...stylex.attrs(styles.componentRow)}>
                      <button
                        {...stylex.attrs(
                          common.button,
                          styles.componentMain,
                          p.selected === id && common.selected,
                        )}
                        draggable="true"
                        onDragStart={() => (dragged = id)}
                        onDragOver={(e) => e.preventDefault()}
                        onDrop={(e) => {
                          e.stopPropagation();
                          if (!dragged) return;
                          const ids = inPlace().map((b) => b.id);
                          const from = ids.indexOf(dragged);
                          p.components.drop(dragged, {
                            target: id,
                            after: from >= 0 && from < ids.indexOf(id),
                          });
                        }}
                        aria-expanded={p.selected === id ? "true" : "false"}
                        onClick={() => p.onSelect(p.selected === id ? undefined : id)}
                      >
                        <span>⠿</span>
                        {def?.name}
                        <Show
                          when={
                            component().shown_to ||
                            hasVersions(component(), p.edit.draft().components)
                          }
                        >
                          <small {...stylex.attrs(styles.shownTo)}>
                            {shownToLabel(
                              component().shown_to,
                              p.memberGroups,
                              hasVersions(component(), p.edit.draft().components),
                            )}
                            {neverShown(component(), p.edit.draft().components) &&
                              " · nobody gets it"}
                          </small>
                        </Show>
                      </button>
                      <button
                        {...stylex.attrs(common.button)}
                        type="button"
                        onClick={() => p.components.move(id, -1)}
                        aria-label={`Move ${def?.name} up`}
                      >
                        ↑
                      </button>
                      <button
                        {...stylex.attrs(common.button)}
                        type="button"
                        onClick={() => p.components.move(id, 1)}
                        aria-label={`Move ${def?.name} down`}
                      >
                        ↓
                      </button>
                    </div>
                    <Show when={component().hidden}>
                      <div {...stylex.attrs(styles.componentStatus)}>
                        <span {...stylex.attrs(common.badge)}>Hidden</span>
                        <button
                          {...stylex.attrs(common.button)}
                          type="button"
                          disabled={p.busy}
                          aria-label={`Show ${def?.name} on live site`}
                          onClick={() => p.components.change(id, { hidden: false })}
                        >
                          Show on live site
                        </button>
                      </div>
                    </Show>
                    <Show when={shown().has(id) && p.edit.draft().published_revision != null}>
                      <div {...stylex.attrs(styles.componentStatus)}>
                        <button
                          {...stylex.attrs(common.button)}
                          type="button"
                          disabled={p.busy || p.edit.dirty()}
                          title={p.edit.dirty() ? "Save the draft first" : undefined}
                          aria-label={`Unpublish ${def?.name}`}
                          onClick={() => p.onUnpublish(id)}
                        >
                          Unpublish component
                        </button>
                      </div>
                    </Show>
                    <Show when={p.selected === id}>
                      <div {...stylex.attrs(styles.fields)}>
                        {p.fields(id)}
                        <button
                          {...stylex.attrs(common.button, common.danger)}
                          onClick={() => p.components.remove(id)}
                        >
                          Remove component
                          {p.edit.draft().components.some((b) => b.parent === id)
                            ? " and what is inside"
                            : ""}
                        </button>
                      </div>
                    </Show>
                    <Show when={p.components.places().some((place) => place.parent === id)}>
                      <div {...stylex.attrs(styles.inside)}>{structure(id)}</div>
                    </Show>
                  </div>
                );
              }}
            </For>
            <button
              {...stylex.attrs(common.button)}
              type="button"
              aria-label={`Add component to ${label}`}
              onClick={() => p.onAdd(key)}
            >
              + Add component
            </button>
          </div>
        );
      }}
    </For>
  );
  return structure();
}
