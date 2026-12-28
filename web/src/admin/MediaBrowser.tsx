// The library's folders and files side by side, for the Media screen and the picker.
import {
  // oxlint-disable-next-line no-restricted-imports -- scrolls to the top for each folder and search, which also Back can change
  createEffect,
  createMemo,
  createSignal,
  flush,
  For,
  onCleanup,
  onSettled,
  Show,
  untrack,
} from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { api, mediaKind, mediaUrl } from "../lib/api";
import { audienceLabel } from "../lib/fields";
import { errorMessage } from "../lib/resource";
import { hasWords, searchWords } from "../lib/search";
import { common } from "../common.stylex";
import { Icon } from "./Icon";
import {
  buildFolders,
  type FolderChoice,
  folderLabel,
  folderOf,
  folderPath,
  folderTrail,
  isInside,
  keepFolder,
  keptFolders,
  type MediaFolder,
  UNFILED,
} from "./mediaFolders";
import { createFolderRows, createSections, Tree } from "./Tree";
import type { Media, MediaId } from "../types";

const narrow = "@media (max-width: 1050px)";
const styles = stylex.create({
  panes: {
    display: "grid",
    gridTemplateColumns: { default: "240px minmax(0, 1fr)", [narrow]: "minmax(0, 1fr)" },
    alignItems: "start",
    gap: { default: 28, [narrow]: 12 },
    fontWeight: 400,
  },
  // In the picker each side scrolls by itself, under a heading that stays.
  framed: {
    flex: 1,
    minHeight: 0,
    alignItems: "stretch",
    gridTemplateRows: { default: "minmax(0, 1fr)", [narrow]: "auto minmax(0, 1fr)" },
  },
  // As tall as the files, so that the folders can stay in view beside all of them.
  column: { alignSelf: "stretch", minWidth: 0, minHeight: 0 },
  columnFramed: { display: "flex", flexDirection: "column", alignItems: "stretch", gap: 8 },
  side: {
    position: { default: "sticky", [narrow]: "static" },
    top: 0,
    maxHeight: { default: "100vh", [narrow]: "50vh" },
    overflowY: "auto",
    minWidth: 0,
    // Room for the focus ring, which the scrolling would cut off.
    padding: "0 4px 12px",
    marginInline: -4,
    fontSize: 13,
    scrollbarWidth: "thin",
  },
  // The tree hides what scrolls under its open folders with the color around it.
  onCanvas: { "--ground": "var(--canvas)" },
  sideClosed: { display: { default: "block", [narrow]: "none" } },
  sideToggle: {
    alignSelf: "start",
    display: { default: "none", [narrow]: "flex" },
    alignItems: "center",
    gap: 8,
  },
  sideHead: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    minHeight: 40,
    marginBottom: 6,
  },
  sideHeading: {
    margin: 0,
    fontSize: 11,
    fontWeight: 600,
    textTransform: "uppercase",
    letterSpacing: "0.1em",
    color: "var(--muted)",
  },
  small: { padding: "6px 10px", fontSize: 12 },
  newFolder: {
    padding: 10,
    marginBottom: 8,
    backgroundColor: "var(--surface)",
    boxShadow: "inset 3px 0 0 var(--cut)",
  },
  newFolderLabel: { marginTop: 0 },
  newFolderActions: { display: "flex", gap: 6 },
  main: { minWidth: 0, scrollMarginTop: 8 },
  mainFramed: { overflowY: "auto", minHeight: 0, paddingRight: 4, scrollbarWidth: "thin" },
  dropping: {
    outlineWidth: 2,
    outlineStyle: "dashed",
    outlineColor: "var(--cut)",
    outlineOffset: { default: 8, [narrow]: -2 },
  },
  trail: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "baseline",
    columnGap: 14,
    minHeight: 40,
    margin: 0,
    padding: 0,
    listStyleType: "none",
    fontSize: 14,
  },
  step: { display: "flex", alignItems: "baseline", minWidth: 0, marginRight: -14 },
  last: { marginRight: 0 },
  up: {
    font: "inherit",
    color: { default: "var(--muted)", ":hover": "var(--ink)" },
    backgroundColor: "transparent",
    borderWidth: 0,
    padding: "6px 0",
    cursor: "pointer",
    textDecorationLine: { default: "none", ":hover": "underline" },
  },
  slash: { color: "var(--muted)", padding: "0 8px" },
  here: {
    margin: 0,
    fontSize: 20,
    fontWeight: 750,
    letterSpacing: "-0.02em",
    overflowWrap: "anywhere",
  },
  count: { color: "var(--muted)", fontSize: 13 },
  tools: { display: "flex", flexWrap: "wrap", gap: 10, alignItems: "center", margin: "6px 0 14px" },
  search: { flex: "1 1 220px", width: "auto", maxWidth: 420 },
  type: { flex: "0 1 140px", width: "auto" },
  folders: {
    display: "grid",
    gridTemplateColumns: {
      default: "repeat(3, minmax(0, 1fr))",
      "@media (max-width: 480px)": "repeat(2, minmax(0, 1fr))",
    },
    gap: 10,
    margin: "0 0 18px",
    padding: 0,
    listStyleType: "none",
  },
  allFolders: { margin: "-8px 0 18px" },
  folder: {
    display: "flex",
    alignItems: "center",
    gap: 11,
    width: "100%",
    textAlign: "left",
    padding: "11px 12px",
    borderColor: { default: "var(--line)", ":hover": "var(--hover-ring)" },
    backgroundColor: { default: "var(--paper)", ":hover": "var(--row-hover)" },
  },
  folderIcon: { display: "grid", flexShrink: 0 },
  folderText: { minWidth: 0 },
  folderName: { display: "block", fontSize: 13, fontWeight: 650, overflowWrap: "anywhere" },
  detail: { display: "block", fontSize: 12, color: "var(--muted)" },
  grid: {
    display: "grid",
    gridTemplateColumns: {
      default: "repeat(auto-fill, minmax(158px, 1fr))",
      "@media (max-width: 480px)": "repeat(2, minmax(0, 1fr))",
    },
    gap: 12,
    margin: 0,
    padding: 0,
    listStyleType: "none",
  },
  found: {
    gridColumn: "1 / -1",
    display: "flex",
    alignItems: "center",
    gap: 8,
    marginTop: 10,
    paddingBottom: 5,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: { default: "var(--line)", ":focus-within": "var(--accent)" },
    fontSize: 13,
  },
  foundFolder: { color: "var(--ink)", fontSize: 12, fontWeight: 650, textAlign: "left" },
  cell: { position: "relative", minWidth: 0 },
  tile: {
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr)",
    alignContent: "start",
    gap: 3,
    height: "100%",
    boxSizing: "border-box",
    padding: 7,
    cursor: "pointer",
    backgroundColor: "var(--paper)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: { default: "var(--line)", ":hover": "var(--hover-ring)" },
    outlineWidth: { default: 0, ":focus-visible": 2 },
    outlineStyle: "solid",
    outlineColor: "var(--focus)",
    outlineOffset: 2,
    // Clear of the bar that stays above the grid.
    scrollMarginTop: 80,
    scrollMarginBottom: 16,
  },
  chosen: {
    borderColor: { default: "var(--cut)", ":hover": "var(--cut)" },
    backgroundColor: "var(--rail-on)",
    boxShadow: "inset 0 0 0 1px var(--cut)",
  },
  tick: {
    position: "absolute",
    top: 13,
    left: 13,
    width: 18,
    height: 18,
    margin: 0,
    cursor: "pointer",
    accentColor: "var(--cut)",
  },
  thumb: {
    width: "100%",
    aspectRatio: "4 / 3",
    objectFit: "contain",
    backgroundColor: "var(--surface)",
    display: "block",
  },
  picture: { marginBottom: 7 },
  thumbSmall: { width: 96, marginBottom: 0, flexShrink: 0 },
  document: {
    display: "grid",
    placeContent: "center",
    justifyItems: "center",
    gap: 4,
    color: "var(--muted)",
    fontSize: 12,
    fontWeight: 600,
  },
  name: {
    marginTop: 3,
    fontSize: 12.5,
    fontWeight: 600,
    lineHeight: 1.35,
    overflowWrap: "anywhere",
    overflow: "hidden",
    display: "-webkit-box",
    WebkitBoxOrient: "vertical",
    WebkitLineClamp: 2,
  },
  meta: {
    display: "flex",
    flexWrap: "wrap",
    columnGap: 8,
    fontSize: 12,
    color: "var(--muted)",
  },
  missing: { color: "var(--warn-ink)", fontWeight: 600 },
  empty: {
    gridColumn: "1 / -1",
    padding: "34px 20px",
    textAlign: "center",
    color: "var(--muted)",
    borderWidth: 1,
    borderStyle: "dashed",
    borderColor: "var(--line)",
  },
  more: { gridColumn: "1 / -1", height: 1 },
  fileInput: { display: "none" },
  upload: {
    maxWidth: 320,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
  rowCount: { color: "var(--muted)", fontSize: 11, fontVariantNumeric: "tabular-nums" },
});

