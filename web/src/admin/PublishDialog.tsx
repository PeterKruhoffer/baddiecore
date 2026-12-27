import { createSignal, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type {
  Audience,
  ComponentType,
  Expiry,
  Item,
  MemberGroup,
  Page,
  Schedule,
  Template,
} from "../types";
import { common } from "../common.stylex";
import { audienceLabel, pageItems } from "../lib/fields";
import { formatTime, localInputSeconds } from "../lib/time";
import { AudienceChange } from "./Audience";
import { ErrorAlert } from "./ErrorAlert";
import { NotLiveNotice } from "./ItemField";
import { MessageField } from "./MessageField";
import { editor } from "./pageEditor.stylex";
import { PlaceholderNotice } from "./PlaceholderNotice";
import { chosenSeconds, daysAhead, timeInput, WhenField } from "./WhenField";

const styles = stylex.create({
  metadata: { display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14, margin: "24px 0" },
  metadataValue: { margin: 0, overflowWrap: "anywhere" },
});

/** What was chosen in the dialog. Times are in Unix seconds. */
export type Publication = {
  mode: "publish" | "submit";
  message: string;
  /** Undefined for now, or as soon as it is approved. */
  publishAt?: number;
  /** Undefined when no expiry was chosen. */
  unpublishAt?: number;
};
export type PublishDialogControls = {
  open: (mode: Publication["mode"]) => void;
  close: () => void;
};

/** Asks when a page should go live and expire, before it is published or submitted for review. */
export function PublishDialog(p: {
  page: Page;
  /** Whether the page has changes that are saved first. */
  dirty: boolean;
  schedule?: Schedule;
  expiry?: Expiry;
  /** Who can read the live version, unless that is everyone. */
  liveAudience?: Audience;
  memberGroups: MemberGroup[];
  templates: Template[];
  componentTypes: ComponentType[];
  items: Item[];
  busy: boolean;
  error: string;
  onError: (message: string) => void;
  /** Returns whether it succeeded. The dialog stays open until it is closed through `controls`. */
  onConfirm: (publication: Publication) => Promise<boolean>;
  /** Gives the functions that open and close the dialog. */
  controls: (controls: PublishDialogControls) => void;
}) {
  let dialog!: HTMLDialogElement;
  const [mode, setMode] = createSignal<Publication["mode"]>("publish");
  const [message, setMessage] = createSignal("");
  /** The chosen times; undefined while none is. */
  const [publishAt, setPublishAt] = createSignal<string>();
  const [unpublishAt, setUnpublishAt] = createSignal<string>();
  /** The schedule that is still to come. */
  const planned = () =>
    p.schedule && !p.schedule.error && p.schedule.publish_at * 1000 > Date.now()
      ? p.schedule
      : undefined;
  /** The current expiry, if a version going live at the chosen time keeps it. */
  const keptExpiry = () => {
    const expiry = p.expiry?.unpublish_at;
    const from = localInputSeconds(publishAt() ?? "") ?? 0;
    return expiry !== undefined && expiry > from ? expiry : undefined;
  };
  untrack(() => p.controls)({
    open(value) {
      setMode(value);
      // A schedule keeps its time unless someone chooses another, so nothing goes live early.
      const { publish_at, unpublish_at } = (value === "publish" && planned()) || {};
      setPublishAt(timeInput(publish_at));
      setUnpublishAt(timeInput(unpublish_at));
      p.onError("");
      dialog.showModal();
    },
    close: () => dialog.close(),
  });
  async function confirm() {
    let at: number | undefined;
    let expiry: number | undefined;
    try {
      at = chosenSeconds(publishAt());
      expiry = chosenSeconds(unpublishAt());
    } catch (e) {
      return p.onError((e as Error).message);
    }
    if (at !== undefined && expiry !== undefined && expiry <= at)
      return p.onError("Choose an expiry after the publish time.");
    const done = await p.onConfirm({
      mode: mode(),
      message: message(),
      publishAt: at,
      unpublishAt: expiry,
    });
    if (done) setMessage("");
  }
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog)}
      aria-labelledby="publish-heading"
      onCancel={(e) => {
        if (p.busy) e.preventDefault();
      }}
    >
      <h2 id="publish-heading" {...stylex.attrs(common.heading)}>
        {mode() === "submit" ? `Submit ${p.page.title} for review?` : `Publish ${p.page.title}?`}
      </h2>
      <Show when={mode() === "submit"}>
        <MessageField value={message()} disabled={p.busy} onChange={setMessage} />
      </Show>
      <Show when={mode() === "publish" && planned()}>
        {(schedule) => (
          <p {...stylex.attrs(common.notice)} role="status">
            Now set to go live {formatTime(schedule().publish_at)}.{" "}
            {publishAt() === undefined
              ? "Publishing now replaces that."
              : "Scheduling again uses the page as it is now, with all changes."}
          </p>
        )}
      </Show>
      <WhenField
        name="publish-at"
        legend="When should it go live?"
        otherwise={mode() === "submit" ? "As soon as it is approved" : "Now"}
        label="Publish at"
        hint={
          mode() === "submit"
            ? "Approval schedules this revision for that time."
            : "This saved revision goes live then; later edits stay in the draft."
        }
        value={publishAt()}
        initial={daysAhead(1)}
        disabled={p.busy}
        onChange={(value) => {
          setPublishAt(value);
          p.onError("");
        }}
      />
      <WhenField
        name="publish-expiry"
        legend="When should it expire?"
        otherwise={keptExpiry() ? `Keep ${formatTime(keptExpiry()!)}` : "Never"}
        label="Unpublish at"
        hint="The page goes offline by itself then."
        value={unpublishAt()}
        initial={daysAhead(30)}
        disabled={p.busy}
        onChange={(value) => {
          setUnpublishAt(value);
          p.onError("");
        }}
      />
      <dl {...stylex.attrs(styles.metadata)}>
        <dt>URL</dt>
        <dd {...stylex.attrs(styles.metadataValue)}>{p.page.slug}</dd>
        <dt>Who can read it</dt>
        <dd {...stylex.attrs(styles.metadataValue)}>
          {audienceLabel(p.page.audience, p.memberGroups)}
        </dd>
        <dt>Template</dt>
        <dd {...stylex.attrs(styles.metadataValue)}>
          {p.templates.find((t) => t.id === p.page.template_id)?.name}
        </dd>
        <dt>Saved draft revision</dt>
        <dd {...stylex.attrs(styles.metadataValue)}>{p.page.revision}</dd>
        <dt>Currently live revision</dt>
        <dd {...stylex.attrs(styles.metadataValue)}>
          {p.page.published_revision ?? "Not published"}
        </dd>
      </dl>
      <AudienceChange
        audience={p.page.audience}
        isLive={p.page.published_revision !== null}
        live={p.liveAudience}
        groups={p.memberGroups}
      />
      <PlaceholderNotice components={p.page.components} componentTypes={p.componentTypes} />
      <NotLiveNotice ids={pageItems(p.page, p.templates, p.componentTypes)} items={p.items} />
      <Show when={p.dirty}>
        <p {...stylex.attrs(common.muted)}>
          Unsaved changes will be saved as a new revision first.
        </p>
      </Show>
      <div {...stylex.attrs(common.notice)}>
        <strong>This page only</strong>
        <p>
          {p.page.title} at {p.page.slug} will go live
          {mode() === "submit" ? " once approved" : ""}. Child pages will not be published.
        </p>
        <p>The page, its template and its component types are published together.</p>
      </div>
      <Show when={p.error}>
        <ErrorAlert message={p.error} screen="Page editor: publish dialog" />
      </Show>
      <div {...stylex.attrs(editor.actions, editor.dialogActions)}>
        <button {...stylex.attrs(common.button)} disabled={p.busy} onClick={() => dialog.close()}>
          Cancel
        </button>
        <button
          {...stylex.attrs(common.button, common.primary)}
          disabled={p.busy}
          onClick={() => void confirm()}
        >
          {p.busy
            ? "Working…"
            : mode() === "submit"
              ? p.dirty
                ? "Save and submit"
                : "Submit page"
              : publishAt() !== undefined
                ? p.dirty
                  ? "Save and schedule"
                  : "Schedule publication"
                : p.dirty
                  ? "Save and publish"
                  : "Publish page"}
        </button>
      </div>
    </dialog>
  );
}
