import { createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { BlockRenderer, blocksInTemplateOrder } from "../components/Renderer";
import { draftLinks } from "../lib/fields";
import type { ComponentDef, Media, Page, Template } from "../types";

const styles = stylex.create({
  hidden: { display: "none" },
  canvasWrap: {
    overflow: { default: "auto", "@media (max-width: 1050px)": "visible" },
    backgroundColor: "var(--surface)",
    padding: "0 20px 30px",
  },
  tools: {
    height: 48,
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    fontSize: 12,
  },
  canvas: {
    maxWidth: 920,
    minHeight: "calc(100% - 40px)",
    margin: "auto",
    backgroundColor: "#fff",
    boxShadow: "0 2px 10px #0f172a0d",
  },
  mobile: { maxWidth: 390 },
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
    backgroundColor: "#fef3c7",
    color: "#92400e",
  },
});

export function PagePreview(p: {
  page: Page;
  template?: Template;
  pages: Page[];
  components: ComponentDef[];
  media: Media[];
  selected?: string;
  onSelect: (id: string) => void;
  visible: boolean;
}) {
  const [mobile, setMobile] = createSignal(false);
  return (
    <main {...stylex.attrs(styles.canvasWrap, !p.visible && styles.hidden)}>
      <div {...stylex.attrs(styles.tools)}>
        <span>Live preview</span>
        <div>
          <button
            {...stylex.attrs(common.button, !mobile() && common.selected)}
            aria-pressed={!mobile() ? "true" : "false"}
            onClick={() => setMobile(false)}
          >
            Desktop
          </button>
          <button
            {...stylex.attrs(common.button, mobile() && common.selected)}
            aria-pressed={mobile() ? "true" : "false"}
            onClick={() => setMobile(true)}
          >
            Mobile
          </button>
        </div>
      </div>
      <div
        {...stylex.attrs(styles.canvas, mobile() && styles.mobile)}
        onClick={(e) => {
          if ((e.target as HTMLElement).closest("a")) e.preventDefault();
        }}
      >
        <For each={blocksInTemplateOrder(p.page.blocks, p.template?.regions ?? [])}>
          {(block) => {
            const def = untrack(() => p.components.find((c) => c.id === block.component_id));
            return (
              <Show when={def}>
                {(d) => (
                  <div
                    {...stylex.attrs(
                      styles.preview,
                      p.selected === block.id && styles.previewSelected,
                      block.hidden && styles.previewHidden,
                    )}
                    onClick={() => p.onSelect(block.id)}
                  >
                    <Show when={block.hidden}>
                      <p {...stylex.attrs(styles.hiddenLabel)}>Hidden from the live site</p>
                    </Show>
                    <BlockRenderer
                      block={block}
                      definition={d()}
                      media={p.media}
                      links={draftLinks(p.pages)}
                    />
                  </div>
                )}
              </Show>
            );
          }}
        </For>
        <Show when={!p.page.blocks.length}>
          <div>
            <p {...stylex.attrs(common.eyebrow)}>Empty canvas</p>
            <h2>Add your first component</h2>
            <p>Use a region on the left to begin.</p>
          </div>
        </Show>
      </div>
    </main>
  );
}