const images = "image/png,image/jpeg,image/gif,image/webp,image/avif";
/** What each list of library items calls them. A field's kind decides what its picker offers. */
export const words = {
  all: { one: "file", many: "files", input: "Files", accept: `${images},application/pdf` },
  media: { one: "image", many: "images", input: "Image files", accept: images },
  file: { one: "PDF", many: "PDFs", input: "PDF files", accept: "application/pdf" },
};
export type LibraryKind = ReturnType<typeof mediaKind>;
export const countOf = (count: number, kind: keyof typeof words) =>
  `${count.toLocaleString()} ${count === 1 ? words[kind].one : words[kind].many}`;

/** The image itself, or a tile that says PDF. */
export function Thumbnail(p: { item: Media; alt: string; small?: boolean }) {
  const style = () => p.small && styles.thumbSmall;
  return (
    <Show
      when={mediaKind(p.item) === "media"}
      fallback={
        <span {...stylex.attrs(styles.thumb, styles.document, style())}>
          <Icon name={p.item.audience ? "lock" : "file"} />
          PDF
        </span>
      }
    >
      <img
        loading="lazy"
        decoding="async"
        draggable={false}
        {...stylex.attrs(styles.thumb, styles.picture, style())}
        src={mediaUrl(p.item.id)}
        alt={p.alt}
      />
    </Show>
  );
}

