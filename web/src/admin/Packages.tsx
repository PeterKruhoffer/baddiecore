import { createSignal, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api } from "../lib/api";
import { createAction } from "../lib/resource";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import type { PackageResult } from "../types";

const styles = stylex.create({
  compact: { padding: "5px 8px", whiteSpace: "nowrap" },
  file: { marginTop: 18 },
  fileInput: {
    padding: 14,
    borderStyle: "dashed",
    borderColor: "var(--accent)",
    backgroundColor: "var(--surface)",
    "::file-selector-button": {
      borderWidth: 0,
      padding: "8px 12px",
      color: "var(--accent)",
      backgroundColor: "var(--wash)",
      borderRadius: "var(--radius-sm)",
      fontWeight: 600,
      marginRight: 10,
      cursor: "pointer",
    },
  },
  summary: { margin: "14px 0 0", paddingLeft: 18, lineHeight: 1.7 },
  paths: { fontFamily: "monospace", overflowWrap: "anywhere" },
  actions: { display: "flex", flexWrap: "wrap", justifyContent: "flex-end", gap: 8, marginTop: 22 },
});

/** Download the page at `path` and all pages below it as a zip package. */
export function PackageExport(p: { path: string }) {
  let dialog!: HTMLDialogElement;
  const { busy, error, run } = createAction();
  async function download() {
    const downloaded = await run(async () => {
      const { blob, filename } = await api.exportPackage(p.path);
      const link = document.createElement("a");
      link.href = URL.createObjectURL(blob);
      link.download = filename;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href));
    });
    if (!downloaded) dialog.showModal();
  }
  return (
    <>
      <button
        {...stylex.attrs(common.button, styles.compact)}
        title={`Download ${p.path} and its child pages as a zip package`}
        aria-label={`Export ${p.path}`}
        disabled={busy()}
        onClick={() => void download()}
      >
        {busy() ? "Exporting…" : "Export"}
      </button>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-label="Export failed"
      >
        <h2 {...stylex.attrs(common.heading)}>Export failed</h2>
        <ErrorAlert message={error()} screen={`Pages: export package ${p.path}`} />
        <div {...stylex.attrs(styles.actions)}>
          <button {...stylex.attrs(common.button)} onClick={() => dialog.close()}>
            Close
          </button>
        </div>
      </dialog>
    </>
  );
}

/** Upload a zip package and install its pages as drafts. */
export function PackageInstall(p: { onInstalled: () => Promise<void> }) {
  let dialog!: HTMLDialogElement;
  const [file, setFile] = createSignal<File>();
  const { busy, error, setError, run } = createAction();
  const [result, setResult] = createSignal<PackageResult>();
  function open() {
    setFile();
    setError("");
    setResult();
    dialog.showModal();
  }
  function install() {
    const selected = file();
    if (!selected) return;
    void run(async () => {
      setResult(await api.installPackage(selected));
      await p.onInstalled();
    });
  }
  const pages = (label: string, paths: string[]) =>
    paths.length > 0 && (
      <li>
        {label} {paths.length}: <span {...stylex.attrs(styles.paths)}>{paths.join(", ")}</span>
      </li>
    );
  return (
    <>
      <button {...stylex.attrs(common.button)} onClick={open}>
        Import package
      </button>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="package-heading"
        onCancel={(e) => {
          if (busy()) e.preventDefault();
        }}
      >
        <p {...stylex.attrs(common.eyebrow)}>Content</p>
        <h2 id="package-heading" {...stylex.attrs(common.heading)}>
          Import a content package
        </h2>
        <Show
          when={result()}
          fallback={
            <>
              <p {...stylex.attrs(common.muted)}>
                Install pages exported from another Baddiecore site.
              </p>
              <div {...stylex.attrs(common.notice)}>
                Pages are installed as drafts; nothing goes live until you publish. Pages that
                already exist here are updated, and so are the shared items they use. Missing
                templates, component types and item types are added, and existing ones are kept as
                they are.
              </div>
              <label {...stylex.attrs(common.label, styles.file)}>
                Package (.zip)
                <input
                  {...stylex.attrs(common.control, styles.fileInput)}
                  type="file"
                  accept=".zip,application/zip"
                  onChange={(e) => setFile(e.currentTarget.files?.[0])}
                />
              </label>
            </>
          }
        >
          {(installed) => (
            <div role="status">
              <p>
                Package installed as drafts. Review the pages and shared items, then publish them.
              </p>
              <ul {...stylex.attrs(styles.summary)}>
                {pages("Created", installed().created)}
                {pages("Updated", installed().updated)}
                {pages("Unchanged", installed().unchanged)}
                <Show when={installed().templates_added + installed().component_types_added}>
                  <li>
                    Added {installed().templates_added} templates and{" "}
                    {installed().component_types_added} component types
                  </li>
                </Show>
                <Show when={installed().items_created + installed().items_updated}>
                  <li>
                    Shared items: {installed().items_created} created, {installed().items_updated}{" "}
                    updated
                  </li>
                </Show>
              </ul>
            </div>
          )}
        </Show>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Package install dialog" />
        </Show>
        <div {...stylex.attrs(styles.actions)}>
          <Show
            when={!result()}
            fallback={
              <button
                {...stylex.attrs(common.button, common.primary)}
                onClick={() => dialog.close()}
              >
                Done
              </button>
            }
          >
            <button
              {...stylex.attrs(common.button)}
              disabled={busy()}
              onClick={() => dialog.close()}
            >
              Cancel
            </button>
            <button
              {...stylex.attrs(common.button, common.primary)}
              disabled={busy() || !file()}
              onClick={install}
            >
              {busy() ? "Installing…" : "Install package"}
            </button>
          </Show>
        </div>
      </dialog>
    </>
  );
}
