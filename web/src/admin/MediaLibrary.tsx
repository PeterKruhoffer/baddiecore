import { createMemo, createSignal, flush, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api, mediaKind, ownFileUrl } from "../lib/api";
import { createAction, errorMessage } from "../lib/resource";
import { common } from "../common.stylex";
import { FileAudience } from "./Audience";
import { ErrorAlert } from "./ErrorAlert";
import {
  countOf,
  createMediaDrop,
  createMediaSelection,
  createMediaView,
  MediaBrowser,
  uploadAll,
  UploadButton,
} from "./MediaBrowser";
import {
  buildFolders,
  type FolderChoice,
  folderLabel,
  folderOf,
  folderPath,
  keepFolder,
  keptFolders,
  parentFolder,
  UNFILED,
} from "./mediaFolders";
import { type Choice, Picker } from "./Picker";
import type { Media, MediaId, MemberGroup } from "../types";

const narrow = "@media (max-width: 1050px)";
const styles = stylex.create({
  page: { minHeight: "100%", boxSizing: "border-box" },
  header: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
    marginBottom: 24,
  },
  lines: { whiteSpace: "pre-line" },
  // Always there and always as high, so that no file moves under the pointer.
  bar: {
    position: "sticky",
    top: 0,
    zIndex: 1,
    display: "flex",
    flexWrap: { default: "nowrap", [narrow]: "wrap" },
    alignItems: "center",
    gap: 8,
    minHeight: 54,
    boxSizing: "border-box",
    padding: "8px 12px",
    marginBottom: 12,
    backgroundColor: "var(--surface)",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    fontSize: 13,
  },
  barChosen: { boxShadow: "inset 3px 0 0 var(--cut)" },
  all: {
    display: "flex",
    alignItems: "center",
    gap: 10,
    marginRight: "auto",
    cursor: "pointer",
    whiteSpace: "nowrap",
  },
  box: { width: 16, height: 16, margin: 0, flexShrink: 0, accentColor: "var(--cut)" },
  hint: {
    color: "var(--muted)",
    fontSize: 12,
    display: { default: "inline", "@media (max-width: 1250px)": "none" },
  },
  alt: {
    display: "flex",
    alignItems: "center",
    gap: 8,
    flex: "1 1 200px",
    minWidth: 0,
    fontSize: 12,
    fontWeight: 600,
    whiteSpace: "nowrap",
  },
  altInput: { padding: "7px 9px" },
  action: { padding: "6px 10px", whiteSpace: "nowrap", flexShrink: 0 },
  link: { color: "inherit", padding: "6px 4px", whiteSpace: "nowrap" },
  stayed: { margin: "0 0 12px" },
});

const names = (items: Media[]) =>
  items
    .slice(0, 5)
    .map((item) => item.filename)
    .join(", ") + (items.length > 5 ? ` and ${items.length - 5} more` : "");