const kilobytes = (size: number) =>
  size < 1024 * 1024 ? `${Math.ceil(size / 1024)} KB` : `${(size / 1024 / 1024).toFixed(1)} MB`;

/** Uploads each file in its own request and reports every failure by filename. */
export async function uploadAll(files: File[], folder: string, onNext: (label: string) => void) {
  const uploaded: Media[] = [];
  const errors: string[] = [];
  for (const [at, file] of files.entries()) {
    onNext(files.length > 1 ? `Uploading ${at + 1} of ${files.length}…` : "Uploading…");
    try {
      uploaded.push(await api.uploadMedia(file, folder));
    } catch (e) {
      errors.push(`${file.name}: ${errorMessage(e)}`);
    }
  }
  onNext("");
  return { uploaded, error: errors.join("\n") };
}

export function UploadButton(p: {
  kind: keyof typeof words;
  folder: FolderChoice;
  /** What is going on, while it is. */
  progress: string;
  onFiles: (files: File[]) => void;
}) {
  let input!: HTMLInputElement;
  const label = () =>
    p.folder
      ? `Upload to ${p.folder.slice(p.folder.lastIndexOf("/") + 1)}`
      : `Upload ${words[p.kind].many}`;
  return (
    <>
      <input
        ref={(element) => {
          input = element;
        }}
        {...stylex.attrs(styles.fileInput)}
        type="file"
        multiple
        accept={words[p.kind].accept}
        aria-label={words[p.kind].input}
        onChange={(e) => {
          p.onFiles([...(e.currentTarget.files ?? [])]);
          e.currentTarget.value = "";
        }}
      />
      <button
        {...stylex.attrs(common.button, common.primary, styles.upload)}
        type="button"
        disabled={!!p.progress}
        onClick={() => input.click()}
      >
        {p.progress || label()}
      </button>
    </>
  );
}

// The rows of the tree that are no folders. A folder's path never has an empty part.
const ALL = "//all";
const NONE = "//none";
const rowOf = (folder: FolderChoice) => (folder === undefined ? ALL : folder || NONE);
const choiceOf = (row: string): FolderChoice =>
  row === ALL ? undefined : row === NONE ? UNFILED : row;

/** With more folders than this, those inside others start hidden. */
const FEW = 30;
/** Two rows of folders above the files, so that many folders do not push the files away. */
const TILES = 6;

const DRAGGED = "application/x-baddiecore-media";

/**
 * Takes files from the computer, and files of the library that are dragged to a folder. Spread
 * `events` on the element that takes them; `over` is the folder that would get them.
 */
export function createMediaDrop(p: {
  folder: () => FolderChoice;
  onFiles: (files: File[], folder: string) => void;
  onMove?: (ids: MediaId[], folder: string) => void;
  /** Something is held still over a folder. */
  onWait: (folder: string) => void;
}) {
  type Over = { folder: string; named: boolean };
  const [over, setShown] = createSignal<Over>();
  let waiting: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(waiting));
  function setOver(found?: Over) {
    setShown(found);
    clearTimeout(waiting);
    if (found?.named && found.folder) waiting = setTimeout(() => p.onWait(found.folder), 700);
  }
  function target(e: DragEvent) {
    const types = e.dataTransfer?.types ?? [];
    const upload = types.includes("Files");
    if (!upload && !(p.onMove && types.includes(DRAGGED))) return;
    const at = e.target instanceof Element ? e.target : undefined;
    const row =
      at?.closest<HTMLElement>("[data-folder]")?.dataset.folder ??
      at?.closest("[data-folders] li")?.querySelector<HTMLElement>("[data-row]")?.dataset.row;
    const named = row === undefined ? undefined : choiceOf(row);
    // A row that shows more folders is none itself.
    if (row?.endsWith("//more")) return;
    if (named !== undefined) return { folder: named, named: true };
    if (upload) return { folder: p.folder() ?? UNFILED, named: false };
  }
  return {
    over,
    events: {
      onDragOver(e: DragEvent) {
        const found = target(e);
        const now = untrack(over);
        if (found?.folder !== now?.folder || found?.named !== now?.named) setOver(found);
        if (found) e.preventDefault();
      },
      onDragLeave(e: DragEvent & { currentTarget: HTMLElement }) {
        if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget))
          setOver(undefined);
      },
      onDrop(e: DragEvent) {
        const found = target(e);
        setOver(undefined);
        if (!found || !e.dataTransfer) return;
        e.preventDefault();
        const moved = e.dataTransfer.getData(DRAGGED);
        if (moved) p.onMove?.(JSON.parse(moved), found.folder);
        else p.onFiles([...e.dataTransfer.files], found.folder);
      },
    },
  };
}

