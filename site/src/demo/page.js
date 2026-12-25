// The example frontend: an article page of a fictional magazine. It shows fields with the kit and
// starts the kit's bridge, as the apps in examples/ do. A real frontend fetches its content from
// the CMS. This one gets it from demo.js, which frames it once as a draft and once as the live page.
import { startBridge } from "/kit/bridge.js";
import { componentAttributes, image, region, text } from "/kit/fields.js";
import { el } from "./el.js";

function field(tag, component, name, className) {
  const { value, attributes } = text(component, name);
  return el(tag, { ...attributes, class: className }, value);
}
function picture(component, { media }) {
  const { alt, attributes } = image(component, "image", { media, cmsUrl: "" });
  const file = media.find(({ id }) => id === component.fields.image);
  return file
    ? el("img", { ...attributes, src: `/media/${file.filename}`, alt, width: 1200, height: 675 })
    : el("div", attributes);
}
const renderers = {
  "article-header": (c) => [field("p", c, "kicker", "kicker"), field("h1", c, "title"), field("p", c, "intro", "intro")],
  "article-text": (c) => [field("h2", c, "title"), field("p", c, "body", "body")],
  picture: (c, content) => [picture(c, content), field("figcaption", c, "caption")],
  quote: (c) => [field("blockquote", c, "quote", "words"), field("p", c, "source", "source")],
  "fact-box": (c) => [field("h2", c, "title"), field("p", c, "facts", "facts")],
};
const tags = { "article-header": "header", picture: "figure", quote: "figure" };

function regionElement(tag, content, name) {
  // Only the page, because demo.js abbreviates the component types.
  const { components, attributes } = region({ page: content.page }, name);
  return el(tag, { ...attributes, class: name }, ...components.map((component) => {
    const type = component.type_id;
    return el(tags[type] ?? "section", { ...componentAttributes(component), class: type }, ...renderers[type](component, content));
  }));
}

let bridge;
addEventListener("message", ({ origin, data }) => {
  if (origin !== location.origin || data.source !== "demo") return;
  document.querySelector("#article").replaceChildren(
    regionElement("div", data.content, "main"),
    regionElement("aside", data.content, "aside"),
  );
  if (data.edit) bridge ??= startBridge({ cmsOrigin: location.origin });
});
parent.postMessage({ source: "demo", type: "loaded" }, location.origin);
