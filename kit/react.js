// React components for Next.js (Pages and App Router) and TanStack Start. All but
// BaddieBridge also work as server components. Plain createElement, so they need
// no JSX transform.
import { createElement } from "react";
import { blockAttributes, image, richText, sharedItemAttributes, text } from "./fields.js";

export { BaddieBridge } from "./react-bridge.js";

/** Wraps one rendered block so the editor can select it. */
export function BaddieBlock({ block, children }) {
  return createElement("div", blockAttributes(block), children);
}

/** Wraps one shared item, so edits inside it change the item instead of the block. */
export function SharedItem({ item, children }) {
  return createElement("div", sharedItemAttributes(item), children);
}

/** A text or textarea field. */
export function Text({ as = "span", block, field, ...props }) {
  const { value, attributes } = text(block, field);
  return createElement(as, { ...props, ...attributes }, value);
}

/** A rich-text field. */
export function RichText({ as = "div", block, field, icons, ...props }) {
  const { html, attributes } = richText(block, field, { icons });
  return createElement(as, {
    ...props,
    ...attributes,
    dangerouslySetInnerHTML: { __html: html },
  });
}

/** A media field, with its alt text from the library. Editors see a box while it is empty. */
export function Image({ block, field, media, cmsUrl, ...props }) {
  const { src, alt, attributes } = image(block, field, { media, cmsUrl });
  return src
    ? createElement("img", { src, alt, ...props, ...attributes })
    : createElement("span", attributes);
}