/** The library screen: every member uploads, describes and files media; admins delete it. */
export function MediaLibrary(p: {
  media: Media[];
  isAdmin: boolean;
  /** Whether the member may open a PDF to more people. */
  canOpenFiles: boolean;
  memberGroups: MemberGroup[];
  /** The folder that is open. */
  folder: FolderChoice;
  onFolder: (folder: FolderChoice) => void;
  /** Changes the loaded library after the server has. */
  onChange: (change: (media: Media[]) => Media[]) => void;
}) {
  const view = createMediaView({
    media: () => p.media,
    folder: () => p.folder,
    onFolder: (folder) => p.onFolder(folder),
  });
  const selection = createMediaSelection(view);
  const [progress, setProgress] = createSignal("");
  const [moving, setMoving] = createSignal(false);
  const [protecting, setProtecting] = createSignal<Media[]>();
  /** What was done last, where to see it and how to take it back. */
  const [done, setDone] = createSignal<{ text: string; folder?: string; undo?: Media[] }>();
  const [stayed, setStayed] = createSignal("");
  const action = createAction();
  const start = () => {
    setDone(undefined);
    setStayed("");
  };
  const drop = createMediaDrop({
    folder: () => p.folder,
    onFiles: (files, folder) => void upload(files, folder),
    onMove: (ids, folder) =>
      void move(
        p.media.filter((item) => ids.includes(item.id)),
        folder,
      ),
    onWait: view.openFolder,
  });

  async function upload(files: File[], folder: string) {
    if (!files.length || untrack(progress)) return;
    start();
    action.setError("");
    const { uploaded, error } = await uploadAll(files, folder, setProgress);
    action.setError(error);
    if (!uploaded.length) return;
    p.onChange((media) => [...[...uploaded].reverse(), ...media]);
    if (folder === (p.folder ?? UNFILED)) {
      view.search("");
      view.filter();
      selection.only(uploaded.map((item) => item.id));
    } else {
      setDone({
        text: `Uploaded ${countOf(uploaded.length, "all")} to ${folderLabel(folder)}.`,
        folder,
      });
    }
  }
  /** Puts files in one folder and returns those that the member may not move. */
  async function put(items: Media[], folder: string) {
    const { moved, kept } = await api.moveMedia(
      items.map((item) => item.id),
      folder,
    );
    const gone = new Set(moved);
    // The server forgets a folder without files, but someone may be sorting files in and out.
    for (const item of untrack(() => p.media)) if (gone.has(item.id)) keepFolder(folderOf(item));
    p.onChange((media) => media.map((item) => (gone.has(item.id) ? { ...item, folder } : item)));
    return { gone, kept: items.filter((item) => kept.includes(item.id)) };
  }
  async function move(items: Media[], folder: string) {
    const from = items.filter((item) => folderOf(item) !== folder);
    if (!from.length) return;
    start();
    await action.run(async () => {
      const { gone, kept } = await put(from, folder);
      if (gone.size)
        setDone({
          text: `Moved ${countOf(gone.size, "all")} to ${folderLabel(folder)}.`,
          folder,
          undo: from.filter((item) => gone.has(item.id)),
        });
      selection.only(kept.map((item) => item.id));
      keepFocus();
      if (kept.length)
        setStayed(
          `${gone.size ? `Moved ${countOf(gone.size, "all")} to ${folderLabel(folder)}. ` : ""}${countOf(kept.length, "all")} stayed, because pages that you cannot edit use ${kept.length === 1 ? "it" : "them"}: ${names(kept)}. A reviewer or administrator can move ${kept.length === 1 ? "it" : "them"}.`,
        );
    });
  }
  async function undo(items: Media[]) {
    start();
    await action.run(async () => {
      const before = new Map<string, Media[]>();
      for (const item of items)
        before.set(folderOf(item), [...(before.get(folderOf(item)) ?? []), item]);
      for (const [folder, back] of before) await put(back, folder);
      setDone({ text: `Moved ${countOf(items.length, "all")} back.` });
      keepFocus();
    });
  }
  async function remove(items: Media[]) {
    const what = items.length === 1 ? items[0].filename : countOf(items.length, "all");
    if (!confirm(`Delete ${what}? This cannot be undone.`)) return;
    start();
    await action.run(async () => {
      const deleted = new Set<MediaId>();
      const errors: string[] = [];
      for (const item of items) {
        try {
          await api.deleteMedia(item.id);
          deleted.add(item.id);
        } catch (e) {
          errors.push(items.length > 1 ? `${item.filename}: ${errorMessage(e)}` : errorMessage(e));
        }
      }
      for (const item of items) keepFolder(folderOf(item));
      p.onChange((media) => media.filter((item) => !deleted.has(item.id)));
      keepFocus();
      if (deleted.size) setDone({ text: `Deleted ${countOf(deleted.size, "all")}.` });
      if (errors.length) throw new Error(errors.join("\n"));
    });
  }
  async function describe(item: Media, alt: string) {
    if (alt === item.alt) return;
    start();
    await action.run(async () => {
      await api.updateMedia(item.id, { alt });
      p.onChange((media) =>
        media.map((other) => (other.id === item.id ? { ...other, alt } : other)),
      );
    });
  }

  let bar!: HTMLDivElement;
  let all!: HTMLInputElement;
  /** After the file that had the focus went away, so that Tab goes on to what can be done next. */
  function keepFocus() {
    flush();
    if (document.activeElement === document.body) all.focus();
  }
  const focusTile = (id: MediaId | undefined) =>
    id && document.querySelector<HTMLElement>(`#canvas [data-file="${id}"]`)?.focus();
  const one = createMemo(() => {
    const items = selection.items();
    return items.length === 1 ? items[0] : undefined;
  });
  return (
    <section {...stylex.attrs(common.screen, styles.page)} {...drop.events}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Content</p>
          <h1 {...stylex.attrs(common.heading)}>Media</h1>
          <p {...stylex.attrs(common.muted)}>
            PDFs and PNG, JPEG, GIF, WebP or AVIF images up to 10 MB. PNG and JPEG are stored as
            WebP. You can also drop files on a folder.
          </p>
        </div>
        <UploadButton
          kind="all"
          folder={p.folder}
          progress={progress()}
          onFiles={(files) => void upload(files, p.folder ?? UNFILED)}
        />
      </header>
      <Show when={action.error()}>
        <ErrorAlert message={action.error()} screen="Media library" style={styles.lines} />
      </Show>
      <Show when={stayed()}>
        <p role="alert" {...stylex.attrs(common.notice, common.warning, styles.stayed)}>
          {stayed()}
        </p>
      </Show>
      <MediaBrowser
        view={view}
        selection={selection}
        over={drop.over()}
        onActions={() => bar.querySelector<HTMLElement>("[data-first]")?.focus()}
      >
        <div
          ref={(element) => {
            bar = element;
          }}
          {...stylex.attrs(styles.bar, selection.items().length > 0 && styles.barChosen)}
          role="group"
          aria-label="Selected files"
          onKeyDown={(e) => {
            if (e.key !== "Escape") return;
            // Back to the file, and only there Escape unticks it.
            e.preventDefault();
            focusTile(view.active());
          }}
        >
          <label {...stylex.attrs(styles.all)}>
            <input
              {...stylex.attrs(styles.box)}
              ref={(element) => {
                all = element;
              }}
              type="checkbox"
              aria-label={`Select all ${countOf(view.shown().length, "all")}`}
              checked={selection.all()}
              disabled={!view.shown().length}
              prop:indeterminate={selection.items().length > 0 && !selection.all()}
              onChange={(e) => selection.setAll(e.currentTarget.checked)}
            />
            <span role="status">
              {selection.items().length
                ? `${selection.items().length.toLocaleString()} selected`
                : (done()?.text ?? "Select all")}
            </span>
          </label>
          <Show
            when={selection.items().length}
            fallback={
              <Show
                when={done()}
                fallback={
                  <span {...stylex.attrs(styles.hint)}>
                    Drag files to a folder. Space selects, Shift+arrow selects more, Enter goes to
                    the actions
                  </span>
                }
              >
                {(last) => (
                  <>
                    <Show when={last().folder !== undefined && last().folder !== p.folder}>
                      <button
                        type="button"
                        {...stylex.attrs(common.button, styles.action)}
                        onClick={() => view.open(last().folder)}
                      >
                        Show folder
                      </button>
                    </Show>
                    <Show when={last().undo}>
                      {(items) => (
                        <button
                          type="button"
                          {...stylex.attrs(common.button, styles.action)}
                          disabled={action.busy()}
                          onClick={() => void undo(items())}
                        >
                          Undo
                        </button>
                      )}
                    </Show>
                  </>
                )}
              </Show>
            }
          >
            <For each={[one()].filter((item) => item !== undefined)} keyed={(item) => item.id}>
              {(item) => (
                <>
                  <Show when={mediaKind(item()) === "media"}>
                    <label {...stylex.attrs(styles.alt)}>
                      Alt text
                      <input
                        {...stylex.attrs(common.control, styles.altInput)}
                        data-first
                        value={item().alt}
                        placeholder="Describe the image"
                        onChange={(e) => void describe(item(), e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.key !== "Enter" || e.isComposing) return;
                          e.preventDefault();
                          focusTile(item().id);
                        }}
                      />
                    </label>
                  </Show>
                  <Show when={folderOf(item()) !== (p.folder ?? UNFILED)}>
                    <button
                      type="button"
                      {...stylex.attrs(common.button, styles.action)}
                      title={folderLabel(folderOf(item()))}
                      onClick={() => view.open(folderOf(item()), item().id)}
                    >
                      Show in folder
                    </button>
                  </Show>
                  <a
                    {...stylex.attrs(styles.link)}
                    href={ownFileUrl(item())}
                    target="_blank"
                    rel="noreferrer"
                    aria-label={`Open ${item().filename}`}
                  >
                    Open ↗
                  </a>
                </>
              )}
            </For>
            <button
              type="button"
              {...stylex.attrs(common.button, styles.action)}
              data-first
              aria-haspopup="dialog"
              disabled={action.busy()}
              onClick={() => setMoving(true)}
            >
              Move to…
            </button>
            <Show when={selection.items().every((item) => mediaKind(item) === "file")}>
              <button
                type="button"
                {...stylex.attrs(common.button, styles.action)}
                aria-haspopup="dialog"
                disabled={action.busy()}
                onClick={() => setProtecting(selection.items())}
              >
                Who can open…
              </button>
            </Show>
            <Show when={p.isAdmin}>
              <button
                type="button"
                {...stylex.attrs(common.button, common.danger, styles.action)}
                disabled={action.busy()}
                onClick={() => void remove(selection.items())}
              >
                Delete
              </button>
            </Show>
          </Show>
        </div>
      </MediaBrowser>
      <FileAudience
        files={protecting()}
        canOpen={p.canOpenFiles}
        groups={p.memberGroups}
        onSaved={(file) =>
          p.onChange((media) => media.map((item) => (item.id === file.id ? file : item)))
        }
        onClose={() => {
          setProtecting(undefined);
          flush();
          focusTile(view.active());
        }}
      />
      <FolderPicker
        title={`Move ${countOf(selection.items().length, "all")} to`}
        media={p.media}
        inside={p.folder || ""}
        open={moving()}
        onClose={() => {
          setMoving(false);
          flush();
          focusTile(view.active());
        }}
        onChoose={(folder) => void move(selection.items(), folder)}
      />
    </section>
  );
}

