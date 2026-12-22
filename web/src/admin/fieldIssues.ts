import type { ComponentDef, Field, Fields, Page, Template } from "../types";
import { items, text } from "../lib/fields";
import { richTextPlainText, safeHref } from "../lib/richtext";

export type FieldIssue = { path: string; label: string; message: string; block?: string };

/** Locate errors in the rejected draft, including fields in collapsed blocks. */
export function fieldIssues(
  page: Page,
  template: Template | undefined,
  components: ComponentDef[],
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
  function check(fields: Field[], values: Fields, prefix: string, section: string, block?: string) {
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
        issues.push({ path, label, block, message: "This field is required." });
      if (!missing && field.kind === "url" && !safeHref(copy.trim()))
        issues.push({
          path,
          label,
          block,
          message: "Use a path starting with / or an HTTP or HTTPS URL.",
        });
      if (field.kind === "group")
        items(value).forEach((item, index) =>
          check(field.fields ?? [], item, `${path}/${index}`, `${label} ${index + 1}`, block),
        );
    }
  }
  check(template?.fields ?? [], page.fields ?? {}, "page", "Page fields");
  page.blocks.forEach((block, index) => {
    const def = components.find((c) => c.id === block.component_id);
    if (def)
      check(def.fields, block.fields, `block/${block.id}`, `${def.name} ${index + 1}`, block.id);
  });
  return issues;
}