/** What a browser shows: the files of a folder, or those that match a search in and below it. */
export function createMediaView(p: {
  media: () => Media[];
  folder: () => FolderChoice;
  onFolder: (folder: FolderChoice) => void;
  /** What a picker offers, if not every file. */
  offers?: LibraryKind;
  /** The file to start at. */
  at?: MediaId;
}) {
  const [query, setQuery] = createSignal("");
  const [type, setType] = createSignal<LibraryKind>();
  /** The file that Tab reaches in the grid. */
  const [active, setActive] = createSignal<MediaId | undefined>(p.at);
  const folders = createMemo(() =>
    buildFolders(p.media(), [...keptFolders(), ...[p.folder() ?? ""].filter(Boolean)]),
  );
  const sections = createSections("baddiecore.folders", () =>
    folders().folders.size > FEW ? Infinity : 0,
  );
  const searching = () => !!query().trim();
  const shown = createMemo(() => {
    const folder = p.folder();
    const search = searchWords(query());
    const found = p.media().filter((item) => {
      if (type() && mediaKind(item) !== type()) return false;
      if (folder !== undefined) {
        const at = folderOf(item);
        if (at !== folder && !(folder && search.length && isInside(at, folder))) return false;
      }
      return !search.length || hasWords(`${item.filename} ${item.alt} ${folderOf(item)}`, search);
    });
    if (!search.length) return found;
    const place = new Map(
      [...new Set(found.map(folderOf))].sort((a, b) => a.localeCompare(b)).map((at, i) => [at, i]),
    );
    return found.sort((a, b) => place.get(folderOf(a))! - place.get(folderOf(b))!);
  });
  return {
    query,
    type,
    active,
    setActive,
    folders,
    /** Which folders in the tree show those inside them. */
    sections,
    openFolder: (path: string) => sections.set([path], true),
    searching,
    shown,
    offers: p.offers ?? ("all" as const),
    folder: p.folder,
    media: p.media,
    search(text: string) {
      setActive(undefined);
      setQuery(text);
    },
    filter(kind?: LibraryKind) {
      setActive(undefined);
      setType(kind);
    },
    /** Opens a folder, at one of its files if given. */
    open(folder: FolderChoice, at?: MediaId) {
      setQuery("");
      if (at) setType(undefined);
      setActive(at);
      p.onFolder(folder);
    },
  };
}
export type MediaView = ReturnType<typeof createMediaView>;

/** Which files are ticked. Only those on screen count, so nothing hidden is moved or deleted. */
export function createMediaSelection(view: MediaView) {
  const [ticked, setTicked] = createSignal<ReadonlySet<MediaId>>(new Set<MediaId>());
  const items = createMemo(() => view.shown().filter((item) => ticked().has(item.id)));
  /** Where a range starts. */
  let anchor: MediaId | undefined;
  const between = (id: MediaId) => {
    const ids = view.shown().map((item) => item.id);
    const [from, to] = [anchor ? ids.indexOf(anchor) : -1, ids.indexOf(id)];
    return from < 0 ? [id] : ids.slice(Math.min(from, to), Math.max(from, to) + 1);
  };
  const only = (ids: MediaId[]) => {
    anchor = ids[0];
    setTicked(new Set(ids));
  };
  return {
    items,
    has: (id: MediaId) => ticked().has(id),
    only,
    all: () => view.shown().length > 0 && items().length === view.shown().length,
    setAll: (on: boolean) => only(on ? view.shown().map((item) => item.id) : []),
    /** Ticks or unticks one. */
    toggle(id: MediaId) {
      anchor = id;
      setTicked((now) => {
        const next = new Set(now);
        if (!next.delete(id)) next.add(id);
        return next;
      });
    },
    /** Ticks from the last one ticked to this one. */
    extend(id: MediaId) {
      const range = between(id);
      setTicked((now) => new Set([...now, ...range]));
    },
    /** Starts a new range at a file outside the current one. */
    startAt(id: MediaId) {
      if (!untrack(ticked).has(id)) anchor = id;
    },
  };
}
export type MediaSelection = ReturnType<typeof createMediaSelection>;

const PAGE = 120;

const scrollerOf = (element: Element) => {
  let at = element.parentElement;
  while (at && !/auto|scroll/.test(getComputedStyle(at).overflowY)) at = at.parentElement;
  return at;
};

