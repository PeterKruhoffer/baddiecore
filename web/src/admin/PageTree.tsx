import { createMemo, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { PageSummary, Template } from "../types";
import { shortDate } from "../lib/fields";
import { AudienceMark } from "./Audience";
import { buildPageTree } from "./pageTree";
import { sidebar } from "./sidebar.stylex";
import { Tree, type createFolderRows, type createSections } from "./Tree";

/** The pages of the site as a tree. */
export function PageTree(p: {
  pages: readonly PageSummary[];
  templates: readonly Template[];
  /** The pages whose live version is for members. */
  liveForMembers: readonly string[];
  /** The page that is open. */
  openId?: string;
  sections: ReturnType<typeof createSections>;
  rows: ReturnType<typeof createFolderRows>;
  onOpen: (id: string) => void;
}) {
  const nodes = createMemo(() => {
    const root = buildPageTree(p.pages, p.templates);
    // Home is the first row, and the sections of the site are beside it.
    return root.page ? [{ ...root, name: "Home", children: [] }, ...root.children] : root.children;
  });
  const current = createMemo(() => p.pages.find((page) => page.id === p.openId)?.slug);
  return (
    <Tree
      nodes={nodes()}
      current={current()}
      sections={p.sections}
      rows={p.rows}
      opens={(node) => !!node.page}
      onOpen={(node) => node.page && p.onOpen(node.page.id)}
      title={(node) => (node.page ? node.page.title || node.name : `${node.name}/`)}
      hint={(node) => (node.page ? `${node.page.title}\n${node.path}` : `Folder ${node.path}`)}
      detail={(node) => (
        <Show when={node.day}>
          {(day) => <span {...stylex.attrs(sidebar.detail)}>{shortDate(day())}</span>}
        </Show>
      )}
      after={(node) => (
        <Show when={node.page}>
          {(page) => (
            <AudienceMark page={page()} liveForMembers={p.liveForMembers.includes(page().id)} />
          )}
        </Show>
      )}
    />
  );
}
