import { createEffect, createMemo, createSignal, createUniqueId, For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { api, fileUrl, findMedia, mediaKind, mediaUrl } from "../lib/api";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { Icon } from "./Icon";
import type { Field, Media } from "../types";

const styles = stylex.create({
  page: {
    minHeight: "100%",
  },
  dropping: {
    outlineWidth: 2,
    outlineStyle: "dashed",
    outlineColor: "var(--accent)",
    outlineOffset: -8,
  },
  header: {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
    marginBottom: 24,
  },
  grid: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fill, minmax(180px, 1fr))",
    gap: 14,
    margin: 0,
    padding: 0,
    listStyleType: "none",
  },
  card: {
    padding: 12,
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr)",
    alignContent: "start",
    gap: 6,
  },
  thumb: {
    width: "100%",
    aspectRatio: "4 / 3",
    objectFit: "contain",
    backgroundColor: "var(--surface)",
    borderRadius: "var(--radius)",
    display: "block",
  },
  document: {
    display: "grid",
    placeContent: "center",
    justifyItems: "center",
    gap: 4,
    color: "var(--muted)",
    fontSize: 12,
    fontWeight: 600,
  },
  name: { fontSize: 13, fontWeight: 600, overflowWrap: "anywhere", color: "inherit" },
  meta: { fontSize: 12 },
  fileInput: { display: "none" },
  lines: { whiteSpace: "pre-line" },
  choice: {
    textAlign: "left",
    display: "grid",
    gap: 6,
    width: "100%",
    padding: 8,
    borderColor: { default: "var(--line)", ":hover": "var(--accent)" },
  },
  chosen: { borderColor: "var(--accent)", backgroundColor: "var(--wash)" },
  wideDialog: { width: "min(820px, calc(100vw - 32px))" },
  pickerGrid: { maxHeight: "55vh", overflowY: "auto", marginBlock: 16 },
  selected: { display: "flex", gap: 12, alignItems: "center" },
  selectedThumb: { width: 96, flexShrink: 0 },
  actions: { display: "flex", gap: 8, flexWrap: "wrap", justifyContent: "flex-end" },
});

const images = "image/png,image/jpeg,image/gif,image/webp,image/avif";
/** What each list of library items calls them. A field's kind decides what its picker offers. */
const words = {
  all: { one: "file", many: "files", input: "Files", accept: `${images},application/pdf` },
  media: { one: "image", many: "images", input: "Image files", accept: images },
  file: { one: "PDF", many: "PDFs", input: "PDF files", accept: "application/pdf" },
};
type LibraryKind = ReturnType<typeof mediaKind>;

/** The image itself, or a tile that says PDF. */
function Thumbnail(p: { item: Media; alt: string; small?: boolean }) {
  const style = () => p.small && styles.selectedThumb;
  return (
    <Show
      when={mediaKind(p.item) === "media"}
      fallback={
        <span {...stylex.attrs(styles.thumb, styles.document, style())}>
          <Icon name="file" />
          PDF
        </span>
      }
    >
      <img
        loading="lazy"
        {...stylex.attrs(styles.thumb, style())}
        src={mediaUrl(p.item.id)}
        alt={p.alt}
      />
    </Show>
  );
}

const kilobytes = (size: number) =>
  size < 1024 * 1024 ? `${Math.ceil(size / 1024)} KB` : `${(size / 1024 / 1024).toFixed(1)} MB`;

/** Uploads each file in its own request and reports every failure by filename. */
async function uploadAll(files: File[]) {
  const uploaded: Media[] = [];
  const errors: string[] = [];
  for (const file of files) {
    try {
      uploaded.push(await api.uploadMedia(file));
    } catch (e) {
      errors.push(`${file.name}: ${e instanceof Error ? e.message : "upload failed"}`);
    }
  }
  return { uploaded, error: errors.join("\n") };
}

function UploadButton(p: {
  kind: keyof typeof words;
  busy: boolean;
  onFiles: (files: File[]) => void;
}) {
  let input!: HTMLInputElement;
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
        {...stylex.attrs(common.button, common.primary)}
        type="button"
        disabled={p.busy}
        onClick={() => input.click()}
      >
        {p.busy ? "Uploading…" : `Upload ${words[p.kind].many}`}
      </button>
    </>
  );
}

function folders(media: Media[]) {
  return [...new Set(media.flatMap((item) => (item.folder ? [item.folder] : [])))].sort();
}

