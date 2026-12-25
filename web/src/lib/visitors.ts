import type { Audience, Component, MemberGroup } from "../types";
import { versionsOf, without } from "./components.ts";
import { groupNames } from "./fields.ts";

/** Whom a preview is for: someone who is not signed in, or a member of these groups or of none. */
export type Visitor = "guests" | { groups: string[] };

const isIn = (visitor: Visitor, groups: string[]) =>
  visitor !== "guests" && groups.some((id) => visitor.groups.includes(id));

export const canRead = (visitor: Visitor, audience: Audience) =>
  audience === "public" ||
  (audience === "members" ? visitor !== "guests" : isIn(visitor, audience.groups));

/** Someone who can read the page, to start with. */
export const readerOf = (audience: Audience): Visitor =>
  audience === "public"
    ? "guests"
    : { groups: audience === "members" ? [] : audience.groups.slice(0, 1) };

/** The components that a visitor gets, as the server's `Page::keep_for` picks them. */
export function seenBy(visitor: Visitor, components: Component[]): Component[] {
  const versions = new Set<string>();
  const published = without(components, (c) => c.hidden === true);
  const kept = published.filter((component) => {
    const to = component.shown_to;
    const isFor =
      !to ||
      (typeof to === "object"
        ? isIn(visitor, to.groups)
        : (to === "guests") === (visitor === "guests"));
    if (!isFor || versions.has(versionsOf(component))) return false;
    versions.add(versionsOf(component));
    return true;
  });
  const ids = new Set(kept.map((c) => c.id));
  return without(published, (c) => !ids.has(c.id));
}

const groupsOf = (to: Component["shown_to"]) => (typeof to === "object" ? (to?.groups ?? []) : []);

/** Someone who gets one of these components: `now`, if they do. Undefined when nobody does. */
export function visitorWith(
  ids: string[],
  components: Component[],
  audience: Audience,
  now: Visitor,
): Visitor | undefined {
  const gets = (visitor: Visitor) =>
    canRead(visitor, audience) && seenBy(visitor, components).some((c) => ids.includes(c.id));
  const groups = [
    ...new Set([
      ...(typeof audience === "object" ? audience.groups : []),
      ...components.flatMap((c) => groupsOf(c.shown_to)),
    ]),
  ];
  const simple: Visitor[] = [
    now,
    "guests",
    { groups: [] },
    ...groups.map((group) => ({ groups: [group] })),
  ];
  const found = simple.find(gets);
  if (found) return found;
  // Otherwise it takes several groups, and none that gets a version above this one, or above
  // one that it is inside.
  for (const id of ids) {
    const taken = new Set<string>();
    let at = components.find((c) => c.id === id);
    while (at) {
      const { id, parent } = at;
      const versions = versionsOf(at);
      for (const above of components.slice(
        0,
        components.findIndex((c) => c.id === id),
      ))
        if (!above.hidden && versionsOf(above) === versions)
          for (const group of groupsOf(above.shown_to)) taken.add(group);
      at = components.find((c) => c.id === parent);
    }
    let needed = groups.filter((group) => !taken.has(group));
    if (!gets({ groups: needed })) continue;
    for (const group of needed) {
      const fewer = needed.filter((other) => other !== group);
      if (gets({ groups: fewer })) needed = fewer;
    }
    return { groups: needed };
  }
}

/** Whether some components of a page are not for every visitor. Of several versions, each gets one. */
export const isPersonalized = (components: Component[]) =>
  components.some((c) => !!c.shown_to || !!c.version_of);

export const visitorLabel = (visitor: Visitor, groups: MemberGroup[]) =>
  visitor === "guests"
    ? "visitors who are not signed in"
    : visitor.groups.length
      ? `members of ${groupNames(visitor.groups, groups)}`
      : "members in no group";

/** The query of a request for a preview, with the visitor if there is one. */
export function previewQuery(visitor?: Visitor, more: Record<string, string> = {}) {
  const query = new URLSearchParams(more);
  if (visitor) query.set("audience", visitor === "guests" ? "public" : "members");
  if (visitor && visitor !== "guests" && visitor.groups.length)
    query.set("groups", visitor.groups.join(","));
  return query.size ? `?${query}` : "";
}
