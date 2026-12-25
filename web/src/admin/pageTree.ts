import { createSignal } from "solid-js";
import type { PageSummary, Template } from "../types";
import { firstDate } from "./pageDates.ts";

export type PageTreeNode = {
  path: string;
  name: string;
  page?: PageSummary;
  /** The date that the page is sorted by, when its section lists the newest first. */
  day?: string;
  children: PageTreeNode[];
};

/** The path of the page that visitors see at an address without one. The server's SitePath::NOT_FOUND. */
export const NOT_FOUND_PATH = "/404";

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

/** Whether `path` is below `parent` by whole segments, as `SitePath::is_descendant_of` does. */
export function isBelow(path: string, parent: string) {
  return path !== parent && path.startsWith(parent === "/" ? "/" : `${parent}/`);
}

/** `segment`, or the first of `segment-2`, `segment-3` and so on that no page in `parent` has. */
export function freeSegment(pages: readonly PageSummary[], parent: string, segment: string) {
  const taken = new Set(pages.map((page) => page.slug));
  let free = segment;
  for (let number = 2; taken.has(joinPath(parent, free)); number++) free = `${segment}-${number}`;
  return free;
}

/** The address segment for a title: `Løn på 5 år` gives `loen-paa-5-aar`. Long titles end at a word. */
export function segmentFor(title: string) {
  const segment = title
    .normalize("NFC")
    .toLowerCase()
    .replace(/æ/g, "ae")
    .replace(/ø/g, "oe")
    .replace(/å/g, "aa")
    .replace(/ß/g, "ss")
    .normalize("NFKD")
    .replace(/[\p{M}'’]/gu, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  return segment.length > 80
    ? segment
        .slice(0, 81)
        .replace(/-[^-]*$/, "")
        .slice(0, 80)
    : segment;
}

/**
 * The paths to offer as the parent of a page: the sections of the site rather than its
 * articles. Those are the paths with pages below them, and the other pages of a template that
 * at least one in ten of its pages uses that way, such as a new section. `grants` are the paths
 * that the member may edit below.
 */
export function sectionPaths(pages: readonly PageSummary[], grants: readonly string[]) {
  const parents = new Set<string>();
  for (const { slug } of pages)
    for (let path = parentPath(slug); !parents.has(path); path = parentPath(path))
      parents.add(path);
  const byTemplate = new Map<string, PageSummary[]>();
  for (const page of pages) {
    const others = byTemplate.get(page.template_id);
    if (others) others.push(page);
    else byTemplate.set(page.template_id, [page]);
  }
  const paths = new Set(parents);
  for (const all of byTemplate.values()) {
    const used = all.filter((page) => page.slug !== "/" && parents.has(page.slug)).length;
    if (used * 10 >= all.length && used) all.forEach((page) => paths.add(page.slug));
  }
  const allowed = [...paths].filter((path) =>
    grants.some((grant) => path === grant || isBelow(path, grant)),
  );
  const exists = new Set(pages.map((page) => page.slug));
  // A member who may edit a path without a page yet starts by creating that page.
  const missing = grants.filter((grant) => !exists.has(grant)).map(parentPath);
  return [...new Set([...allowed, ...grants, ...missing])].sort((a, b) => a.localeCompare(b));
}

/** The template that most pages directly below `parent` have, if there are any. */
export function usualTemplate(pages: readonly PageSummary[], parent: string) {
  const counts = new Map<string, number>();
  for (const page of pages)
    if (page.slug !== "/" && parentPath(page.slug) === parent)
      counts.set(page.template_id, (counts.get(page.template_id) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1])[0]?.[0];
}

/**
 * The pages by path. Pages sort by the last part of their path, or with the newest first below a
 * page whose template says so. There, pages without a date come before the others.
 */
export function buildPageTree(pages: readonly PageSummary[], templates: readonly Template[] = []) {
  const byId = new Map(templates.map((template) => [template.id, template]));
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
    if (node.page && byId.get(node.page.template_id)?.newest_first)
      for (const child of node.children)
        child.day =
          child.page &&
          firstDate(byId.get(child.page.template_id)?.fields ?? [], child.page.fields ?? {});
    node.children.sort((a, b) => {
      const [x, y] = [a.day || "9999", b.day || "9999"];
      return x === y ? a.name.localeCompare(b.name) : x < y ? 1 : -1;
    });
    node.children.forEach(sort);
  };
  sort(root);
  return root;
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
