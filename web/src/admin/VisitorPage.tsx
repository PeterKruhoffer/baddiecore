import { For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { MemberGroup, Page, PreviewLink } from "../types";
import { common } from "../common.stylex";
import { previewQuery, type Visitor, visitorLabel } from "../lib/visitors";
import type { FieldIssue } from "./fieldIssues";
import { SiteFrame } from "./SiteFrame";
import { ForVisitor } from "./VisitorChoice";

const styles = stylex.create({
  asVisitor: {
    display: "grid",
    gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
    backgroundColor: "var(--surface)",
    overflow: "hidden",
    minHeight: { default: null, "@media (max-width: 1050px)": "80vh" },
  },
  waiting: { gridArea: "1 / 1", padding: 24 },
});

/** The saved draft on the app's own page as one visitor gets it, to look at but not to edit. */
export function VisitorPage(p: {
  page: Page;
  visitor: Visitor;
  groups: MemberGroup[];
  /** Whether edits still have to be saved before the app can show them. */
  unsaved: boolean;
  /** Why they cannot be saved. */
  blocked?: FieldIssue;
  onPreview: (visitor: Visitor) => Promise<PreviewLink>;
}) {
  return (
    <main aria-label="Page" {...stylex.attrs(styles.asVisitor)}>
      <ForVisitor visitor={p.visitor} audience={p.page.audience} groups={p.groups}>
        <Show
          when={!p.unsaved}
          fallback={
            <p {...stylex.attrs(common.muted, styles.waiting)} role="status">
              {p.blocked
                ? `Not saved. ${p.blocked!.label}: ${p.blocked!.message}`
                : "Saving the draft…"}
            </p>
          }
        >
          {/* A frame shows one version for one visitor, so another choice takes a new one. */}
          <For each={[`${p.page.revision}${previewQuery(p.visitor)}`]}>
            {() => (
              <SiteFrame
                load={() => p.onPreview(p.visitor)}
                title={`The page for ${visitorLabel(p.visitor, p.groups)}`}
                shown
                changed={[]}
                onKey={() => {}}
              />
            )}
          </For>
        </Show>
      </ForVisitor>
    </main>
  );
}
