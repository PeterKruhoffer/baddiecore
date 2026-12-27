import { createSignal, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Expiry } from "../types";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { editor } from "./pageEditor.stylex";
import { chosenSeconds, daysAhead, timeInput, WhenField } from "./WhenField";

export type UnpublishDialogControls = { open: () => void; close: () => void };

/** Asks whether a live page should go offline now or at a time. */
export function UnpublishDialog(p: {
  title: string;
  expiry?: Expiry;
  /** Whether the member may postpone or remove an expiry. */
  canPostpone: boolean;
  busy: boolean;
  error: string;
  onError: (message: string) => void;
  /** Takes the page offline at a time in Unix seconds, or now without one. */
  onConfirm: (at?: number) => Promise<void>;
  /** Gives the functions that open and close the dialog. */
  controls: (controls: UnpublishDialogControls) => void;
}) {
  let dialog!: HTMLDialogElement;
  /** The chosen time; undefined while none is. */
  const [at, setAt] = createSignal<string>();
  untrack(() => p.controls)({
    open() {
      setAt(timeInput(p.expiry?.unpublish_at));
      p.onError("");
      dialog.showModal();
    },
    close: () => dialog.close(),
  });
  function confirm() {
    let seconds: number | undefined;
    try {
      seconds = chosenSeconds(at());
    } catch (e) {
      return p.onError((e as Error).message);
    }
    void p.onConfirm(seconds);
  }
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog)}
      aria-labelledby="unpublish-heading"
      onCancel={(e) => {
        if (p.busy) e.preventDefault();
      }}
    >
      <h2 id="unpublish-heading" {...stylex.attrs(common.heading)}>
        Unpublish {p.title}?
      </h2>
      <WhenField
        name="unpublish-at"
        legend="When should it go offline?"
        otherwise="Now"
        label="Unpublish at"
        hint={
          p.expiry && !p.canPostpone
            ? "You can bring the expiry forward. Only administrators and reviewers can postpone or remove it."
            : "The page expires then and goes offline by itself."
        }
        value={at()}
        initial={daysAhead(30)}
        disabled={p.busy}
        onChange={(value) => {
          setAt(value);
          p.onError("");
        }}
      />
      <div {...stylex.attrs(common.notice)}>
        <p>
          {p.title} and its aliases go offline{" "}
          {at() === undefined
            ? "now. Any scheduled publication is cancelled."
            : "at that time. Any scheduled publication stays."}
        </p>
        <p>The draft is kept, so you can publish it again later. Child pages stay published.</p>
      </div>
      <Show when={p.error}>
        <ErrorAlert message={p.error} screen="Page editor: unpublish dialog" />
      </Show>
      <div {...stylex.attrs(editor.actions, editor.dialogActions)}>
        <button {...stylex.attrs(common.button)} disabled={p.busy} onClick={() => dialog.close()}>
          Cancel
        </button>
        <button
          {...stylex.attrs(common.button, at() === undefined ? common.danger : common.primary)}
          disabled={p.busy}
          onClick={confirm}
        >
          {p.busy ? "Working…" : at() === undefined ? "Unpublish page" : "Set expiry"}
        </button>
      </div>
    </dialog>
  );
}
