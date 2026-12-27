import { createMemo } from "solid-js";
import type { Component, ComponentType } from "../types";
import { type Place, placeKey } from "../lib/components";
import { Picker } from "./Picker";

/** Below a component or inside it, in the region with a key, or without either anywhere on the page. */
export type AddAt = { place?: string; after?: string };

/** The dialog that chooses a component type to add, from those that its places allow. */
export function AddComponent(p: {
  /** Where to add, or undefined while closed. */
  at?: AddAt;
  components: Component[];
  componentTypes: ComponentType[];
  /** Every region on the page. */
  places: Place[];
  onAdd: (place: Place, typeId: string, after?: string) => void;
  onClose: () => void;
}) {
  const offered = createMemo(() => {
    const to = p.at;
    if (!to) return [];
    if (to.place) return p.places.filter(({ key }) => key === to.place);
    const after = p.components.find((b) => b.id === to.after);
    if (!after) return p.places.filter(({ parent }) => !parent);
    const own = placeKey(after);
    return p.places.filter(({ key, parent }) => key === own || parent === after.id);
  });
  /** What can be added there: each component once for every place that allows it. */
  const additions = createMemo(() =>
    offered().flatMap((place) => {
      // Only the component's own region puts the new one below it; its others are inside it.
      const after = p.at?.after !== place.parent ? p.at?.after : undefined;
      return p.componentTypes
        .filter((c) => place.region.allowed_component_types.includes(c.id))
        .map((c) => ({
          id: JSON.stringify([place.key, c.id]),
          title: c.name,
          detail: c.description,
          group: after ? "Below the selected component" : `At the end of ${place.label}`,
          add: () => p.onAdd(place, c.id, after),
        }));
    }),
  );
  return (
    <Picker
      title="Add a component"
      searchLabel="Search components"
      empty="No component is allowed here."
      choices={additions()}
      open={!!p.at}
      onChoose={([id]) =>
        additions()
          .find((addition) => addition.id === id)
          ?.add()
      }
      onClose={() => p.onClose()}
    />
  );
}
