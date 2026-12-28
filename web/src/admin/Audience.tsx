import { createSignal, For, onSettled, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Audience, Media, MemberGroup, PageSummary, ShownTo } from "../types";
import { common } from "../common.stylex";
import { audienceLabel, audienceStatus, isWithin, sameAudience, whoCan } from "../lib/fields";
import { api } from "../lib/api";
import { createAction } from "../lib/resource";
import { ErrorAlert } from "./ErrorAlert";
import { Icon } from "./Icon";

const styles = stylex.create({
  badge: {
    display: "inline-flex",
    alignItems: "center",
    gap: 5,
    maxWidth: "100%",
    whiteSpace: "normal",
    backgroundColor: "var(--quiet-wash)",
    color: "var(--quiet-ink)",
  },
  icon: { display: "inline-grid", flexShrink: 0, width: 13, height: 13 },
  mark: { marginLeft: 6, verticalAlign: "-2px", color: "var(--icon, var(--muted))" },
  field: {
    backgroundColor: "var(--paper)",
    padding: 14,
    borderRadius: "var(--radius)",
    marginBottom: 20,
  },
  label: { marginTop: 0 },
  help: { fontSize: 12, lineHeight: 1.45, color: "var(--muted)", margin: "8px 0 0" },
  groups: { borderWidth: 0, padding: 0, margin: "10px 0 0", display: "grid", gap: 6 },
  group: { display: "flex", alignItems: "center", gap: 8, fontSize: 13 },
  shownTo: { marginBottom: 18 },
  addVersion: { marginTop: 10 },
  actions: {
    display: "flex",
    justifyContent: "flex-end",
    gap: 8,
    marginTop: 22,
  },
  change: { margin: "8px 0 0", padding: "8px 10px", fontSize: 12 },
});

type Props = {
  page: Pick<PageSummary, "audience" | "published_revision">;
  /** Who can read the live version. Missing means everyone, or that there is none. */
  live?: Audience;
};
type MarkProps = Props & {
  /** Whether some components of a page for everyone are for certain visitors only. */
  personalized?: boolean;
};

const Lock = () => (
  <span {...stylex.attrs(styles.icon)}>
    <Icon name="lock" size={13} />
  </span>
);

/** Says that a page is not for everyone, or is about to change. Nothing for a public page. */
export function AudienceBadge(p: MarkProps) {
  const status = () => audienceStatus(p.page, p.live, p.personalized);
  return (
    <Show when={status().key !== "public"}>
      <span
        {...stylex.attrs(common.badge, status().key === "open" ? common.warning : styles.badge)}
        data-audience={status().key}
      >
        <Show when={status().key === "members"}>
          <Lock />
        </Show>
        {status().label}
      </span>
    </Show>
  );
}

/** A lock for a row of the page tree, or people when only parts of the page are closed. */
export function AudienceMark(p: MarkProps) {
  const status = () => audienceStatus(p.page, p.live, p.personalized);
  return (
    <Show when={status().key === "members" || status().key === "parts"}>
      <span
        {...stylex.attrs(styles.icon, styles.mark)}
        role="img"
        aria-label={status().label}
        title={status().label}
      >
        <Icon name={status().key === "parts" ? "people" : "lock"} size={13} />
      </span>
    </Show>
  );
}

/** What publishing changes about who can read the page. */
export function AudienceChange(p: {
  audience: Audience;
  isLive: boolean;
  /** Who can read the live version. Missing means everyone. */
  live?: Audience;
  groups: MemberGroup[];
}) {
  const live = () => p.live ?? "public";
  const now = () => whoCan(live(), p.groups, "public");
  return (
    <Show when={p.isLive && !sameAudience(p.audience, live())}>
      <p {...stylex.attrs(common.notice, common.warning, styles.change)}>
        {now().charAt(0).toUpperCase() + now().slice(1)} can read the live page. Once this is
        published, {whoCan(p.audience, p.groups, live())} can.
      </p>
    </Show>
  );
}