export function MediaBrowser(p: {
  view: MediaView;
  /** Which kind a picker offers. Without it there is a menu of types. */
  picker?: LibraryKind;
  /** The file that the field holds now. */
  value?: string;
  over: ReturnType<ReturnType<typeof createMediaDrop>["over"]>;
  onPick?: (item: Media) => void;
  selection?: MediaSelection;
  /** Enter on a file. */
  onActions?: (item: Media) => void;
  /** The bar above the files. */
  children?: JSX.Element;
}) {
  let main!: HTMLDivElement;
  let grid!: HTMLUListElement;
  let search!: HTMLInputElement;
  let folderTiles!: HTMLUListElement;
  const view = untrack(() => p.view);
  const kind = () => p.picker ?? view.type() ?? "all";
  const here = () => view.folder();
  /** Names what is listed. The three below start again with each folder and search. */
  const listing = () => `${rowOf(here())}\n${view.query()}`;
  const [sideOpen, setSideOpen] = createSignal(() => (listing(), false));
  const [allFolders, setAllFolders] = createSignal(() => (listing(), false));
  const [limit, setLimit] = createSignal(() => (listing(), PAGE));
  const position = createMemo(() => new Map(view.shown().map((item, at) => [item.id, at])));
  const drawn = createMemo(() =>
    view.shown().slice(0, Math.max(limit(), (position().get(view.active()!) ?? 0) + 1)),
  );
  const tabStop = createMemo(() => {
    const at = view.active();
    return at && position().has(at) ? at : view.shown()[0]?.id;
  });
  const inside = createMemo((): MediaFolder[] => {
    const at = here();
    if (view.searching() || at === UNFILED) return [];
    return at === undefined ? view.folders().top : (view.folders().folders.get(at)?.children ?? []);
  });
  /** A folder's number in the tree has the files below it too, so this names both. */
  const count = () => {
    const here = view.shown().length;
    if (view.searching()) return `${countOf(here, kind())} found`;
    const all = view.folders().folders.get(view.folder() ?? "")?.files ?? 0;
    const below = view.folder() && !view.type() ? all - here : 0;
    if (!below) return countOf(here, kind());
    return here
      ? `${countOf(here, kind())}, and ${below.toLocaleString()} in the folders below`
      : `${countOf(below, kind())} in the folders below`;
  };
  const tileAt = (id: string | undefined) =>
    id && grid.querySelector<HTMLElement>(`[data-file="${id}"]`);

  // Starts each folder and search at the top, unless it opened at one of its files.
  createEffect(listing, () => {
    const file = untrack(view.active);
    requestAnimationFrame(() => {
      const tile = tileAt(file);
      if (tile) return tile.scrollIntoView({ block: "center" });
      const scroller = untrack(() => p.picker) ? main : scrollerOf(main);
      if (!scroller) return;
      const top = main.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
      if (scroller === main) main.scrollTop = 0;
      else if (top < 0) scroller.scrollTop += top - 8;
    });
  });

  function focusTile(id: MediaId | undefined) {
    if (!id) return;
    view.setActive(id);
    flush();
    const tile = tileAt(id);
    if (!tile) return;
    tile.focus({ preventScroll: true });
    tile.scrollIntoView({ block: "nearest" });
  }
  /** The file above or below, by where the tiles are, as headings may stand between them. */
  function vertical(tile: HTMLElement, step: 1 | -1) {
    const tiles = [...grid.querySelectorAll<HTMLElement>("[data-file]")];
    const from = tile.getBoundingClientRect();
    let best: HTMLElement | undefined;
    let row: number | undefined;
    for (let at = tiles.indexOf(tile) + step; tiles[at]; at += step) {
      const box = tiles[at].getBoundingClientRect();
      if (Math.abs(box.top - from.top) < 2) continue;
      row ??= box.top;
      if (Math.abs(box.top - row) > 2) break;
      const away = (other: DOMRect) => Math.abs(other.left - from.left);
      if (!best || away(box) < away(best.getBoundingClientRect())) best = tiles[at];
    }
    return best?.dataset.file as MediaId | undefined;
  }
  function onKeyDown(e: KeyboardEvent & { currentTarget: HTMLElement }, item: Media) {
    const { selection } = p;
    if (e.key === "Enter") {
      e.preventDefault();
      if (p.onPick) return p.onPick(item);
      if (!selection?.has(item.id)) selection?.only([item.id]);
      flush();
      return p.onActions?.(item);
    }
    if (e.key === " ") {
      e.preventDefault();
      if (p.onPick) p.onPick(item);
      else selection?.toggle(item.id);
      return;
    }
    if (e.key === "Escape" && selection?.items().length) return selection.setAll(false);
    if (e.key.toLowerCase() === "a" && (e.ctrlKey || e.metaKey) && selection) {
      e.preventDefault();
      return selection.setAll(true);
    }
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const at = position().get(item.id)!;
    const last = view.shown().length - 1;
    const beside = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: last }[e.key];
    let next: MediaId | undefined;
    if (beside !== undefined) next = view.shown()[beside]?.id;
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      // The row below may not be drawn yet.
      if (e.key === "ArrowDown" && at + 20 > drawn().length && drawn().length <= last) {
        setLimit(drawn().length + PAGE);
        flush();
      }
      next = vertical(e.currentTarget, e.key === "ArrowDown" ? 1 : -1);
      if (!next && e.key === "ArrowUp") search.focus();
    } else return;
    e.preventDefault();
    if (next && e.shiftKey && selection) {
      selection.startAt(item.id);
      selection.extend(next);
    }
    focusTile(next);
  }
  function onClick(e: MouseEvent, item: Media) {
    view.setActive(item.id);
    if (p.onPick) return p.onPick(item);
    if (e.shiftKey) p.selection?.extend(item.id);
    else if (e.ctrlKey || e.metaKey) p.selection?.toggle(item.id);
    else p.selection?.only([item.id]);
  }
  const folderDetail = (folder: MediaFolder) =>
    [
      folder.files ? countOf(folder.files, p.picker ?? "all") : "Empty",
      folder.children.length &&
        `${folder.children.length} ${folder.children.length === 1 ? "folder" : "folders"}`,
    ]
      .filter(Boolean)
      .join(" · ");
  const overFolder = (path: string) => p.over?.named && p.over.folder === path;

  function Tile(t: { item: Media }) {
    const picked = () => (p.onPick ? t.item.id === p.value : !!p.selection?.has(t.item.id));
    return (
      <li
        {...stylex.attrs(styles.cell)}
        draggable={p.selection ? "true" : undefined}
        onDragStart={(e) => {
          const { selection } = p;
          if (!selection || !e.dataTransfer) return;
          if (!selection.has(t.item.id)) selection.only([t.item.id]);
          flush();
          e.dataTransfer.effectAllowed = "move";
          e.dataTransfer.setData(DRAGGED, JSON.stringify(selection.items().map((item) => item.id)));
        }}
      >
        {/* Not a button element, which Firefox does not let people drag. */}
        <div
          {...stylex.attrs(styles.tile, picked() && styles.chosen)}
          role="button"
          data-file={t.item.id}
          tabindex={tabStop() === t.item.id ? 0 : -1}
          aria-pressed={picked() ? "true" : "false"}
          onClick={(e) => onClick(e, t.item)}
          onFocus={() => view.setActive(t.item.id)}
          onKeyDown={(e) => onKeyDown(e, t.item)}
        >
          <Thumbnail item={t.item} alt="" />
          <span {...stylex.attrs(styles.name)} title={t.item.filename}>
            {t.item.filename}
          </span>
          <span {...stylex.attrs(styles.meta)}>
            <Show
              when={here() === undefined && !view.searching() && folderOf(t.item)}
              fallback={<span>{kilobytes(t.item.size)}</span>}
            >
              {(folder) => (
                <span title={folderLabel(folder())}>
                  {folderLabel(folder().split("/").slice(-2).join("/"))}
                </span>
              )}
            </Show>
            <Show when={t.item.audience}>
              {(audience) => <span>{audienceLabel(audience())}</span>}
            </Show>
            <Show when={p.selection && mediaKind(t.item) === "media" && !t.item.alt}>
              <span {...stylex.attrs(styles.missing)}>No alt text</span>
            </Show>
          </span>
        </div>
        <Show when={p.selection}>
          {(selection) => (
            <input
              {...stylex.attrs(styles.tick)}
              type="checkbox"
              tabindex={-1}
              aria-label={`Select ${t.item.filename}`}
              checked={selection().has(t.item.id)}
              onClick={(e) => {
                view.setActive(t.item.id);
                if (e.shiftKey) selection().extend(t.item.id);
                else selection().toggle(t.item.id);
              }}
            />
          )}
        </Show>
      </li>
    );
  }
  return (
    <div {...stylex.attrs(styles.panes, p.picker && styles.framed)}>
      <div {...stylex.attrs(styles.column, p.picker && styles.columnFramed)}>
        <button
          type="button"
          {...stylex.attrs(common.button, styles.sideToggle)}
          aria-expanded={sideOpen() ? "true" : "false"}
          onClick={() => setSideOpen(!sideOpen())}
        >
          <Icon name="folder" filled />
          Folders
        </button>
        <FolderTree view={view} picker={p.picker} over={p.over} open={sideOpen()} />
      </div>
      <div
        ref={(element) => {
          main = element;
        }}
        {...stylex.attrs(
          styles.main,
          p.picker && styles.mainFramed,
          p.over && !p.over.named && styles.dropping,
        )}
      >
        <Trail view={view} count={count()} />
        <div {...stylex.attrs(styles.tools)}>
          <input
            ref={(element) => {
              search = element;
            }}
            {...stylex.attrs(common.control, styles.search)}
            type="search"
            autofocus={untrack(() => !!p.picker)}
            aria-label={`Search ${words[p.picker ?? "all"].many}`}
            placeholder={
              here()
                ? `Search in ${here()!.slice(here()!.lastIndexOf("/") + 1)}`
                : here() === UNFILED
                  ? "Search files not in a folder"
                  : "Search names, alt text and folders"
            }
            value={view.query()}
            onInput={(e) => view.search(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                focusTile(tabStop());
              } else if (e.key === "Escape" && view.query()) {
                // Escape would also close the picker.
                e.preventDefault();
                view.search("");
              }
            }}
          />
          <Show when={!p.picker}>
            <select
              {...stylex.attrs(common.control, styles.type)}
              aria-label="Filter by type"
              value={view.type() ?? ""}
              onChange={(e) => view.filter((e.currentTarget.value || undefined) as LibraryKind)}
            >
              <option value="">All types</option>
              <option value="media">Images</option>
              <option value="file">PDFs</option>
            </select>
          </Show>
          <Show when={view.searching() && here() !== undefined}>
            <button
              type="button"
              {...stylex.attrs(common.button, styles.small)}
              onClick={() => {
                const text = view.query();
                view.open(undefined);
                view.search(text);
                search.focus();
              }}
            >
              Search every folder
            </button>
          </Show>
        </div>
        <Show when={inside().length}>
          <ul
            ref={(element) => {
              folderTiles = element;
            }}
            {...stylex.attrs(styles.folders)}
            aria-label="Folders in this folder"
          >
            <For
              each={allFolders() ? inside() : inside().slice(0, TILES)}
              keyed={(folder) => folder.path}
            >
              {(folder) => (
                <li>
                  <button
                    type="button"
                    data-folder={folder().path}
                    {...stylex.attrs(
                      common.button,
                      styles.folder,
                      overFolder(folder().path) && styles.chosen,
                    )}
                    onClick={() => view.open(folder().path)}
                  >
                    <span {...stylex.attrs(styles.folderIcon)}>
                      <Icon name="folder" filled />
                    </span>
                    <span {...stylex.attrs(styles.folderText)}>
                      <span {...stylex.attrs(styles.folderName)}>{folder().name}</span>
                      <span {...stylex.attrs(styles.detail)}>{folderDetail(folder())}</span>
                    </span>
                  </button>
                </li>
              )}
            </For>
          </ul>
          <Show when={inside().length > TILES}>
            <button
              type="button"
              {...stylex.attrs(common.button, styles.small, styles.allFolders)}
              aria-expanded={allFolders() ? "true" : "false"}
              onClick={(e) => {
                const button = e.currentTarget;
                setAllFolders(!allFolders());
                flush();
                // The new folders push this button down, and closing them pulls it far up.
                if (allFolders()) folderTiles.querySelectorAll("button")[TILES]?.focus();
                else button.scrollIntoView({ block: "center" });
              }}
            >
              {allFolders() ? "Show fewer folders" : `Show all ${inside().length} folders`}
            </button>
          </Show>
        </Show>
        {p.children}
        <ul
          ref={(element) => {
            grid = element;
          }}
          {...stylex.attrs(styles.grid)}
          aria-label="Media library"
        >
          <For
            each={drawn()}
            fallback={<Nothing view={view} kind={kind()} inside={inside().length} />}
          >
            {(item, at) => (
              <>
                <Show
                  when={
                    view.searching() &&
                    (at() === 0 || folderOf(drawn()[at() - 1]) !== folderOf(item))
                  }
                >
                  <li {...stylex.attrs(styles.found)} role="presentation">
                    <Icon name={folderOf(item) ? "folder" : "file"} filled={!!folderOf(item)} />
                    <button
                      type="button"
                      data-folder={rowOf(folderOf(item))}
                      {...stylex.attrs(styles.up, styles.foundFolder)}
                      title="Open this folder"
                      onClick={() => view.open(folderOf(item))}
                    >
                      {folderLabel(folderOf(item))}
                    </button>
                  </li>
                </Show>
                <Tile item={item} />
              </>
            )}
          </For>
          {/* A new one for each batch, because the end can still be near after drawing one. */}
          <For each={[drawn().length < view.shown().length && drawn().length]}>
            {(partial) => (
              <GridEnd onNear={partial === false ? undefined : () => setLimit(partial + PAGE)} />
            )}
          </For>
        </ul>
      </div>
    </div>
  );
}

