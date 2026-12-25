import { createMemo, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { Components } from "../components/Renderer";
import { draftLinks } from "../lib/fields";
import { seenBy, type Visitor } from "../lib/visitors";
import type {
  ComponentType,
  Item,
  Media,
  MemberGroup,
  Page,
  PageSummary,
  Template,
} from "../types";
import { ForVisitor } from "./VisitorChoice";

const styles = stylex.create({
  hidden: { display: "none" },
  canvasWrap: {
    overflow: "auto",
    backgroundColor: "var(--surface)",
  },
  canvas: {
    minHeight: "100%",
    margin: "auto",
    backgroundColor: "var(--site-paper)",
    boxShadow: "var(--shadow-page)",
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
  /** Whom to show the page as; without anyone it has every version. */
  visitor?: Visitor;
  groups: MemberGroup[];
  template?: Template;
  pages: PageSummary[];
  componentTypes: ComponentType[];
  media: Media[];
  items: Item[];
  selected?: string;
  onSelect: (id: string) => void;
  visible: boolean;
}) {
  const components = createMemo(() =>
    p.visitor ? seenBy(p.visitor, p.page.components) : p.page.components,
  );
  return (
    <main
      aria-label="Live preview"
      {...stylex.attrs(styles.canvasWrap, !p.visible && styles.hidden)}
    >
      <ForVisitor visitor={p.visitor} audience={p.page.audience} groups={p.groups}>
        <div
          {...stylex.attrs(styles.canvas)}
          data-site=""
          style={{ width: "var(--preview-width)", "container-type": "inline-size" }}
          onClick={(e) => {
            const target = e.target as HTMLElement;
            if (target.closest("a")) e.preventDefault();
            const component = target.closest<HTMLElement>("[data-preview-component]");
            if (component) p.onSelect(component.dataset.previewComponent!);
          }}
        >
          <Components
            components={components()}
            componentTypes={p.componentTypes}
            regions={p.template?.regions ?? []}
            media={p.media}
            links={draftLinks(p.pages)}
            items={p.items}
            wrap={(component, shown) => (
              <div
                {...stylex.attrs(
                  styles.preview,
                  p.selected === component.id && styles.previewSelected,
                  component.hidden && styles.previewHidden,
                )}
                data-preview-component={component.id}
              >
                <Show when={component.hidden}>
                  <p {...stylex.attrs(styles.hiddenLabel)}>Hidden from the live site</p>
                </Show>
                {shown}
              </div>
            )}
          />
          <Show when={!p.page.components.length}>
            <div>
              <p {...stylex.attrs(common.eyebrow)}>Empty canvas</p>
              <h2>Add your first component</h2>
              <p>Choose Content to add a component.</p>
            </div>
          </Show>
        </div>
      </ForVisitor>
    </main>
  );
}
