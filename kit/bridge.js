// Connects a page your app renders in preview mode to the Baddiecore editor
// that shows it in a frame. Plain browser JavaScript with no dependencies, so
// any framework can load it. See docs/headless.md#edit-blocks-in-your-app.
//
// Mark each rendered block's root element with data-baddie-block="<block id>".
// Clicking a marked block selects it in the editor; selecting a block in the
// editor outlines it here and scrolls it into view.
//
// Both sides post {source: "baddiecore", type: "ready" | "select", block?}.
// The bridge talks only to the editor at cmsOrigin.

const style = `
[data-baddie-block] { cursor: pointer; }
[data-baddie-block]:hover { outline: 2px dashed #2563eb; outline-offset: -2px; }
[data-baddie-block][data-baddie-selected] { outline: 2px solid #2563eb; outline-offset: -2px; }
`;

/**
 * Starts the bridge when the page runs inside a frame. Returns a function that stops it.
 * @param {{ cmsOrigin: string }} options The CMS URL; only its origin is used.
 * @returns {() => void}
 */
export function startBridge({ cmsOrigin }) {
  if (window.parent === window) return () => {};
  const origin = new URL(cmsOrigin).origin;
  const sheet = document.createElement("style");
  sheet.textContent = style;
  document.head.append(sheet);
  const send = (message) => window.parent.postMessage({ source: "baddiecore", ...message }, origin);

  // Capture clicks before the page's own handlers, so links and buttons inside
  // blocks select the block instead of navigating away from the preview.
  function onClick(event) {
    const block = event.target instanceof Element && event.target.closest("[data-baddie-block]");
    if (!block) return;
    event.preventDefault();
    event.stopPropagation();
    send({ type: "select", block: block.getAttribute("data-baddie-block") });
  }
  function onMessage(event) {
    const data = event.data;
    if (event.origin !== origin || event.source !== window.parent || data?.source !== "baddiecore")
      return;
    if (data.type !== "select") return;
    for (const element of document.querySelectorAll("[data-baddie-selected]"))
      element.removeAttribute("data-baddie-selected");
    const selected = [...document.querySelectorAll("[data-baddie-block]")].find(
      (element) => element.getAttribute("data-baddie-block") === data.block,
    );
    selected?.setAttribute("data-baddie-selected", "");
    selected?.scrollIntoView({ block: "nearest" });
  }
  document.addEventListener("click", onClick, true);
  window.addEventListener("message", onMessage);
  send({ type: "ready" });
  return () => {
    document.removeEventListener("click", onClick, true);
    window.removeEventListener("message", onMessage);
    sheet.remove();
  };
}
