import { createMemo, createSignal, createUniqueId, onSettled, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { findMedia, mediaKind } from "../lib/api";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import {
  createMediaDrop,
  createMediaView,
  type LibraryKind,
  MediaBrowser,
  Thumbnail,
  uploadAll,
  UploadButton,
  words,
} from "./MediaBrowser";
import { type FolderChoice, folderLabel, folderOf, UNFILED } from "./mediaFolders";
import type { Field, Media } from "../types";

const styles = stylex.create({
  dialog: { width: "min(1120px, calc(100vw - 32px))", padding: 0, overflow: "hidden" },
  // Closed dialogs must keep the browser's display: none, so the frame is an element inside.
  frame: {
    display: "flex",
    flexDirection: "column",
    boxSizing: "border-box",
    height: "min(780px, calc(100vh - 34px))",
    padding: { default: "20px 22px 14px", "@media (max-width: 720px)": 14 },
  },
  header: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
    marginBottom: 14,
  },
  heading: { fontSize: 20, margin: 0 },
  lines: { whiteSpace: "pre-line" },
  foot: { display: "flex", justifyContent: "flex-end", paddingTop: 12 },
  selected: { display: "flex", gap: 12, alignItems: "center" },
  selectedText: { minWidth: 0 },
  name: { display: "block", fontSize: 13, fontWeight: 600, overflowWrap: "anywhere" },
  place: { display: "block", fontSize: 12, fontWeight: 400, color: "var(--muted)" },
  actions: { display: "flex", gap: 8, flexWrap: "wrap", justifyContent: "flex-end" },
});

/** A media or file field: shows the chosen image or PDF and opens the picker. */
export function MediaField(p: {
  field: Field;
  value: string;
  media: Media[];
  onChange: (value: string) => void;
  onUploaded: () => Promise<void>;
}) {
  const [open, setOpen] = createSignal(false);
  const kind = () => (p.field.kind === "file" ? "file" : "media");
  const selected = () => findMedia(p.media, p.value);
  return (
    <div {...stylex.attrs(common.label)} role="group" aria-label={p.field.label}>
      <span>
        {p.field.label}
        {p.field.required ? " *" : ""}
      </span>
      <Show
        when={selected()}
        fallback={<span {...stylex.attrs(common.muted)}>No {words[kind()].one} selected</span>}
      >
        {(item) => (
          <div {...stylex.attrs(styles.selected)}>
            <Thumbnail item={item()} alt={item().alt} small />
            <span {...stylex.attrs(styles.selectedText)}>
              <span {...stylex.attrs(styles.name)}>{item().filename}</span>
              <Show when={folderOf(item())}>
                {(folder) => <span {...stylex.attrs(styles.place)}>{folderLabel(folder())}</span>}
              </Show>
            </span>
          </div>
        )}
      </Show>
      <div {...stylex.attrs(styles.actions)}>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => setOpen(true)}>
          Choose {kind()}
        </button>
        <Show when={p.value}>
          <button
            {...stylex.attrs(common.button, common.danger)}
            type="button"
            onClick={() => p.onChange("")}
          >
            Remove
          </button>
        </Show>
      </div>
      <MediaPicker
        label={p.field.label}
        kind={kind()}
        value={p.value}
        media={p.media}
        open={open()}
        onClose={() => setOpen(false)}
        onChoose={(item) => p.onChange(item.id)}
        onUploaded={p.onUploaded}
      />
    </div>
  );
}

type Props = {
  label: string;
  kind: LibraryKind;
  value: string;
  media: Media[];
  onChoose: (item: Media) => void;
  onUploaded: () => Promise<void>;
};

/** The dialog that chooses an image or a PDF from the library. It can also upload one. */
export function MediaPicker(p: Props & { open: boolean; onClose: () => void }) {
  let dialog!: HTMLDialogElement;
  const heading = createUniqueId();
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog, styles.dialog)}
      aria-labelledby={heading}
      onClose={() => p.onClose()}
    >
      <Show when={p.open}>
        <Choosing
          {...p}
          heading={heading}
          show={() => dialog.showModal()}
          close={() => dialog.close()}
        />
      </Show>
    </dialog>
  );
}

/** Where someone last chose a file, because the next one is often beside it. */
let last: FolderChoice;

function Choosing(p: Props & { heading: string; show: () => void; close: () => void }) {
  onSettled(() => p.show());
  const [progress, setProgress] = createSignal("");
  const [error, setError] = createSignal("");
  const offered = createMemo(() => p.media.filter((item) => mediaKind(item) === p.kind));
  const current = untrack(() => findMedia(p.media, p.value));
  const [folder, setFolder] = createSignal<FolderChoice>(current ? folderOf(current) : last);
  const view = createMediaView({
    media: offered,
    folder,
    onFolder: setFolder,
    offers: untrack(() => p.kind),
    at: current?.id,
  });
  const drop = createMediaDrop({
    folder,
    onFiles: (files, to) => void upload(files, to),
    onWait: view.openFolder,
  });
  function choose(item: Media) {
    last = untrack(folder);
    p.onChoose(item);
    p.close();
  }
  async function upload(files: File[], to: string) {
    if (!files.length || untrack(progress)) return;
    setError("");
    const result = await uploadAll(files, to, setProgress);
    setError(result.error);
    await p.onUploaded();
    // The file chooser can be told to show every file, so check what the server found.
    const other = result.uploaded.find((item) => mediaKind(item) !== p.kind);
    if (other && !result.error)
      setError(`${other.filename} is in the library, but this field takes ${words[p.kind].many}.`);
    else if (result.uploaded.length === 1 && !result.error) choose(result.uploaded[0]);
    else if (result.uploaded.length) view.open(to, result.uploaded[0].id);
  }
  return (
    <div {...stylex.attrs(styles.frame)} {...drop.events}>
      <div {...stylex.attrs(styles.header)}>
        <h2 id={p.heading} {...stylex.attrs(common.heading, styles.heading)}>
          Choose {p.label.toLowerCase()}
        </h2>
        <UploadButton
          kind={p.kind}
          folder={folder()}
          progress={progress()}
          onFiles={(files) => void upload(files, folder() ?? UNFILED)}
        />
      </div>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Media field picker" style={styles.lines} />
      </Show>
      <MediaBrowser
        view={view}
        picker={p.kind}
        value={p.value}
        over={drop.over()}
        onPick={choose}
      />
      <div {...stylex.attrs(styles.foot)}>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => p.close()}>
          Cancel
        </button>
      </div>
    </div>
  );
}
