// Reads a component's fields, together with the attributes that let editors change
// them on the page. Plain functions with no dependencies, so they run on the
// server and in any framework. The React and Astro components only wrap them;
// build your own the same way. See docs/headless.md#build-your-own-components.

import { base, publicHref, richTextHtml } from "./rich-text.js";

const string = (source, field) => {
  const value = source.fields[field];
  return typeof value === "string" ? value : "";
};
// An empty field is hidden from visitors. The bridge shows it to editors, so they can fill it.
const mark = (source, field, empty) => ({
  "data-baddie-field": (source.path ?? "") + field,
  ...(source.page && { "data-baddie-page": "" }),
  ...(empty && { hidden: true }),
});

/** Attributes for a component's root element. */
export const componentAttributes = (component) => ({ "data-baddie-component": component.id });

/**
 * The components in one region, in order: a region of the page, or with `parent`, of that
 * component. Render the region even while it is empty, so editors can put something in it.
 */
export function region(content, name, parent) {
  return {
    components: content.page.components.filter(
      (component) => component.region === name && (component.parent ?? undefined) === parent?.id,
    ),
    attributes: { "data-baddie-region": name },
  };
}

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

/**
 * The page's own fields, such as its summary and top picture, to pass to the functions here as
 * you would a component. The field `title` is the page title, unless the template has such a field.
 */
export const pageSource = (content) => ({
  fields: { title: content.page.title, ...content.page.fields },
  page: true,
});

const isPdf = (item) => item.content_type === "application/pdf";

/** A media field. `src` is undefined while no image is chosen. */
export function image(source, field, { media, cmsUrl }) {
  const chosen = string(source, field);
  const item = media.find((item) => item.id === chosen && !isPdf(item));
  return {
    src: item && `${base(cmsUrl)}/media/${item.id}`,
    alt: item?.alt ?? "",
    attributes: mark(source, field, !item),
  };
}

/** A file field. `href` is undefined while no PDF is chosen. `size` is in bytes. */
export function file(source, field, { media, cmsUrl }) {
  const chosen = string(source, field);
  const item = media.find((item) => item.id === chosen && isPdf(item));
  return {
    href: item && `${base(cmsUrl)}/media/${item.id}/${encodeURIComponent(item.filename)}`,
    filename: item?.filename ?? "",
    size: item?.size ?? 0,
    attributes: mark(source, field, !item),
  };
}

/**
 * Where a url or page field leads, or undefined while it is empty or its page is not live.
 * Editors change it in the component's settings, so it has no attributes.
 */
export function href(source, field, { links, cmsUrl }) {
  const value = string(source, field);
  return links.find(({ id }) => id === value)?.slug ?? publicHref(value, cmsUrl);
}

/** The entries of a group field. Pass each one to the functions above as you would a component. */
export function groupEntries(source, field) {
  const value = source.fields[field];
  return (Array.isArray(value) ? value : []).map((fields, index) => ({
    fields,
    path: `${field}/${index}/`,
    ...(source.page && { page: true }),
  }));
}

/** Attributes for the element that shows a shared item. Fields inside it belong to the item. */
export const sharedItemAttributes = (item) => ({ "data-baddie-item": item.id });

/**
 * The live shared items that an item or items field names, in order. Pass `content.items`.
 * Use each one as you would a component; the field `name` is the item's name.
 */
export function sharedItems(source, field, items) {
  return [source.fields[field]].flat().flatMap((id) => {
    const item = items.find((item) => item.id === id);
    // An item that is missing here is not live.
    return item ? [{ id, fields: { name: item.name, ...item.fields }, media: item.media }] : [];
  });
}

/** What a page's `<head>` holds. `description` is empty, and `image` null, when it has none. */
export function seo(content, { cmsUrl, siteUrl }) {
  const { title, slug, seo } = content.page;
  const image = content.media.find((item) => item.id === seo.image);
  return {
    title: seo.title || title,
    description: seo.description,
    canonical: base(siteUrl) + slug,
    // Null, because Next.js cannot pass undefined to a page.
    image: image ? { src: `${base(cmsUrl)}/media/${image.id}`, alt: image.alt } : null,
  };
}