/** Which groups, as checkboxes. */
function GroupChoice(p: {
  chosen: string[];
  groups: MemberGroup[];
  /** Whether a group can be added. Without it, each can. */
  canAdd?: (id: string) => boolean;
  onChange: (chosen: string[]) => void;
}) {
  return (
    <fieldset {...stylex.attrs(styles.groups)} aria-label="Member groups">
      <For each={p.groups} keyed={(group) => group.id}>
        {(group) => (
          <label {...stylex.attrs(styles.group)}>
            <input
              type="checkbox"
              checked={p.chosen.includes(group().id)}
              disabled={!p.chosen.includes(group().id) && p.canAdd?.(group().id) === false}
              onChange={(e) =>
                p.onChange(
                  e.currentTarget.checked
                    ? [...p.chosen, group().id]
                    : p.chosen.filter((id) => id !== group().id),
                )
              }
            />
            {group().name}
          </label>
        )}
      </For>
      <Show when={!p.chosen.length}>
        <p {...stylex.attrs(styles.help)}>Choose at least one group.</p>
      </Show>
    </fieldset>
  );
}

const choiceOf = (value: Audience | ShownTo | null | undefined) =>
  !value ? "everyone" : typeof value === "string" ? value : "groups";

/** Who sees one component, and which other versions of it there are. */
export function ShownToField(p: {
  /** Null after a save that opened it to everyone. */
  shownTo?: ShownTo | null;
  groups: MemberGroup[];
  /** Whether the component has other versions. */
  versions: boolean;
  /** Whether the versions above it leave no visitor for this one. */
  never: boolean;
  onChange: (shownTo?: ShownTo) => void;
  /** Adds a version for other visitors, if there is one component to copy. */
  onAddVersion: () => void;
}) {
  const groups = () => (p.shownTo && typeof p.shownTo === "object" ? p.shownTo.groups : undefined);
  return (
    <div {...stylex.attrs(styles.shownTo)}>
      <label {...stylex.attrs(common.label, styles.label)}>
        {p.versions ? "Who sees this version" : "Who sees this component"}
        <select
          {...stylex.attrs(common.control)}
          value={choiceOf(p.shownTo)}
          onChange={(e) => {
            const value = e.currentTarget.value;
            p.onChange(
              value === "everyone"
                ? undefined
                : value === "groups"
                  ? { groups: [] }
                  : (value as "guests" | "members"),
            );
          }}
        >
          <option value="everyone">{p.versions ? "Everyone else" : "Everyone"}</option>
          <option value="guests">Visitors who are not signed in</option>
          <option value="members">All members</option>
          <Show when={p.groups.length || groups()}>
            <option value="groups">Certain member groups</option>
          </Show>
        </select>
      </label>
      <Show when={groups()}>
        {(chosen) => (
          <GroupChoice
            chosen={chosen()}
            groups={p.groups}
            onChange={(groups) => p.onChange({ groups })}
          />
        )}
      </Show>
      <Show when={p.versions}>
        <p {...stylex.attrs(styles.help)}>
          A visitor gets the first version that is for them, from the top.
        </p>
      </Show>
      <Show when={p.never}>
        <p {...stylex.attrs(common.notice, common.warning, styles.change)}>
          Nobody gets this version, because a version above it is for the same visitors. Move this
          one up, or choose other visitors.
        </p>
      </Show>
      <button
        {...stylex.attrs(common.button, styles.addVersion)}
        type="button"
        onClick={() => p.onAddVersion()}
      >
        Add a version for other visitors
      </button>
    </div>
  );
}

type FileAudienceProps = {
  groups: MemberGroup[];
  /** Whether the member may open a PDF to more people. Editors may only close one. */
  canOpen: boolean;
  onSaved: (file: Media) => void;
  onClose: () => void;
};

/** Asks who can open one or more PDFs, and saves the answer for each. */
export function FileAudience(
  p: FileAudienceProps & {
    /** The files to ask about, or undefined while closed. */
    files?: Media[];
  },
) {
  return <Show when={p.files}>{(files) => <AskAudience {...p} files={files()} />}</Show>;
}

