import { For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { ComponentRenderer, componentsInTemplateOrder } from "../components/Renderer";
import { draftLinks } from "../lib/fields";
import type { ComponentType, Item, Media, Page, Template } from "../types";

const styles = stylex.create({
  hidden: { display: "none" },
  canvasWrap: {
    overflow: "auto",
    backgroundColor: "var(--surface)",
  },
  canvas: {
    minHeight: "100%",
    margin: "auto",
    backgroundColor: "#fff",
    boxShadow: "0 2px 10px #0f172a0d",
  },
  preview: {
    outlineWidth: 2,
    outlineStyle: "solid",
    cursor: "pointer",
    outlineColor: { default: "transparent", ":hover": "var(--accent)" },
    outlineOffset: -2,
  },
  previewSelected: { outlineColor: "var(--accent)" },
  previewHidden: { opacity: 0.5 },
  hiddenLabel: {
    margin: 0,
    padding: "4px 8px",
    fontSize: 12,
    backgroundColor: "var(--warn-wash)",
    color: "var(--warn-ink)",
  },
});

export function PagePreview(p: {
  page: Page;
  template?: Template;
  pages: Page[];
  componentTypes: ComponentType[];
  media: Media[];
  items: Item[];
  selected?: string;
  onSelect: (id: string) => void;
  visible: boolean;
}) {
  return (
    <main
      aria-label="Live preview"
      {...stylex.attrs(styles.canvasWrap, !p.visible && styles.hidden)}
    >
      <div
        {...stylex.attrs(styles.canvas)}
        data-site=""
        style={{ width: "var(--preview-width)", "container-type": "inline-size" }}
        onClick={(e) => {
          if ((e.target as HTMLElement).closest("a")) e.preventDefault();
        }}
      >
        <For each={componentsInTemplateOrder(p.page.components, p.template?.regions ?? [])}>
          {(component) => {
            const def = untrack(() => p.componentTypes.find((c) => c.id === component.type_id));
            return (
              <Show when={def}>
                {(d) => (
                  <div
                    {...stylex.attrs(
                      styles.preview,
                      p.selected === component.id && styles.previewSelected,
                      component.hidden && styles.previewHidden,
                    )}
                    onClick={() => p.onSelect(component.id)}
                  >
                    <Show when={component.hidden}>
                      <p {...stylex.attrs(styles.hiddenLabel)}>Hidden from the live site</p>
                    </Show>
                    <ComponentRenderer
                      component={component}
                      definition={d()}
                      media={p.media}
                      links={draftLinks(p.pages)}
                      items={p.items}
                    />
                  </div>
                )}
              </Show>
            );
          }}
        </For>
        <Show when={!p.page.components.length}>
          <div>
            <p {...stylex.attrs(common.eyebrow)}>Empty canvas</p>
            <h2>Add your first component</h2>
            <p>Choose Content to add a component.</p>
          </div>
        </Show>
      </div>
    </main>
  );
}
