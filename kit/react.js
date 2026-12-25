// React components for Next.js (Pages and App Router) and TanStack Start. All but
// BaddieBridge also work as server components. Plain createElement, so they need
// no JSX transform.
import { createElement, Fragment } from "react";
import {
  componentAttributes,
  file,
  image,
  region,
  richText,
  sharedItemAttributes,
  text,
} from "./fields.js";

export { BaddieBridge } from "./react-bridge.js";

/** Wraps one rendered component so the editor can select it. */
export function BaddieComponent({ component, children }) {
  return createElement("div", componentAttributes(component), children);
}

/** Renders the components in a region of the page, or of `parent`, with the function you give it. */
export function Region({ as = "div", content, name, parent, children, ...props }) {
  const { components, attributes } = region(content, name, parent);
  return createElement(
    as,
    { ...props, ...attributes },
    components.map((component) =>
      createElement(Fragment, { key: component.id }, children(component)),
    ),
  );
}

/** Wraps one shared item, so edits inside it change the item instead of the component. */
export function SharedItem({ item, children }) {
  return createElement("div", sharedItemAttributes(item), children);
}

/** A text or textarea field. */
export function Text({ as = "span", source, field, ...props }) {
  const { value, attributes } = text(source, field);
  return createElement(as, { ...props, ...attributes }, value);
}

/** A rich-text field. */
export function RichText({ as = "div", source, field, icons, cmsUrl, ...props }) {
  const { html, attributes } = richText(source, field, { icons, cmsUrl });
  return createElement(as, {
    ...props,
    ...attributes,
    dangerouslySetInnerHTML: { __html: html },
  });
}

/**
 * A media field, with its alt text from the library, as a WebP copy that suits the screen.
 * Editors see a box while it is empty.
 */
export function Image({ source, field, media, cmsUrl, width, height, style, ...props }) {
  const own = { width, height, loading: props.loading };
  const { img, alt, attributes } = image(source, field, { media, cmsUrl, ...own });
  return img
    ? createElement("img", {
        alt,
        ...img,
        ...props,
        style: img.style ? { ...img.style, ...style } : style,
        ...attributes,
      })
    : createElement("span", attributes);
}

/** A file field, as a download link that shows the filename unless it has children. */
export function File({ source, field, media, cmsUrl, children, ...props }) {
  const { href, filename, attributes } = file(source, field, { media, cmsUrl });
  return href
    ? createElement("a", { href, ...props, ...attributes }, children ?? filename)
    : createElement("span", attributes);
}
