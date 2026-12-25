import type { Component, ComponentType, Region, Template } from "../types";

/** How deep components nest, counting one placed directly on the page. The server's MAX_LEVELS. */
const MAX_LEVELS = 5;

/** A region on one page: the template's, or one inside a component. */
export interface Place {
  key: string;
  /** The component the region is in. */
  parent?: string;
  region: Region;
  /** How deep a component in it is. */
  level: number;
  label: string;
}

/** Tells apart regions of the same name in different components. */
export const placeKey = ({ parent, region }: Pick<Component, "parent" | "region">) =>
  JSON.stringify([parent ?? null, region]);

/** The components in one region of the page or of `parent`, in order. */
export const componentsIn = (components: Component[], region: string, parent?: string) =>
  components.filter((c) => c.region === region && c.parent === parent);

/** The same for all versions of one component. */
export const versionsOf = (component: Component) => component.version_of ?? component.id;

/** Whether other visitors get another version of a component. */
export const hasVersions = (component: Component, components: Component[]) =>
  components.some((c) => c.id !== component.id && versionsOf(c) === versionsOf(component));

/** Whether the versions above a component take every visitor it is for, so that nobody gets it. */
export function neverShown(component: Component, components: Component[]) {
  const versions = components.filter((c) => versionsOf(c) === versionsOf(component));
  const above = versions
    .slice(
      0,
      versions.findIndex((c) => c.id === component.id),
    )
    .filter((c) => !c.hidden)
    .map((c) => c.shown_to);
  const takes = (who: "guests" | "members") => above.some((to) => !to || to === who);
  const to = component.shown_to;
  if (!to) return takes("guests") && takes("members");
  if (typeof to === "string") return takes(to);
  return (
    to.groups.length > 0 &&
    (takes("members") ||
      to.groups.every((id) => above.some((a) => typeof a === "object" && a?.groups.includes(id))))
  );
}

/** How many components a region holds. A visitor gets one of the versions, so they count as one. */
export const countIn = (components: Component[], region: string, parent?: string) =>
  new Set(componentsIn(components, region, parent).map(versionsOf)).size;

/** Every region on the page that can hold components, each before those inside its components. */
export function placesOf(
  components: Component[],
  template: Template | undefined,
  componentTypes: ComponentType[],
): Place[] {
  const inside = (regions: Region[], level: number, parent?: Component, name = ""): Place[] =>
    level > MAX_LEVELS
      ? []
      : regions.flatMap((region) => [
          {
            key: placeKey({ parent: parent?.id, region: region.name }),
            parent: parent?.id,
            region,
            level,
            label: name + region.name,
          },
          ...componentsIn(components, region.name, parent?.id).flatMap((component) => {
            const type = componentTypes.find((c) => c.id === component.type_id);
            return inside(type?.regions ?? [], level + 1, component, `${type?.name} · `);
          }),
        ]);
  return inside(template?.regions ?? [], 1);
}

/** `components` without those that `remove` picks and everything inside them. */
export function without(components: Component[], remove: (c: Component) => boolean): Component[] {
  const kept = components.filter((c) => !remove(c));
  const removed = new Set(components.filter(remove).map((c) => c.id));
  const orphaned = (c: Component) => c.parent !== undefined && removed.has(c.parent);
  return kept.some(orphaned) ? without(components, (c) => removed.has(c.id) || orphaned(c)) : kept;
}

/** How many levels a component takes up: one, and those of what is inside it. */
const levels = (components: Component[], id: string): number =>
  1 +
  Math.max(0, ...components.filter((c) => c.parent === id).map((c) => levels(components, c.id)));

/** The places a component may move to: its own, and others that allow it and have room. */
export function placesFor(component: Component, components: Component[], places: Place[]) {
  const outside = new Set(without(components, (c) => c.id === component.id).map((c) => c.id));
  const own = placeKey(component);
  const extra = levels(components, component.id) - 1;
  // The server keeps versions together: one that moved alone would be refused with the next save.
  const alone = !hasVersions(component, components);
  return places.filter(
    ({ key, parent, region, level }) =>
      key === own ||
      (alone &&
        region.allowed_component_types.includes(component.type_id) &&
        (parent === undefined || outside.has(parent)) &&
        level + extra <= MAX_LEVELS &&
        countIn(components, region.name, parent) < region.max_components),
  );
}

/** Whether one more component fits beside `component`. */
export const hasRoom = (
  component: Component | undefined,
  components: Component[],
  places: Place[],
) => {
  const place = component && places.find(({ key }) => key === placeKey(component));
  return (
    !!place && countIn(components, place.region.name, place.parent) < place.region.max_components
  );
};