/** Stands after the last tile, and tells when someone scrolls near it. */
function GridEnd(p: { onNear?: () => void }) {
  let end!: HTMLLIElement;
  onSettled(() => {
    if (!p.onNear) return;
    const observer = new IntersectionObserver(([entry]) => entry.isIntersecting && p.onNear?.(), {
      root: scrollerOf(end),
      rootMargin: "1200px",
    });
    observer.observe(end);
    return () => observer.disconnect();
  });
  return (
    <li
      ref={(element) => {
        end = element;
      }}
      {...stylex.attrs(styles.more)}
      role="presentation"
    />
  );
}

function Nothing(p: { view: MediaView; kind: keyof typeof words; inside: number }) {
  return (
    <li {...stylex.attrs(styles.empty)}>
      {p.view.searching()
        ? `No matching ${words[p.kind].many}.`
        : p.inside
          ? `No ${words[p.kind].many} directly in this folder. Open one of the folders above.`
          : p.view.folder()
            ? `This folder has no ${words[p.kind].many}. Drop some here, or move some in. A folder is saved once it has a file.`
            : `No ${words[p.kind].many} yet. Upload some, or drop them here.`}
    </li>
  );
}

/** Where you are: every folder above, and the one that is open as the heading. */
function Trail(p: { view: MediaView; count: string }) {
  const steps = createMemo((): { folder: FolderChoice; name: string }[] => {
    const at = p.view.folder();
    const all = { folder: undefined, name: `All ${words[p.view.offers].many}` };
    if (at === undefined) return [all];
    if (at === UNFILED) return [all, { folder: UNFILED, name: folderLabel(UNFILED) }];
    return [
      all,
      ...folderTrail(at).map((path) => ({
        folder: path,
        name: path.slice(path.lastIndexOf("/") + 1),
      })),
    ];
  });
  return (
    <nav aria-label="Folder path">
      <ol {...stylex.attrs(styles.trail)}>
        <For each={steps()} keyed={(step) => rowOf(step.folder)}>
          {(step, at) => (
            <li {...stylex.attrs(styles.step, at() === steps().length - 1 && styles.last)}>
              <Show
                when={at() < steps().length - 1}
                fallback={
                  <h2 {...stylex.attrs(styles.here)} aria-current="page">
                    {step().name}
                  </h2>
                }
              >
                <button
                  type="button"
                  {...stylex.attrs(styles.up)}
                  data-folder={rowOf(step().folder)}
                  onClick={() => p.view.open(step().folder)}
                >
                  {step().name}
                </button>
                <span {...stylex.attrs(styles.slash)} aria-hidden="true">
                  /
                </span>
              </Show>
            </li>
          )}
        </For>
        <li {...stylex.attrs(styles.count)} role="status">
          {p.count}
          {p.view.searching() && p.view.folder() ? " in this folder and below" : ""}
        </li>
      </ol>
    </nav>
  );
}