function AskAudience(p: FileAudienceProps & { files: Media[] }) {
  let dialog!: HTMLDialogElement;
  const [chosen, setChosen] = createSignal<Audience>(
    untrack(() => p.files[0]?.audience ?? "public"),
  );
  const { busy, error, run } = createAction();
  onSettled(() => dialog.showModal());
  const groups = () => {
    const audience = chosen();
    return typeof audience === "object" ? audience.groups : undefined;
  };
  const allowed = (audience: Audience) =>
    p.canOpen || p.files.every((file) => isWithin(audience, file.audience ?? "public"));
  async function save() {
    const saved = await run(async () => {
      for (const file of p.files) p.onSaved(await api.updateMedia(file.id, { audience: chosen() }));
    });
    if (saved) dialog.close();
  }
  return (
    <dialog
      ref={(element) => {
        dialog = element;
      }}
      {...stylex.attrs(common.dialog)}
      aria-label="Who can open this file"
      onClose={() => p.onClose()}
    >
      <label {...stylex.attrs(common.label, styles.label)}>
        Who can open {p.files.length === 1 ? p.files[0].filename : `these ${p.files.length} PDFs`}
        <select
          {...stylex.attrs(common.control)}
          value={choiceOf(chosen())}
          onChange={(e) => {
            const value = e.currentTarget.value;
            setChosen(value === "groups" ? { groups: [] } : (value as "public" | "members"));
          }}
        >
          <option value="public" disabled={!allowed("public")}>
            {audienceLabel("public")}
          </option>
          <option value="members" disabled={!allowed("members")}>
            {audienceLabel("members")}
          </option>
          <Show when={p.groups.length || groups()}>
            <option value="groups">Certain member groups</option>
          </Show>
        </select>
      </label>
      <Show when={groups()}>
        {(ids) => (
          <GroupChoice
            chosen={ids()}
            groups={p.groups}
            canAdd={(id) => allowed({ groups: [id] })}
            onChange={(groups) => setChosen({ groups })}
          />
        )}
      </Show>
      <Show when={!allowed("public")}>
        <p {...stylex.attrs(styles.help)}>
          Only reviewers and administrators can open a PDF to more people. Ask one of them.
        </p>
      </Show>
      <p {...stylex.attrs(styles.help)}>
        <Show
          when={chosen() !== "public"}
          fallback="Anyone who has the file's address can open it."
        >
          The file leaves its public address as soon as you save. Your site checks the sign-in and
          passes the file on. Browsers and other servers that already have a copy can keep it for up
          to a year.
        </Show>
      </p>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Media library: who can open" />
      </Show>
      <div {...stylex.attrs(styles.actions)}>
        <button
          {...stylex.attrs(common.button)}
          type="button"
          disabled={busy()}
          onClick={() => dialog.close()}
        >
          Cancel
        </button>
        <button
          {...stylex.attrs(common.button, common.primary)}
          type="button"
          disabled={busy() || groups()?.length === 0 || !allowed(chosen())}
          onClick={() => void save()}
        >
          {busy() ? "Saving…" : "Save"}
        </button>
      </div>
    </dialog>
  );
}

export function AudienceField(
  p: Props & {
    groups: MemberGroup[];
    /** Whether a site of the user's own shows the pages, instead of the built-in one. */
    ownSite: boolean;
    onChange: (audience: Audience) => void;
  },
) {
  const chosen = () => (typeof p.page.audience === "object" ? p.page.audience.groups : undefined);
  return (
    <div {...stylex.attrs(styles.field)}>
      <label {...stylex.attrs(common.label, styles.label)}>
        Who can read this page
        <select
          {...stylex.attrs(common.control)}
          value={choiceOf(p.page.audience)}
          onChange={(e) => {
            const value = e.currentTarget.value;
            p.onChange(value === "groups" ? { groups: [] } : (value as "public" | "members"));
          }}
        >
          <option value="public">{audienceLabel("public")}</option>
          <option value="members">{audienceLabel("members")}</option>
          <Show when={p.groups.length || chosen()}>
            <option value="groups">Certain member groups</option>
          </Show>
        </select>
      </label>
      <Show when={chosen()}>
        {(ids) => (
          <GroupChoice
            chosen={ids()}
            groups={p.groups}
            onChange={(groups) => p.onChange({ groups })}
          />
        )}
      </Show>
      <Show when={p.page.audience !== "public"}>
        <p {...stylex.attrs(styles.help)}>
          {p.ownSite
            ? "Your site has to check that a visitor is signed in before it shows this page."
            : "The built-in site has no sign-in for members, so nobody can open this page there."}{" "}
          Files are separate: anyone who has the address of an image or PDF can open it, unless you
          set a PDF to members only in Media.
        </p>
      </Show>
      <AudienceChange
        audience={p.page.audience}
        isLive={p.page.published_revision !== null}
        live={p.live}
        groups={p.groups}
      />
    </div>
  );
}
