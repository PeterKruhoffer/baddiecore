import { createSignal, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type { Audience, MemberGroup } from "../types";
import { common } from "../common.stylex";
import { audienceLabel } from "../lib/fields";
import { canRead, type Visitor, visitorLabel } from "../lib/visitors";

const styles = stylex.create({
  row: { display: "flex", flexWrap: "wrap", alignItems: "center", gap: "6px 12px" },
  label: { display: "flex", alignItems: "center", gap: 8, fontSize: 13, whiteSpace: "nowrap" },
  select: { width: "auto", maxWidth: 220, padding: "7px 8px" },
  groups: {
    display: "flex",
    flexWrap: "wrap",
    gap: "4px 12px",
    borderWidth: 0,
    padding: 0,
    margin: 0,
  },
  closed: { gridArea: "1 / 1", padding: 24, lineHeight: 1.5 },
  closedTitle: { fontSize: 16, fontWeight: 650, margin: "0 0 6px" },
});

/**
 * Whom to see a page as. Naming no visitor shows every version, where `all` offers that.
 * Someone can be in several groups, so those have boxes to tick.
 */
export function VisitorChoice(p: {
  visitor?: Visitor;
  groups: MemberGroup[];
  /** Offers to see what every visitor gets, for the canvas. */
  all?: boolean;
  disabled?: boolean;
  onChange: (visitor?: Visitor) => void;
}) {
  const chosen = () => (typeof p.visitor === "object" ? p.visitor.groups : []);
  const [several, setSeveral] = createSignal(untrack(() => chosen().length > 1));
  const isSeveral = () => chosen().length > 1 || (several() && typeof p.visitor === "object");
  const value = () =>
    !p.visitor
      ? "all"
      : p.visitor === "guests"
        ? "guests"
        : isSeveral()
          ? "several"
          : chosen().length
            ? `group:${chosen()[0]}`
            : "member";
  function choose(value: string) {
    setSeveral(value === "several");
    if (value === "all") return p.onChange();
    if (value === "guests") return p.onChange("guests");
    if (value === "several") return p.onChange({ groups: chosen() });
    p.onChange({ groups: value === "member" ? [] : [value.slice("group:".length)] });
  }
  return (
    <div {...stylex.attrs(styles.row)}>
      <label {...stylex.attrs(styles.label)}>
        Preview as
        <select
          {...stylex.attrs(common.control, styles.select)}
          disabled={p.disabled}
          onChange={(e) => choose(e.currentTarget.value)}
        >
          <Show when={p.all}>
            <option value="all" selected={value() === "all"}>
              All versions
            </option>
          </Show>
          <option value="guests" selected={value() === "guests"}>
            Not signed in
          </option>
          <option value="member" selected={value() === "member"}>
            {p.groups.length ? "Member in no group" : "Member"}
          </option>
          <For each={p.groups}>
            {(group) => (
              <option value={`group:${group.id}`} selected={value() === `group:${group.id}`}>
                {group.name}
              </option>
            )}
          </For>
          <Show when={p.groups.length > 1}>
            <option value="several" selected={value() === "several"}>
              Several groups…
            </option>
          </Show>
        </select>
      </label>
      <Show when={isSeveral()}>
        <fieldset {...stylex.attrs(styles.groups)} aria-label="Groups of the visitor">
          <For each={p.groups}>
            {(group) => (
              <label {...stylex.attrs(styles.label)}>
                <input
                  type="checkbox"
                  disabled={p.disabled}
                  checked={chosen().includes(group.id)}
                  onChange={(e) =>
                    p.onChange({
                      groups: e.currentTarget.checked
                        ? [...chosen(), group.id]
                        : chosen().filter((id) => id !== group.id),
                    })
                  }
                />
                {group.name}
              </label>
            )}
          </For>
        </fieldset>
      </Show>
    </div>
  );
}

/** The page as `visitor` gets it, or that they do not get it. */
export function ForVisitor(p: {
  /** Undefined while nobody is chosen, so that everything shows. */
  visitor?: Visitor;
  audience: Audience;
  groups: MemberGroup[];
  children: JSX.Element;
}) {
  return (
    <Show when={p.visitor && !canRead(p.visitor, p.audience) && p.visitor} fallback={p.children}>
      {(visitor) => (
        <div {...stylex.attrs(styles.closed)} role="status">
          <p {...stylex.attrs(styles.closedTitle)}>
            This page is not for {visitorLabel(visitor(), p.groups)}
          </p>
          <span {...stylex.attrs(common.muted)}>
            Who can read it: {audienceLabel(p.audience, p.groups)}
          </span>
        </div>
      )}
    </Show>
  );
}
