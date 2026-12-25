import { For, Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Audience, MemberGroup, PageSummary, ShownTo } from "../types";
import { common } from "../common.stylex";
import { audienceLabel, audienceStatus } from "../lib/fields";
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
  change: { margin: "8px 0 0", padding: "8px 10px", fontSize: 12 },
});

type Props = {
  page: Pick<PageSummary, "audience" | "published_revision">;
  liveForMembers: boolean;
};

const Lock = () => (
  <span {...stylex.attrs(styles.icon)}>
    <Icon name="lock" size={13} />
  </span>
);

/** Says that a page is not for everyone, or is about to change. Nothing for a public page. */
export function AudienceBadge(p: Props) {
  const status = () => audienceStatus(p.page, p.liveForMembers);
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

/** A lock for a row of the page tree. A page that everyone can still read has none. */
export function AudienceMark(p: Props) {
  const status = () => audienceStatus(p.page, p.liveForMembers);
  return (
    <Show when={status().key === "members"}>
      <span
        {...stylex.attrs(styles.icon, styles.mark)}
        role="img"
        aria-label={status().label}
        title={status().label}
      >
        <Icon name="lock" size={13} />
      </span>
    </Show>
  );
}

/** What publishing changes about who can read the page. */
export function AudienceChange(p: { audience: Audience; live: boolean; liveForMembers: boolean }) {
  return (
    <Show when={p.live && (p.audience !== "public") !== p.liveForMembers}>
      <p {...stylex.attrs(common.notice, common.warning, styles.change)}>
        {p.audience !== "public"
          ? `Everyone can read the live page. Once this is published, only ${p.audience === "members" ? "members" : "the groups you chose"} can.`
          : "Only members can read the live page. Once this is published, everyone can."}
      </p>
    </Show>
  );
}

/** Which groups, as checkboxes. */
function GroupChoice(p: {
  chosen: string[];
  groups: MemberGroup[];
  onChange: (chosen: string[]) => void;
}) {
  return (
    <fieldset {...stylex.attrs(styles.groups)} aria-label="Member groups">
      <For each={p.groups}>
        {(group) => (
          <label {...stylex.attrs(styles.group)}>
            <input
              type="checkbox"
              checked={p.chosen.includes(group.id)}
              onChange={(e) =>
                p.onChange(
                  e.currentTarget.checked
                    ? [...p.chosen, group.id]
                    : p.chosen.filter((id) => id !== group.id),
                )
              }
            />
            {group.name}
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
          Images and PDFs are not protected: anyone who has a file's address can open it.
        </p>
      </Show>
      <AudienceChange
        audience={p.page.audience}
        live={p.page.published_revision !== null}
        liveForMembers={p.liveForMembers}
      />
    </div>
  );
}