/** A searchable page of library items: those of one kind in a picker, or all with a type filter. */
function MediaBrowser(p: {
  media: Media[];
  picker?: LibraryKind;
  children: (item: Media) => JSX.Element;
}) {
  const [search, setSearch] = createSignal("");
  const [folder, setFolder] = createSignal("");
  const [type, setType] = createSignal<LibraryKind>();
  const [page, setPage] = createSignal(1);
  const size = 12;
  const matches = createMemo(() => {
    const query = search().trim().toLowerCase();
    return p.media.filter(
      (item) =>
        (!type() || mediaKind(item) === type()) &&
        (!folder() || `folder:${item.folder ?? ""}` === folder()) &&
        `${item.filename} ${item.alt}`.toLowerCase().includes(query),
    );
  });
  const called = () => words[p.picker ?? type() ?? "all"];
  const last = () => Math.max(1, Math.ceil(matches().length / size));
  const current = () => Math.min(last(), page());
  let grid!: HTMLUListElement;
  function go(n: number) {
    setPage(n);
    grid.scrollTop = 0;
  }
  return (
    <>
      <div class="collection-tools">
        <input
          {...stylex.attrs(common.control)}
          type="search"
          aria-label={`Search ${words[p.picker ?? "all"].many}`}
          placeholder={p.picker === "file" ? "Search filenames" : "Search filenames or alt text"}
          onInput={(e) => {
            setSearch(e.currentTarget.value);
            go(1);
          }}
        />
        <Show when={!p.picker}>
          <select
            {...stylex.attrs(common.control)}
            aria-label="Filter by type"
            onChange={(e) => {
              const value = e.currentTarget.value;
              setType(value === "media" || value === "file" ? value : undefined);
              go(1);
            }}
          >
            <option value="">All types</option>
            <option value="media">Images</option>
            <option value="file">PDFs</option>
          </select>
        </Show>
        <select
          {...stylex.attrs(common.control)}
          aria-label="Filter by folder"
          onChange={(e) => {
            setFolder(e.currentTarget.value);
            go(1);
          }}
        >
          <option value="">All folders</option>
          <option value="folder:">Unfiled</option>
          <For each={folders(p.media)}>
            {(name) => <option value={`folder:${name}`}>{name}</option>}
          </For>
          <Show
            when={
              folder() && folder() !== "folder:" && !folders(p.media).includes(folder().slice(7))
            }
          >
            <option value={folder()}>{folder().slice(7)}</option>
          </Show>
        </select>
        <span role="status">
          {matches().length === 1 ? `1 ${called().one}` : `${matches().length} ${called().many}`}
        </span>
        <Show when={last() > 1}>
          <button
            type="button"
            {...stylex.attrs(common.button)}
            disabled={current() === 1}
            onClick={() => go(current() - 1)}
          >
            Previous
          </button>
          <span>
            {current()} / {last()}
          </span>
          <button
            type="button"
            {...stylex.attrs(common.button)}
            disabled={current() === last()}
            onClick={() => go(current() + 1)}
          >
            Next
          </button>
        </Show>
      </div>
      <ul
        ref={(el) => {
          grid = el;
        }}
        {...stylex.attrs(styles.grid, p.picker && styles.pickerGrid)}
        aria-label="Media library"
      >
        <For
          each={matches().slice((current() - 1) * size, current() * size)}
          fallback={<li>No matching {called().many}.</li>}
        >
          {p.children}
        </For>
      </ul>
    </>
  );
}