function FolderTree(p: {
  view: MediaView;
  picker?: LibraryKind;
  over: ReturnType<ReturnType<typeof createMediaDrop>["over"]>;
  open: boolean;
}) {
  const view = untrack(() => p.view);
  const [adding, setAdding] = createSignal(false);
  const rows = createFolderRows();
  const unfiled = createMemo(() => view.media().filter((item) => !folderOf(item)).length);
  const nodes = createMemo((): MediaFolder[] => [
    { path: ALL, name: `All ${words[view.offers].many}`, files: view.media().length, children: [] },
    { path: NONE, name: folderLabel(UNFILED), files: unfiled(), children: [] },
    ...view.folders().top,
  ]);
  return (
    <section
      {...stylex.attrs(styles.side, !p.picker && styles.onCanvas, !p.open && styles.sideClosed)}
      aria-label="Folders"
      data-folders
    >
      <div {...stylex.attrs(styles.sideHead)}>
        <h2 {...stylex.attrs(styles.sideHeading)}>Folders</h2>
        <button
          type="button"
          {...stylex.attrs(common.button, styles.small)}
          aria-expanded={adding() ? "true" : "false"}
          onClick={() => setAdding(!adding())}
        >
          New folder
        </button>
      </div>
      <Show when={adding()}>
        <NewFolder view={view} onClose={() => setAdding(false)} />
      </Show>
      <Tree
        nodes={nodes()}
        current={rowOf(view.folder())}
        highlighted={p.over?.named ? rowOf(p.over.folder) : undefined}
        sections={view.sections}
        opensCurrent
        rows={rows}
        onOpen={(folder) => view.open(choiceOf(folder.path))}
        folder={(node) => node.path !== ALL && node.path !== NONE}
        icon={(node) => <Icon name={node.path === ALL ? "media" : "file"} size={14} />}
        after={(node) => (
          <span {...stylex.attrs(styles.rowCount)}>{node.files.toLocaleString()}</span>
        )}
      />
    </section>
  );
}