/** Chooses a folder by typing, or makes one: in the folder that is open, or at the top. */
function FolderPicker(p: {
  title: string;
  media: Media[];
  /** The folder that is open, or empty. */
  inside: string;
  open: boolean;
  onClose: () => void;
  onChoose: (folder: string) => void;
}) {
  // An ID of a choice is never empty, and a folder's path never is only a slash.
  const NO_FOLDER = "/";
  const folders = createMemo(() =>
    p.open ? buildFolders(p.media, keptFolders()).folders : undefined,
  );
  const choices = createMemo((): Choice[] => [
    ...[...(folders()?.values() ?? [])]
      .sort((a, b) => a.path.localeCompare(b.path, undefined, { numeric: true }))
      .map((folder) => ({
        id: folder.path,
        title: folder.name,
        detail: folderLabel(parentFolder(folder.path)).replace(/^Not in a folder$/, "Top folder"),
        note: countOf(folder.files, "all"),
      })),
    { id: NO_FOLDER, title: folderLabel(UNFILED), detail: "Takes the files out of their folder" },
  ]);
  const create = (query: string): Choice[] =>
    [...new Set([p.inside && folderPath(`${p.inside}/${query}`), folderPath(query)])]
      .filter((path) => path && !folders()?.has(path))
      .map((path) => ({
        id: path,
        title: `New folder: ${folderLabel(path)}`,
        detail: parentFolder(path) ? `In ${folderLabel(parentFolder(path))}` : "At the top",
      }));
  return (
    <Picker
      title={p.title}
      choices={choices()}
      create={create}
      searchLabel="Search folders, or name a new one"
      empty="There are no folders yet."
      open={p.open}
      onClose={p.onClose}
      onChoose={([id]) => p.onChoose(id === NO_FOLDER ? UNFILED : id)}
    />
  );
}