/** The library screen: every member uploads and describes media; admins delete it. */
export function MediaLibrary(p: {
  media: Media[];
  isAdmin: boolean;
  onRefresh: () => Promise<void>;
}) {
  const [busy, setBusy] = createSignal(false);
  const [dropping, setDropping] = createSignal(false);
  const [error, setError] = createSignal("");
  async function upload(files: File[]) {
    if (!files.length || busy()) return;
    setBusy(true);
    setError("");
    const result = await uploadAll(files);
    setError(result.error);
    await p.onRefresh();
    setBusy(false);
  }
  async function act(fn: () => Promise<unknown>) {
    setError("");
    try {
      await fn();
      await p.onRefresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Request failed");
    }
  }
  return (
    <section
      {...stylex.attrs(common.screen, styles.page, dropping() && styles.dropping)}
      onDragOver={(e) => {
        e.preventDefault();
        setDropping(true);
      }}
      onDragLeave={() => setDropping(false)}
      onDrop={(e) => {
        e.preventDefault();
        setDropping(false);
        void upload([...(e.dataTransfer?.files ?? [])]);
      }}
    >
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Content</p>
          <h1 {...stylex.attrs(common.heading)}>Media</h1>
          <p {...stylex.attrs(common.muted)}>
            Upload PDFs and PNG, JPEG, GIF, WebP or AVIF images up to 10 MB, or drop them here.
          </p>
        </div>
        <UploadButton kind="all" busy={busy()} onFiles={(files) => void upload(files)} />
      </header>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Media library" style={styles.lines} />
      </Show>
      <Show when={p.media.length} fallback={<p {...stylex.attrs(common.muted)}>No media yet.</p>}>
        <datalist id="media-folders">
          <For each={folders(p.media)}>{(name) => <option value={name} />}</For>
        </datalist>
        <MediaBrowser media={p.media}>
          {(item) => (
            <li {...stylex.attrs(common.panel, styles.card)}>
              <Thumbnail item={item} alt={item.alt} />
              <Show
                when={mediaKind(item) === "file"}
                fallback={<span {...stylex.attrs(styles.name)}>{item.filename}</span>}
              >
                <a {...stylex.attrs(styles.name)} href={fileUrl(item)}>
                  {item.filename}
                </a>
              </Show>
              <span {...stylex.attrs(common.muted, styles.meta)}>{kilobytes(item.size)}</span>
              <Show when={mediaKind(item) === "media"}>
                <label {...stylex.attrs(common.label)}>
                  Alt text
                  <input
                    {...stylex.attrs(common.control)}
                    value={item.alt}
                    placeholder="Describe the image"
                    onChange={(e) => {
                      const alt = e.currentTarget.value;
                      void act(() => api.updateMedia(item.id, { alt }));
                    }}
                  />
                </label>
              </Show>
              <label {...stylex.attrs(common.label)}>
                Folder
                <input
                  {...stylex.attrs(common.control)}
                  list="media-folders"
                  maxlength={80}
                  placeholder="Choose or create"
                  value={item.folder ?? ""}
                  onChange={(e) => {
                    const folder = e.currentTarget.value.trim();
                    void act(() => api.updateMedia(item.id, { folder }));
                  }}
                />
              </label>
              <Show when={p.isAdmin}>
                <button
                  {...stylex.attrs(common.button, common.danger)}
                  type="button"
                  onClick={() => {
                    if (confirm(`Delete ${item.filename}?`))
                      void act(() => api.deleteMedia(item.id));
                  }}
                >
                  Delete
                </button>
              </Show>
            </li>
          )}
        </MediaBrowser>
      </Show>
    </section>
  );
}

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
            <span {...stylex.attrs(styles.name)}>{item().filename}</span>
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

/** The dialog that chooses an image or a PDF from the library. It can also upload one. */
export function MediaPicker(p: {
  label: string;
  kind: LibraryKind;
  value: string;
  media: Media[];
  open: boolean;
  onClose: () => void;
  onChoose: (item: Media) => void;
  onUploaded: () => Promise<void>;
}) {
  let dialog!: HTMLDialogElement;
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const headingId = createUniqueId();
  const offered = createMemo(() => p.media.filter((item) => mediaKind(item) === p.kind));
  createEffect(
    () => p.open,
    (open) => {
      if (!open) return;
      setError("");
      dialog.showModal();
    },
  );
  function choose(item: Media) {
    p.onChoose(item);
    dialog.close();
  }
  async function upload(files: File[]) {
    if (!files.length || busy()) return;
    setBusy(true);
    setError("");
    const result = await uploadAll(files);
    setError(result.error);
    await p.onUploaded();
    setBusy(false);
    // The file chooser can be told to show every file, so check what the server found.
    const other = result.uploaded.find((item) => mediaKind(item) !== p.kind);
    if (other && !result.error)
      setError(`${other.filename} is in the library, but this field takes ${words[p.kind].many}.`);
    else if (result.uploaded.length === 1 && !result.error) choose(result.uploaded[0]);
  }
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog, styles.wideDialog)}
      aria-labelledby={headingId}
      onClose={() => p.onClose()}
    >
      <div {...stylex.attrs(styles.header)}>
        <h2 id={headingId} {...stylex.attrs(common.heading)}>
          Choose {p.label.toLowerCase()}
        </h2>
        <UploadButton kind={p.kind} busy={busy()} onFiles={(files) => void upload(files)} />
      </div>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Media field picker" style={styles.lines} />
      </Show>
      <Show when={p.open}>
        <Show
          when={offered().length}
          fallback={<p {...stylex.attrs(common.muted)}>No {words[p.kind].many} yet. Upload one.</p>}
        >
          <MediaBrowser media={offered()} picker={p.kind}>
            {(item) => (
              <li>
                <button
                  {...stylex.attrs(
                    common.button,
                    styles.choice,
                    item.id === p.value && styles.chosen,
                  )}
                  type="button"
                  aria-pressed={item.id === p.value ? "true" : "false"}
                  onClick={() => choose(item)}
                >
                  <Thumbnail item={item} alt="" />
                  <span {...stylex.attrs(styles.name)}>{item.filename}</span>
                </button>
              </li>
            )}
          </MediaBrowser>
        </Show>
      </Show>
      <div {...stylex.attrs(styles.actions)}>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => dialog.close()}>
          Cancel
        </button>
      </div>
    </dialog>
  );
}