function NewFolder(p: { view: MediaView; onClose: () => void }) {
  const [name, setName] = createSignal("");
  const parent = () => p.view.folder() || "";
  const path = () => folderPath(`${parent()}/${name()}`);
  // A form cannot be inside another one, and the picker opens inside the page's form.
  function make() {
    if (!folderPath(name())) return;
    keepFolder(path());
    p.view.open(path());
    p.onClose();
  }
  return (
    <div {...stylex.attrs(styles.newFolder)} role="group" aria-label="New folder">
      <label {...stylex.attrs(common.label, styles.newFolderLabel)}>
        {parent() ? `New folder in ${folderLabel(parent())}` : "New folder"}
        <input
          {...stylex.attrs(common.control)}
          autofocus
          ref={(element) => {
            requestAnimationFrame(() => element.focus());
          }}
          maxlength={80 - (parent() ? parent().length + 1 : 0)}
          onInput={(e) => setName(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter" && e.key !== "Escape") return;
            e.preventDefault();
            e.stopPropagation();
            if (e.key === "Enter") make();
            else p.onClose();
          }}
        />
      </label>
      <div {...stylex.attrs(styles.newFolderActions)}>
        <button
          type="button"
          {...stylex.attrs(common.button, common.primary, styles.small)}
          disabled={!folderPath(name())}
          onClick={make}
        >
          Create
        </button>
        <button type="button" {...stylex.attrs(common.button, styles.small)} onClick={p.onClose}>
          Cancel
        </button>
      </div>
    </div>
  );
}
