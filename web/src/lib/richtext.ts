import type { JSONContent } from "@tiptap/core";
import type { PageLink, PageSummary, RichTextConfig, RichTextFeature } from "../types";

export const richTextFeatures: { id: RichTextFeature; label: string }[] = [
  { id: "bold", label: "Bold" },
  { id: "italic", label: "Italic" },
  { id: "underline", label: "Underline" },
  { id: "strike", label: "Strikethrough" },
  { id: "heading", label: "Headings" },
  { id: "bullet_list", label: "Bullet list" },
  { id: "ordered_list", label: "Numbered list" },
  { id: "blockquote", label: "Quote" },
  { id: "link", label: "Link" },
  { id: "table", label: "Table" },
];
export const defaultRichTextFeatures = richTextFeatures.map((feature) => feature.id);

/** What a stored link may point to: what `safeSrc` takes, or an email address or phone number. */
export function safeHref(href?: string): string | undefined {
  return /^(mailto:(\?|[^\s\\]*@)|tel:[^\s\\]*\d)[^\s\\]*$/i.test(href ?? "")
    ? href
    : safeSrc(href);
}

/** The address to store for what an editor typed. An email address needs no `mailto:`. */
export const typedHref = (typed: string) =>
  typed.trim().replace(/^[^\s@:/?#\\]+@[^\s@:/?#\\]+\.[^\s@:/?#\\]+$/, "mailto:$&");

/** The page that a site path leads to, also with a query or fragment such as `#team` after it. */
export const pageAt = (href: string, pages: Pick<PageLink, "id" | "slug">[]) =>
  pages.find((page) => page.slug === href.replace(/[?#].*/, ""));

/** What to tell someone who typed a site path that no page in `pages` has, now or before a move. */
export function pathNotice(typed: string, pages: Pick<PageSummary, "slug" | "aliases">[]) {
  const href = typed.trim();
  if (!href.startsWith("/") || href.startsWith("//") || href.startsWith("/media/")) return;
  const path = href.replace(/[?#].*/, "").replace(/\/+$/, "") || "/";
  if (pages.some((page) => page.slug === path || page.aliases.includes(path))) return;
  return "No page you can see has this address, so the link may not work. Check the spelling.";
}

/** Where a stored link leads now: a link that names a page follows it when the page moves. */
export function linkAddress(
  link: { href?: string | null; page?: string | null },
  pages: Pick<PageLink, "id" | "slug">[],
): string {
  const href = link.href ?? "";
  const page = pages.find((page) => page.id === link.page);
  return page ? page.slug + (/[?#].*/.exec(href)?.[0] ?? "") : href;
}

/** Where an image may load from: a site path or an http(s) URL. */
export function safeSrc(href?: string): string | undefined {
  // Match the server's relative-path or HTTP(S) policy before URL normalization.
  // oxlint-disable-next-line no-control-regex
  if (!href || /[\u0000-\u0020\u007f\\\s]/.test(href) || href.startsWith("//")) return;
  if (href.startsWith("/")) return href;
  try {
    const url = new URL(href);
    if (url.protocol === "http:" || url.protocol === "https:") return href;
  } catch {}
}

export function richTextDocument(value: string): JSONContent {
  if (value.trimStart().startsWith("{")) {
    try {
      const doc = JSON.parse(value);
      if (doc.type === "doc" && Array.isArray(doc.content)) return doc;
    } catch {}
  }
  // Do not pass legacy strings to Tiptap's HTML parser.
  return {
    type: "doc",
    content: value.split("\n").map((text) => ({
      type: "paragraph",
      ...(text ? { content: [{ type: "text", text }] } : {}),
    })),
  };
}

export const hasTable = (value: string) =>
  richTextDocument(value).content?.some((node) => node.type === "table") ?? false;

export function richTextPlainText(value: string, config?: RichTextConfig): string {
  function text(node: JSONContent, depth = 0): string {
    if (depth > 20) return "";
    if (node.type === "text") return node.text ?? "";
    if (node.type === "hardBreak") return "\n";
    if (node.type === "icon")
      return config?.icons?.find((icon) => icon.id === node.attrs?.id)?.label ?? "";
    if (node.type === "tableRow") {
      const cells = (node.content ?? []).map((cell) => text(cell, depth + 1).replace(/\s+/g, " "));
      return cells.some((cell) => cell.trim()) ? cells.join(" | ") : "";
    }
    const separator = node.type === "paragraph" || node.type === "heading" ? "" : "\n";
    return (node.content ?? []).map((node) => text(node, depth + 1)).join(separator);
  }
  return text(richTextDocument(value));
}
