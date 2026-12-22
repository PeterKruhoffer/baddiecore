// Reads a block's fields, together with the attributes that let editors change
// them on the page. Plain functions with no dependencies, so they run on the
// server and in any framework. The React and Astro components only wrap them;
// build your own the same way. See docs/headless.md#build-your-own-components.

import { richTextHtml } from "./rich-text.js";

const string = (source, field) => {
  const value = source.fields[field];
  return typeof value === "string" ? value : "";
};
// An empty field is hidden from visitors. The bridge shows it to editors, so they can fill it.
const mark = (source, field, empty) => ({
  "data-baddie-field": (source.path ?? "") + field,
  ...(empty && { hidden: true }),
});

/** Attributes for a block's root element. */
export const blockAttributes = (block) => ({ "data-baddie-block": block.id });

/** A text or textarea field. */
export function text(source, field) {
  const value = string(source, field);
  return { value, attributes: mark(source, field, !value) };
}

/** A rich-text field as HTML, with all text escaped. */
export function richText(source, field, options) {
  const html = richTextHtml(string(source, field), options);
  const empty = !/<img|[^\s<>](?![^<]*>)/.test(html);
  return { html: empty ? "" : html, attributes: mark(source, field, empty) };
}

/** A media field. `src` is undefined while no image is chosen. */
export function image(source, field, { media, cmsUrl }) {
  const chosen = string(source, field);
  const item = media.find(({ id }) => id === chosen);
  return {
    src: item && `${cmsUrl.replace(/\/$/, "")}/media/${item.id}`,
    alt: item?.alt ?? "",
    attributes: mark(source, field, !item),
  };
}

/** The items of a group field. Pass each one to the functions above as you would a block. */
export function items(block, field) {
  const value = block.fields[field];
  return (Array.isArray(value) ? value : []).map((fields, index) => ({
    fields,
    path: `${field}/${index}/`,
  }));
}
