import { createSignal, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Media, PageSummary } from "../types";
import { common } from "../common.stylex";
import { LinkForm, type Link } from "./LinkForm";

/** Asks where a link in the text of the app's page leads. */
export function LinkDialog(p: {
  pages: PageSummary[];
  media: Media[];
  onMediaUploaded: () => Promise<void>;
  /** The new link, null to remove it, or nothing to leave the text as it was. */
  onAnswer: (link?: Link | null) => void;
  /** Gives the function that opens the dialog for a link, or for a new one without it. */
  controls: (open: (link?: Link) => void) => void;
}) {
  let dialog!: HTMLDialogElement;
  const [asked, setAsked] = createSignal<{ link?: Link }>();
  let answer: Link | null | undefined;
  untrack(() => p.controls)((link) => {
    setAsked({ link });
    dialog.showModal();
  });
  function close(link?: Link | null) {
    answer = link;
    dialog.close();
  }
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog)}
      aria-label="Edit link"
      onClose={() => {
        setAsked();
        p.onAnswer(answer);
        answer = undefined;
      }}
    >
      <Show when={asked()}>
        {(open) => (
          <LinkForm
            link={open().link}
            pages={p.pages}
            media={p.media}
            onMediaUploaded={p.onMediaUploaded}
            onApply={close}
            onRemove={() => close(null)}
            onCancel={() => close()}
          />
        )}
      </Show>
    </dialog>
  );
}
