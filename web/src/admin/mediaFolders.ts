import { createSignal } from "solid-js";
import type { Media } from "../types";

/**
 * The library stores one text per file, such as `News/2026`, and no folders. A folder exists
 * while a file is in it or below it, and `/` in the text puts it inside another.
 */
export interface MediaFolder {
  path: string;
  name: string;
  /** Files in this folder and in those below it. */
  files: number;
  children: MediaFolder[];
}

/** What the library can show: a folder's path, `UNFILED`, or with undefined every file. */
export type FolderChoice = string | undefined;
export const UNFILED = "";

/** `text` as a path without empty or padded parts, so that `News / 2026/` is `News/2026`. */
export const folderPath = (text: string) =>
  text
    .split("/")
    .map((part) => part.trim())
    .filter(Boolean)
    .join("/");

export const folderOf = (item: Media) => folderPath(item.folder ?? "");

export const parentFolder = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));

/** The folders that `path` is in, outermost first, and then `path` itself. */
export const folderTrail = (path: string) =>
  path.split("/").map((_, at, parts) => parts.slice(0, at + 1).join("/"));

export const isInside = (path: string, folder: string) =>
  path === folder || path.startsWith(`${folder}/`);

/** As people read a path. */
export const folderLabel = (path: string) => path.split("/").join(" / ") || "Not in a folder";

const byName = new Intl.Collator(undefined, { numeric: true }).compare;

/** The top folders with those below them. `empty` are folders to show without files. */
export function buildFolders(media: readonly Media[], empty: readonly string[] = []) {
  const counts = new Map<string, number>(empty.map((path) => [path, 0]));
  for (const item of media) {
    const path = folderOf(item);
    counts.set(path, (counts.get(path) ?? 0) + 1);
  }
  const top: MediaFolder[] = [];
  const folders = new Map<string, MediaFolder>();
  for (const [path, files] of counts) {
    if (!path) continue;
    let siblings = top;
    for (const at of folderTrail(path)) {
      let folder = folders.get(at);
      if (!folder) {
        folder = { path: at, name: at.slice(at.lastIndexOf("/") + 1), files: 0, children: [] };
        folders.set(at, folder);
        siblings.push(folder);
      }
      folder.files += files;
      siblings = folder.children;
    }
  }
  for (const list of [top, ...[...folders.values()].map((folder) => folder.children)])
    list.sort((a, b) => byName(a.name, b.name));
  return { top, folders };
}

/** Folders made or emptied in this browser tab. The server forgets a folder without files. */
const [kept, setKept] = createSignal<string[]>([]);
export const keptFolders = kept;
export const keepFolder = (path: string) =>
  setKept((paths) => (!path || paths.includes(path) ? paths : [...paths, path]));
