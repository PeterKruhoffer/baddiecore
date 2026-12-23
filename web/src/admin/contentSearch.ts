import type { ComponentType, Field, Fields, Item, ItemType, Page, Template } from "../types";
import { richTextPlainText } from "../lib/richtext.ts";

export type DefinitionKind = "templates" | "component-types" | "item-types";
export type ContentSearchResult =
  | { kind: "page"; pageId: string; title: string; detail: string }
  | { kind: "component"; pageId: string; componentId: string; title: string; detail: string }
  | { kind: "item"; itemId: string; title: string; detail: string }
  | { kind: DefinitionKind; definitionId: string; title: string; detail: string };

/** Text editors would search for: strings, rich-text text, select labels and group entries. */
function searchableText(values: Fields, fields: Field[]): string {
  return Object.entries(values)
    .map(([key, value]) => {
      const field = fields.find((field) => field.name === key);
      if (Array.isArray(value))
        return value
          .map((item) =>
            typeof item === "string" ? "" : searchableText(item, field?.fields ?? []),
          )
          .join(" ");
      if (typeof value !== "string") return "";
      if (field?.kind === "richtext") return richTextPlainText(value, field.richtext);
      if (field?.kind === "select")
        return field.options?.find((option) => option.value === value)?.label ?? value;
      // Media, file, page and item IDs mean nothing to a reader.
      if (field && ["media", "file", "page", "item"].includes(field.kind)) return "";
      return value;
    })
    .join(" ");
}

/** Searches only the accessible content supplied by the caller. No network requests. */
export function searchContent(
  query: string,
  pages: readonly Page[],
  componentTypes: readonly ComponentType[],
  templates: readonly Template[],
  canManageDefinitions = true,
  items: readonly Item[] = [],
  itemTypes: readonly ItemType[] = [],
): ContentSearchResult[] {
  const terms = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return [];
  const matches = (text: string) => {
    const normalized = text.toLocaleLowerCase();
    return terms.every((term) => normalized.includes(term));
  };
  function snippetOf(text: string) {
    const matchAt = Math.min(
      ...terms.map((term) => text.toLocaleLowerCase().indexOf(term)).filter((at) => at >= 0),
    );
    const start = Number.isFinite(matchAt) ? Math.max(0, matchAt - 35) : 0;
    return `${start ? "…" : ""}${text.slice(start, start + 140)}${text.length > start + 140 ? "…" : ""}`;
  }
  const definitions = new Map(
    componentTypes.map((componentType) => [componentType.id, componentType]),
  );
  const results: ContentSearchResult[] = [];
  for (const page of pages) {
    if (matches(`${page.title} ${page.slug}`)) {
      results.push({ kind: "page", pageId: page.id, title: page.title, detail: page.slug });
    }
    for (const component of page.components) {
      const definition = definitions.get(component.type_id);
      const name = definition?.name ?? "Unknown component";
      const text = searchableText(component.fields, definition?.fields ?? [])
        .replace(/\s+/g, " ")
        .trim();
      // Page context helps qualify content queries, but title-only matches belong to the page.
      const content = `${name} ${text}`;
      if (
        terms.some((term) => content.toLocaleLowerCase().includes(term)) &&
        matches(`${page.title} ${page.slug} ${content}`)
      ) {
        const snippet = snippetOf(text);
        results.push({
          kind: "component",
          pageId: page.id,
          componentId: component.id,
          title: `${name} · ${page.title}`,
          detail: `${page.slug}${snippet ? ` · ${snippet}` : ""}`,
        });
      }
    }
  }
  for (const item of items) {
    const type = itemTypes.find((type) => type.id === item.type_id);
    const text = searchableText(item.fields, type?.fields ?? [])
      .replace(/\s+/g, " ")
      .trim();
    if (matches(`${item.name} ${text}`)) {
      const snippet = snippetOf(text);
      results.push({
        kind: "item",
        itemId: item.id,
        title: item.name,
        detail: `${type?.name ?? item.type_id}${snippet ? ` · ${snippet}` : ""}`,
      });
    }
  }
  if (!canManageDefinitions) return results;
  for (const [kind, definitions] of [
    ["templates", templates],
    ["component-types", componentTypes],
    ["item-types", itemTypes],
  ] as const) {
    for (const definition of definitions) {
      if (matches(`${definition.name} ${definition.description}`)) {
        results.push({
          kind,
          definitionId: definition.id,
          title: definition.name,
          detail: definition.description,
        });
      }
    }
  }
  return results;
}
