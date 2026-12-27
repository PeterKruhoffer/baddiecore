import { createMemo } from "solid-js";
import type { Component, ComponentType, FieldValue } from "../types";
import {
  componentsIn,
  countIn,
  hasRoom,
  hasVersions,
  type Place,
  placeKey,
  placesFor,
  placesOf,
  versionsOf,
  without,
} from "../lib/components";
import { emptyFields, secondHalf, setField, starterFields } from "../lib/fields";
import type { PageDraft } from "./pageDraft";

/** Adds, changes, moves and removes the components of a page's draft. */
export function createComponentEdits(
  { draft, template, update, startStep }: PageDraft,
  editor: {
    componentTypes: () => ComponentType[];
    /** Whether someone edits on the app's own page, where a new component starts with some text. */
    onPage: () => boolean;
    onSelect: (id?: string) => void;
    /** Says why a component cannot go there, or "" after an edit that could be made. */
    onError: (message: string) => void;
  },
) {
  /** Every region on the page, with those inside its components. */
  const places = createMemo(() =>
    placesOf(draft().components, template(), editor.componentTypes()),
  );
  function change(id: string, changes: Partial<Component>) {
    update({
      ...draft(),
      components: draft().components.map((c) => (c.id === id ? { ...c, ...changes } : c)),
    });
  }
  function changeField(id: string, name: string, value: FieldValue | undefined) {
    update({
      ...draft(),
      components: draft().components.map((b) =>
        b.id === id ? { ...b, fields: setField(b.fields, name, value) } : b,
      ),
    });
  }
  /** Adds a component below `after`, or last in the place, and returns its ID when it fits. */
  function add({ region, parent }: Place, id: string, after?: string) {
    if (countIn(draft().components, region.name, parent) >= region.max_components) {
      editor.onError(`${region.name} allows up to ${region.max_components} components.`);
      return;
    }
    const def = editor.componentTypes().find((c) => c.id === id);
    if (!def || !region.allowed_component_types.includes(id)) {
      editor.onError("That component is not allowed in this region.");
      return;
    }
    const component: Component = {
      id: crypto.randomUUID(),
      type_id: id,
      region: region.name,
      ...(parent && { parent }),
      fields: editor.onPage() ? starterFields(def.fields) : emptyFields(def.fields),
    };
    const list = [...draft().components];
    const at = list.findIndex((b) => b.id === after);
    list.splice(at < 0 ? list.length : at + 1, 0, component);
    update({ ...draft(), components: list });
    editor.onSelect(component.id);
    editor.onError("");
    return component.id;
  }
  /**
   * Adds a copy for members, above the versions for all members and everyone else, which would
   * otherwise take the visitors of any group that the editor chooses for it.
   */
  function addVersion(id: string) {
    startStep(); // its own step to undo
    const copy = crypto.randomUUID();
    const list = [...draft().components];
    const component = list.find((c) => c.id === id);
    if (!component) return;
    const version_of = versionsOf(component);
    const same = list.filter((c) => versionsOf(c) === version_of);
    const below = same.find((c) => !c.shown_to || c.shown_to === "members");
    const at = below ? list.indexOf(below) : list.indexOf(same[same.length - 1]) + 1;
    list.splice(at, 0, { ...component, id: copy, shown_to: "members", version_of });
    update({ ...draft(), components: list });
    editor.onSelect(copy);
    editor.onError("");
  }
  /** Puts the second part of a component's rich text in a component of its own below it. */
  function split(id: string, field: string, [before, after]: [string, string]) {
    const component = draft().components.find((b) => b.id === id);
    const def = editor.componentTypes().find((c) => c.id === component?.type_id);
    if (!component || !def || !hasRoom(component, draft().components, places())) return;
    startStep(); // its own step to undo
    update({
      ...draft(),
      components: draft().components.flatMap((b) =>
        b !== component
          ? [b]
          : [
              { ...b, fields: { ...b.fields, [field]: before } },
              {
                ...b,
                id: crypto.randomUUID(),
                // As another version, visitors would never get it beside the first part.
                version_of: undefined,
                fields: secondHalf(def.fields, b.fields, field, after),
              },
            ],
      ),
    });
    // The upper one stays selected, so what is added next lands in between.
    editor.onSelect(id);
    editor.onError("");
  }
  /** Swaps a component with the one `delta` places further in its region. */
  function move(id: string, delta: number) {
    const component = draft().components.find((b) => b.id === id);
    if (!component) return;
    const own = placeKey(component);
    const indexes = draft()
        .components.map((b, i) => (placeKey(b) === own ? i : -1))
        .filter((i) => i >= 0),
      at = indexes.findIndex((i) => draft().components[i].id === id),
      swap = indexes[at + delta];
    if (swap === undefined) return;
    const copy = [...draft().components],
      from = indexes[at];
    [copy[from], copy[swap]] = [copy[swap], copy[from]];
    update({ ...draft(), components: copy });
  }
  /** Puts a dragged component before or after another one, or last in the region with a key. */
  function drop(id: string, to: { target: string; after: boolean } | { region: string }) {
    const component = draft().components.find((b) => b.id === id);
    const target = "target" in to && draft().components.find((b) => b.id === to.target);
    const key = "region" in to ? to.region : target && placeKey(target);
    if (!component || !key || (target && target.id === id)) return;
    const place = placesFor(component, draft().components, places()).find((x) => x.key === key);
    if (!place) {
      const label = places().find((x) => x.key === key)?.label ?? "that region";
      return editor.onError(
        hasVersions(component, draft().components)
          ? "That component has versions for other visitors, and they all stay in the same region."
          : `That component is not allowed in ${label}, or ${label} is full or too deep.`,
      );
    }
    const { parent: _, ...moved } = component;
    const list = draft().components.filter((b) => b.id !== id);
    const at =
      "target" in to ? list.findIndex((b) => b.id === to.target) + (to.after ? 1 : 0) : list.length;
    list.splice(at, 0, {
      ...moved,
      region: place.region.name,
      ...(place.parent && { parent: place.parent }),
    });
    const order = (all: Component[]) =>
      all
        .filter((b) => placeKey(b) === key)
        .map((b) => b.id)
        .join();
    if (order(list) === order(draft().components)) return;
    startStep(); // its own step to undo
    update({ ...draft(), components: list });
    editor.onSelect(id);
    editor.onError("");
  }
  function remove(id: string) {
    const component = draft().components.find((b) => b.id === id);
    const beside = component
      ? componentsIn(draft().components, component.region, component.parent)
      : [];
    const at = beside.findIndex((b) => b.id === id);
    update({ ...draft(), components: without(draft().components, (b) => b.id === id) });
    // On the page, the next one is selected, so work goes on from there by keyboard.
    editor.onSelect(
      editor.onPage() ? ((beside[at + 1] ?? beside[at - 1])?.id ?? component?.parent) : undefined,
    );
  }
  return { places, add, addVersion, change, changeField, split, move, drop, remove };
}
export type ComponentEdits = ReturnType<typeof createComponentEdits>;
