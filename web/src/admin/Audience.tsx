import { Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Audience, PageSummary } from "../types";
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
    <Show when={p.live && (p.audience === "members") !== p.liveForMembers}>
      <p {...stylex.attrs(common.notice, common.warning, styles.change)}>
        {p.audience === "members"
          ? "Everyone can read the live page. Once this is published, only members can."
          : "Only members can read the live page. Once this is published, everyone can."}
      </p>
    </Show>
  );
}

export function AudienceField(
  p: Props & {
    /** Whether a site of the user's own shows the pages, instead of the built-in one. */
    ownSite: boolean;
    onChange: (audience: Audience) => void;
  },
) {
  return (
    <div {...stylex.attrs(styles.field)}>
      <label {...stylex.attrs(common.label, styles.label)}>
        Who can read this page
        <select
          {...stylex.attrs(common.control)}
          value={p.page.audience}
          onChange={(e) => p.onChange(e.currentTarget.value as Audience)}
        >
          <option value="public">{audienceLabel.public}</option>
          <option value="members">{audienceLabel.members}</option>
        </select>
      </label>
      <Show when={p.page.audience === "members"}>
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
