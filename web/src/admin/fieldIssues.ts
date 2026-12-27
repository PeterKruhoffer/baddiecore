import type { ComponentType, Field, Fields, Item, ItemType, Page, Template } from "../types";
import { entries, text } from "../lib/fields";
import { richTextPlainText, safeHref } from "../lib/richtext";

export type FieldIssue = { path: string; label: string; message: string; component?: string };

/** Locates errors in one set of values. Paths start with `prefix`, labels with `section`. */
export function valueIssues(
  fields: Field[],
  values: Fields,
  prefix: string,
  section: string,
  component?: string,
): FieldIssue[] {
  const issues: FieldIssue[] = [];
  for (const field of fields) {
    const path = `${prefix}/${field.name}`;
    const label = `${section} · ${field.label}`;
    const value = values[field.name];
    const copy =
      field.kind === "richtext" ? richTextPlainText(text(value), field.richtext) : text(value);
    const missing =
      value === undefined ||
      (typeof value === "string" && !copy.trim()) ||
      (Array.isArray(value) && !value.length);
    if (missing && field.required)
      issues.push({ path, label, component, message: "This field is required." });
    if (!missing && field.kind === "url" && !safeHref(copy.trim()))
      issues.push({
        path,
        label,
        component,
        message:
          "Use a path starting with /, an http:// or https:// URL, or a mailto: or tel: address.",
      });
    if (field.kind === "group")
      entries(value).forEach((entry, index) =>
        issues.push(
          ...valueIssues(
            field.fields ?? [],
            entry,
            `${path}/${index}`,
            `${label} ${index + 1}`,
            component,
          ),
        ),
      );
  }
  return issues;
}

/** Locates errors in a shared item's draft. */
export const itemIssues = (item: Item, type: ItemType | undefined): FieldIssue[] => [
  ...(item.name.trim()
    ? []
    : [{ path: "item/name", label: type?.name ?? "Shared item", message: "Enter a name." }]),
  ...valueIssues(type?.fields ?? [], item.fields, "item", item.name),
];

/** Locate errors in the rejected draft, including fields in collapsed components. */
export function fieldIssues(
  page: Page,
  template: Template | undefined,
  componentTypes: ComponentType[],
) {
  const issues: FieldIssue[] = [];
  if (!page.title.trim())
    issues.push({ path: "title", label: "Page title", message: "Enter a title." });
  const invalidPath = (path: string) =>
    path.length > 2048 ||
    (path !== "/" && !/^(\/[a-z0-9_-]+)+$/i.test(path)) ||
    /^\/(admin|api|health|assets|media)(\/|$)/i.test(path);
  if (invalidPath(page.slug))
    issues.push({
      path: "slug",
      label: "URL segment",
      message: "Choose a valid, non-reserved path of up to 2048 characters.",
    });
  const aliases = page.aliases ?? [];
  if (aliases.some(invalidPath) || new Set([page.slug, ...aliases]).size !== aliases.length + 1)
    issues.push({
      path: "aliases",
      label: "Route aliases",
      message: "Use unique, non-reserved paths different from the page URL.",
    });
  issues.push(...valueIssues(template?.fields ?? [], page.fields ?? {}, "page", "Page fields"));
  page.components.forEach((component, index) => {
    const def = componentTypes.find((c) => c.id === component.type_id);
    if (def)
      issues.push(
        ...valueIssues(
          def.fields,
          component.fields,
          `component/${component.id}`,
          `${def.name} ${index + 1}`,
          component.id,
        ),
      );
  });
  return issues;
}
