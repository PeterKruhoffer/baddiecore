import { Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Person, StoredDraft } from "../types";
import { common } from "../common.stylex";
import { createAction } from "../lib/resource";
import { formatClock, formatTime, localDay } from "../lib/time";
import { ErrorAlert } from "./ErrorAlert";
import { StatusStrip } from "./StatusStrip";

const styles = stylex.create({
  badge: {
    display: "inline-flex",
    alignItems: "center",
    gap: 7,
    fontSize: 12,
    fontWeight: 600,
    minWidth: 0,
    overflowWrap: "anywhere",
  },
  initial: {
    flexShrink: 0,
    display: "inline-grid",
    placeItems: "center",
    width: 17,
    height: 17,
    fontSize: 10,
    fontWeight: 650,
    lineHeight: 1,
    backgroundColor: "var(--fill)",
    color: "var(--on-fill)",
  },
  mark: { marginLeft: 6 },
});

/** What an editor needs to know about others who have the same page or shared item open. */
export type Elsewhere = {
  /** Who has it open in another tab, also this member. */
  people: Person[];
  /** The draft that the server has now. */
  draft: StoredDraft | null;
  /** The ID of this member. */
  me: string;
  /** Opens the draft that the server has now, unless the member keeps their unsaved changes. */
  onLoad: () => Promise<void>;
};

const list = new Intl.ListFormat("en-GB");
const haveOpen = (people: Person[]) =>
  `${list.format(people.map((person) => person.name))} ${people.length === 1 ? "has" : "have"} this open`;
const initial = (people: Person[]) =>
  people.length === 1 ? [...people[0].name][0].toUpperCase() : people.length;

/** The draft that the server has now, when it is newer than the one at `revision`. */
export const newerThan = (revision: number, { draft }: Elsewhere) =>
  draft && draft.revision > revision ? draft : undefined;

/** Says who else has this open, or that this member has it open in another tab. */
export function OpenBadge(p: { elsewhere: Elsewhere }) {
  const others = () => p.elsewhere.people.filter((person) => person.id !== p.elsewhere.me);
  return (
    <span role="status">
      <Show
        when={others().length}
        fallback={
          <Show when={p.elsewhere.people.length}>
            <span {...stylex.attrs(styles.badge)}>You have this open in another tab</span>
          </Show>
        }
      >
        <span {...stylex.attrs(styles.badge)}>
          <b {...stylex.attrs(styles.initial)} aria-hidden="true">
            {initial(others())}
          </b>
          {haveOpen(others())}
        </span>
      </Show>
    </span>
  );
}

/** The initial of who has a page open, or how many do, for a row of the page tree. */
export function OpenMark(p: { people: Person[] }) {
  return (
    <Show when={p.people.length}>
      <b
        {...stylex.attrs(styles.initial, styles.mark)}
        role="img"
        aria-label={haveOpen(p.people)}
        title={haveOpen(p.people)}
      >
        {initial(p.people)}
      </b>
    </Show>
  );
}

const when = (seconds: number) =>
  localDay(new Date(seconds * 1000)) === localDay(new Date())
    ? ` at ${formatClock(seconds)}`
    : `, ${formatTime(seconds)}`;

/** Says that the draft on screen can no longer be saved, because `draft` is newer. */
export function NewerDraft(p: {
  draft: StoredDraft;
  me: string;
  /** Whether there are edits here that were not saved. */
  unsaved: boolean;
  screen: string;
  onLoad: () => Promise<void>;
}) {
  const { busy, error, run } = createAction();
  const mine = () => p.draft.edited_by?.id === p.me;
  const name = () => (mine() ? undefined : p.draft.edited_by?.name);
  return (
    <>
      <StatusStrip warning={p.unsaved}>
        <strong>
          {mine()
            ? "You saved a newer version elsewhere"
            : `${name() ?? "Someone"} saved a newer version`}
          {p.draft.edited_at ? when(p.draft.edited_at) : ""}.
        </strong>
        <span>
          {p.unsaved
            ? "Yours can no longer be saved. Copy the text you want to keep first."
            : "You have not changed anything."}
        </span>
        <button
          {...stylex.attrs(common.button)}
          disabled={busy()}
          onClick={() => void run(() => p.onLoad())}
        >
          {name() ? `Load ${name()}’s version` : "Load the newer version"}
        </button>
      </StatusStrip>
      <Show when={error()}>
        <ErrorAlert message={error()} screen={p.screen} />
      </Show>
    </>
  );
}
