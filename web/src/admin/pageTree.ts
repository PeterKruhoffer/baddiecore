import { createSignal } from "solid-js";
import type { PageSummary } from "../types";

export type PageTreeNode = {
  path: string;
  name: string;
  page?: PageSummary;
  children: PageTreeNode[];
};

export function parentPath(path: string) {
  if (path === "/") return "/";
  const parts = path.split("/").filter(Boolean);
  parts.pop();
  return parts.length ? `/${parts.join("/")}` : "/";
}

export function pathSegment(path: string) {
  return path === "/" ? "" : (path.split("/").filter(Boolean).pop() ?? "");
}

export function joinPath(parent: string, segment: string) {
  return `${parent === "/" ? "" : parent}/${segment}`;
}

export function buildPageTree(pages: PageSummary[]) {
  const root: PageTreeNode = { path: "/", name: "/", children: [] };
  const nodes = new Map<string, PageTreeNode>([["/", root]]);

  for (const page of [...pages].sort((a, b) => a.slug.localeCompare(b.slug))) {
    if (page.slug === "/") {
      root.page = page;
      continue;
    }
    let current = root;
    let path = "";
    for (const part of page.slug.split("/").filter(Boolean)) {
      path += `/${part}`;
      let node = nodes.get(path);
      if (!node) {
        node = { path, name: part, children: [] };
        nodes.set(path, node);
        current.children.push(node);
      }
      current = node;
    }
    current.page = page;
  }

  const sort = (node: PageTreeNode) => {
    node.children.sort((a, b) => a.name.localeCompare(b.name));
    node.children.forEach(sort);
  };
  sort(root);
  return root;
}

export function pageParentPaths(pages: PageSummary[]) {
  const paths = new Set<string>(["/"]);
  for (const page of pages) {
    let path = "";
    for (const part of page.slug.split("/").filter(Boolean)) {
      path += `/${part}`;
      paths.add(path);
    }
  }
  return [...paths].sort((a, b) => a.localeCompare(b));
}

const ROWS = 100;

/**
 * Draws the first rows of each folder, and more on request, because drawing every page of a
 * large site takes seconds. Kept outside the rows, which a reload of the workspace replaces.
 */
export function createFolderRows() {
  const [limits, setLimits] = createSignal<Record<string, number>>({});
  const limit = (folder: PageTreeNode) => limits()[folder.path] ?? ROWS;
  return {
    /** The rows to draw, and always the one that is or leads to the page at `open`. */
    shown: (folder: PageTreeNode, open?: string) =>
      folder.children.filter(
        (node, index) =>
          index < limit(folder) || open === node.path || open?.startsWith(`${node.path}/`),
      ),
    /** How many rows the folder has past its limit. */
    left: (folder: PageTreeNode) => Math.max(0, folder.children.length - limit(folder)),
    next: (folder: PageTreeNode) => Math.min(ROWS, folder.children.length - limit(folder)),
    showMore: (folder: PageTreeNode) =>
      setLimits({ ...limits(), [folder.path]: limit(folder) + ROWS }),
  };
}
