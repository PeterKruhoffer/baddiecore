// Reads a component's fields, together with the attributes that let editors change
// them on the page. Plain functions with no dependencies, so they run on the
// server and in any framework. The React and Astro components only wrap them;
// build your own the same way. See docs/headless.md#build-your-own-components.

import { base, publicHref, richTextHtml } from "./rich-text.js";

const string = (source, field) => {
  const value = source.fields[field];
  return typeof value === "string" ? value : "";
};
// A field's definition says how large its image is shown, so sources bring theirs along.
const defined = (definitions) => definitions && { definitions };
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
    components: content.page.components
      .filter(
        (component) => component.region === name && (component.parent ?? undefined) === parent?.id,
      )
      .map((component) => ({
        ...component,
        ...defined(content.component_types?.find(({ id }) => id === component.type_id)?.fields),
      })),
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
  ...defined(content.template?.fields),
});

const isPdf = (item) => item.content_type === "application/pdf";

// The widths that the CMS makes WebP copies in, and what it makes them of.
const copyWidths = [640, 1600, 2400];
const copied = ["image/webp", "image/png", "image/jpeg"];

/** Where an `<img>` finds the smaller copies. `shown` is its width on the page, when known. */
function copies(src, item, shown, lazy) {
  if (!copied.includes(item.content_type)) return { src };
  if (!item.width) {
    // Sharp screens show two pixels for each one.
    const width = shown ? (copyWidths.find((width) => width >= shown * 2) ?? 2400) : 1600;
    return { src: `${src}?w=${width}` };
  }
  // A copy is never wider than its original, so one that reaches it is the last.
  const last = copyWidths.findIndex((width) => width >= item.width);
  const widths = last < 0 ? copyWidths : copyWidths.slice(0, last + 1);
  const width = Math.ceil(shown ?? item.width);
  return {
    src: `${src}?w=${widths[1] ?? widths[0]}`,
    srcSet: widths.map((w) => `${src}?w=${w} ${Math.min(w, item.width)}w`).join(", "),
    // Browsers that know `auto` go by the space that a lazy image has on the page.
    sizes: `${lazy ? "auto, " : ""}(max-width: ${width}px) 100vw, ${width}px`,
  };
}

/** The attributes of an `<img>` that shows `item`. Your own `width` and `height` win over the field's. */
function img(src, item, display, own) {
  const natural = item.width && item.height ? item.height / item.width : undefined;
  const crops = !!display?.height && own.height == null;
  const shape = crops ? display.height / display.width : natural;
  const [ownWidth, ownHeight] = [own.width, own.height].map((side) => Number(side) || undefined);
  const width =
    ownWidth ??
    (ownHeight && shape && ownHeight / shape) ??
    (crops ? display.width : Math.min(display?.width ?? Infinity, item.width ?? Infinity));
  const known = Number.isFinite(width);
  return {
    // An image that is cut at the sides is wider than what shows of it.
    ...copies(
      src,
      item,
      known ? (crops && natural ? Math.max(width, (width * shape) / natural) : width) : undefined,
      own.loading === "lazy",
    ),
    width: own.width ?? (known ? Math.round(width) : undefined),
    height:
      own.height ??
      (known && shape && (own.width == null || ownWidth)
        ? Math.round(width * shape)
        : undefined),
    // The browser would take the shape from the file where a stylesheet says `height: auto`.
    style: crops
      ? { aspectRatio: `${display.width} / ${display.height}`, objectFit: "cover" }
      : undefined,
  };
}

/**
 * A media field. `src` is undefined while no image is chosen. It leads to the file in the
 * library, for a tool such as next/image that makes its own copies, and `width` and `height`
 * are that file's. `img` holds the attributes of an `<img>` that loads a smaller copy instead.
 */
export function image(source, field, { media, cmsUrl, ...own }) {
  const chosen = string(source, field);
  const item = media.find((item) => item.id === chosen && !isPdf(item));
  const src = item && `${base(cmsUrl)}/media/${item.id}`;
  const display = source.definitions?.find(({ name }) => name === field)?.display_size;
  return {
    src,
    alt: item?.alt ?? "",
    width: item?.width,
    height: item?.height,
    img: item && img(src, item, display, own),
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
  const definitions = source.definitions?.find(({ name }) => name === field)?.fields;
  return (Array.isArray(value) ? value : []).map((fields, index) => ({
    fields,
    ...defined(definitions),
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
    if (!item) return [];
    const fields = { name: item.name, ...item.fields };
    return [{ id, fields, media: item.media, ...defined(item.definitions) }];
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
