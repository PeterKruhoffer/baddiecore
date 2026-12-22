// Connects a page your app renders in preview mode to the Baddiecore editor
// that shows it in a frame, so editors change the page by working on it. Plain
// browser JavaScript, so any framework can load it. See
// docs/headless.md#edit-on-the-page.
//
// Mark each rendered block's root element with data-baddie-block="<block id>",
// and each element that shows a field with data-baddie-field="<field name>".
// Text is then typed in place, and images get a button that opens the media
// library. A group item's field is "<group>/<index>/<field>", as in "cards/0/title".
//
// The bridge never saves. It reports what the editor did, and the CMS answers
// with a fresh render of your page. Messages are {source: "baddiecore", type, …}:
//   to the CMS    ready | select {block?} | edit {block, field, value}
//                 editing {on} | act {action, block?, field?} | scroll {y}
//   from the CMS  page {blocks, selected?, scroll, reveal} | select {block?}
// The bridge talks only to the editor at cmsOrigin.

const pageStyle = `
[data-baddie-block] { cursor: pointer; }
[data-baddie-block]:hover { outline: 2px dashed #d4006f; outline-offset: -2px; }
[data-baddie-block][data-baddie-selected] { outline: 2px solid #d4006f; outline-offset: -2px; }
[data-baddie-text] { cursor: text; }
[data-baddie-text]:hover { background: #d4006f14; }
[data-baddie-text][contenteditable] { outline: 2px solid #d4006f; outline-offset: 3px; white-space: pre-wrap; }
[data-baddie-text]:empty { min-width: 4em; min-height: 1.2em; }
[data-baddie-text]:empty::before { content: attr(data-baddie-text); opacity: .45; }
`;
const toolStyle = `
.bar { position: fixed; display: flex; align-items: center; z-index: 2147483647; max-width: 100vw;
  background: #171313; color: #fffdfa; font: 600 12px/1 system-ui, sans-serif; box-shadow: 0 4px 16px #0004; }
.bar[hidden] { display: none; }
b { padding: 0 10px; white-space: nowrap; }
button { all: unset; box-sizing: border-box; min-width: 32px; height: 32px; padding: 0 10px; text-align: center;
  cursor: pointer; white-space: nowrap; }
button:hover, button[aria-pressed="true"] { background: #d4006f; }
button:focus-visible { outline: 2px solid #ff5c9e; outline-offset: -2px; }
button:disabled { opacity: .35; pointer-events: none; }
input { width: 220px; height: 24px; margin: 4px; border: 0; padding: 0 8px; font: 13px system-ui, sans-serif; }
input[aria-invalid="true"] { outline: 2px solid #ff9a62; }
`;
const richTools = [
  ["bold", "B", "Bold"],
  ["italic", "I", "Italic"],
  ["underline", "U", "Underline"],
  ["strike", "S", "Strikethrough"],
  ["heading", "H", "Heading"],
  ["bullet_list", "•", "Bullet list"],
  ["ordered_list", "1.", "Numbered list"],
  ["blockquote", "”", "Quote"],
];

/**
 * Starts the bridge when the page runs inside a frame. Returns a function that stops it.
 * @param {{ cmsOrigin: string }} options The CMS URL; only its origin is used.
 * @returns {() => void}
 */
export function startBridge({ cmsOrigin }) {
  if (window.parent === window) return () => {};
  const origin = new URL(cmsOrigin).origin;
  const stopped = new AbortController();
  const send = (message) => window.parent.postMessage({ source: "baddiecore", ...message }, origin);
  const listen = (target, type, handler, options) =>
    target.addEventListener(type, handler, { ...options, signal: stopped.signal });

  const sheet = document.createElement("style");
  sheet.textContent = pageStyle;
  document.head.append(sheet);
  // The tools live in a shadow root, so your styles and theirs never meet.
  const host = document.createElement("baddie-tools");
  const root = host.attachShadow({ mode: "open" });
  root.innerHTML = `<style>${toolStyle}</style>
    <div class="bar" role="toolbar" aria-label="Block" hidden></div>
    <div class="bar" role="toolbar" aria-label="Text formatting" hidden></div>`;
  const [blockBar, textBar] = root.querySelectorAll(".bar");
  document.body.append(host);

  /** What the CMS says about each block: {id, name, up, down, fields}. */
  let blocks = new Map();
  let selected;
  /** The image the editor clicked last; the toolbar's image button changes it. */
  let image;
  /** The text being typed: {element, stop, rich?}. */
  let editing;

  const blockElement = (id) =>
    [...document.querySelectorAll("[data-baddie-block]")].find((e) => e.dataset.baddieBlock === id);
  function fieldAt(target) {
    const element = target.closest("[data-baddie-field]");
    const block = element?.closest("[data-baddie-block]")?.dataset.baddieBlock;
    const name = element?.dataset.baddieField;
    const field = blocks.get(block)?.fields[name];
    return field && { element, block, name, field };
  }

  function button(label, text, onPress) {
    const element = document.createElement("button");
    element.type = "button";
    element.textContent = text;
    element.title = label;
    element.setAttribute("aria-label", label);
    // Keep the caret in the text while a tool is used.
    element.addEventListener("mousedown", (event) => event.preventDefault());
    element.addEventListener("click", onPress);
    return element;
  }

  function showBlockBar() {
    const block = blocks.get(selected);
    blockBar.hidden = !block;
    if (!block) return;
    const act = (action, field) => () => send({ type: "act", action, block: block.id, field });
    const name = document.createElement("b");
    name.textContent = block.name;
    const up = button(`Move ${block.name} up`, "↑", act("up"));
    const down = button(`Move ${block.name} down`, "↓", act("down"));
    up.disabled = !block.up;
    down.disabled = !block.down;
    const field = block.fields[image]
      ? image
      : Object.keys(block.fields).find((key) => block.fields[key].kind === "media");
    blockBar.replaceChildren(
      name,
      up,
      down,
      ...(field
        ? [button(`Change ${block.fields[field].label}`, "Image", act("image", field))]
        : []),
      button(`${block.name} settings`, "Settings", act("settings")),
      button(`Add a component below ${block.name}`, "+ Add", act("add")),
      button(`Remove ${block.name}`, "Remove", act("remove")),
    );
    place();
  }

  function showTextBar() {
    const rich = editing?.rich;
    textBar.hidden = !rich;
    if (!rich) return;
    const tools = richTools
      .filter(([feature]) => editing.field.features.includes(feature))
      .map(([feature, text, label]) => {
        const tool = button(label, text, () => rich.toggle(feature));
        tool.setAttribute("aria-pressed", String(rich.active(feature)));
        return tool;
      });
    if (editing.field.features.includes("link")) {
      const tool = button("Link", "Link", showLinkInput);
      tool.setAttribute("aria-pressed", String(rich.active("link")));
      tool.disabled = !rich.canLink();
      tools.push(tool);
    }
    textBar.replaceChildren(...tools);
    place();
  }
  function showLinkInput() {
    const { rich } = editing;
    const input = document.createElement("input");
    input.setAttribute("aria-label", "Link address");
    input.placeholder = "/page or https://…";
    input.value = rich.href();
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        if (rich.link(input.value.trim())) showTextBar();
        else input.setAttribute("aria-invalid", "true");
      }
      if (event.key === "Escape") {
        showTextBar();
        rich.focus();
      }
      event.stopPropagation();
    });
    textBar.replaceChildren(input);
    input.focus();
  }

  /** Keeps the toolbars at their block and text while the page scrolls or grows. */
  function place() {
    const at = (bar, element, right) => {
      if (bar.hidden || !element) return;
      const box = element.getBoundingClientRect();
      const x = right ? box.right - bar.offsetWidth : box.left;
      const above = box.top - bar.offsetHeight - (right ? 0 : 8);
      const below = right ? 0 : box.bottom + 8;
      bar.style.left = `${Math.max(0, Math.min(x, innerWidth - bar.offsetWidth))}px`;
      bar.style.top = `${above >= 0 ? above : Math.max(0, right ? Math.min(box.top, box.bottom) : below)}px`;
    };
    at(blockBar, blockElement(selected), true);
    at(textBar, editing?.element, false);
  }

  function select(id) {
    if (selected !== id) image = undefined;
    selected = id;
    for (const element of document.querySelectorAll("[data-baddie-selected]"))
      element.removeAttribute("data-baddie-selected");
    blockElement(id)?.setAttribute("data-baddie-selected", "");
    showBlockBar();
  }

  function startText({ element, block, name, field }, event) {
    if (editing?.element === element) return;
    stopText();
    // Rich text replaces what was pressed, so the browser may send no click to select the block.
    if (selected !== block) {
      select(block);
      send({ type: "select", block });
    }
    const change = (value) => {
      field.value = value;
      send({ type: "edit", block, field: name, value });
      place();
    };
    send({ type: "editing", on: true });
    if (field.kind === "richtext") {
      const current = { element, field, stop: () => current.rich?.stop() };
      editing = current;
      const at = { x: event.clientX, y: event.clientY };
      import("./rich-text-editor.js")
        .then(({ editRichText }) => {
          if (editing !== current) return;
          current.rich = editRichText({
            element,
            field,
            at,
            onChange: change,
            onSelection: () => {
              if (current.rich) showTextBar();
            },
          });
          showTextBar();
        })
        .catch(() => {
          // The app did not bundle the editor; the CMS form still has it.
          if (editing === current) stopText();
          send({ type: "act", action: "settings", block });
        });
      return;
    }
    // textContent, not innerText, which returns text as CSS transforms it.
    const read = () => {
      const copy = element.cloneNode(true);
      for (const br of copy.querySelectorAll("br")) br.replaceWith("\n");
      const text = copy.textContent.replace(/\n$/, "");
      return field.kind === "textarea" ? text : text.replaceAll("\n", " ");
    };
    if (read() !== field.value) element.textContent = field.value;
    element.setAttribute("contenteditable", "plaintext-only");
    element.setAttribute("role", "textbox");
    element.setAttribute("aria-label", field.label);
    const onInput = () => {
      // Browsers leave a line break behind in emptied text, which would hide the placeholder.
      if (!read()) element.replaceChildren();
      change(read());
    };
    element.addEventListener("input", onInput);
    editing = {
      element,
      field,
      stop: () => {
        element.removeEventListener("input", onInput);
        for (const attribute of ["contenteditable", "role", "aria-label"])
          element.removeAttribute(attribute);
      },
    };
  }
  function stopText() {
    if (!editing) return;
    const { stop } = editing;
    editing = undefined;
    stop();
    getSelection()?.removeAllRanges();
    showTextBar();
    send({ type: "editing", on: false });
  }

  // Capture events before the page's own handlers, so links and buttons inside
  // blocks are edited instead of followed. Editing starts before the browser
  // places the caret, so the caret lands where the editor clicked.
  listen(
    document,
    "pointerdown",
    (event) => {
      if (event.composedPath().includes(host) || !(event.target instanceof Element)) return;
      if (editing?.element.contains(event.target)) return;
      const hit = event.button === 0 && fieldAt(event.target);
      if (hit && hit.field.kind !== "media") startText(hit, event);
      else stopText();
    },
    { capture: true },
  );
  listen(
    document,
    "click",
    (event) => {
      if (event.composedPath().includes(host) || !(event.target instanceof Element)) return;
      event.preventDefault();
      event.stopPropagation();
      const id = event.target.closest("[data-baddie-block]")?.dataset.baddieBlock;
      select(id);
      const hit = fieldAt(event.target);
      if (hit?.field.kind === "media") {
        image = hit.name;
        showBlockBar();
      }
      send({ type: "select", block: id });
    },
    { capture: true },
  );
  listen(
    document,
    "keydown",
    (event) => {
      if (event.composedPath().includes(host)) return;
      if (editing) {
        if (
          event.key !== "Escape" &&
          (event.key !== "Enter" || editing.rich || editing.field.kind === "textarea")
        )
          return;
        event.preventDefault();
        stopText();
      } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z") {
        event.preventDefault();
        send({ type: "act", action: event.shiftKey ? "redo" : "undo" });
      }
    },
    { capture: true },
  );
  listen(window, "blur", () => {
    // Focus moved to the CMS around the frame.
    if (!document.hasFocus()) stopText();
  });
  listen(window, "resize", place);
  listen(
    document,
    "scroll",
    () => {
      place();
      send({ type: "scroll", y: scrollY });
    },
    { capture: true, passive: true },
  );
  const resized = new ResizeObserver(place);
  resized.observe(document.body);

  listen(window, "message", (event) => {
    const data = event.data;
    if (event.origin !== origin || event.source !== window.parent || data?.source !== "baddiecore")
      return;
    if (data.type === "page") {
      blocks = new Map(data.blocks.map((block) => [block.id, block]));
      for (const element of document.querySelectorAll("[data-baddie-field]")) {
        const field = fieldAt(element)?.field;
        if (field && field.kind !== "media") element.setAttribute("data-baddie-text", field.label);
      }
      select(data.selected);
      if (data.scroll) scrollTo({ top: data.scroll, behavior: "instant" });
      if (data.reveal)
        blockElement(selected)?.scrollIntoView({ block: "nearest", behavior: "instant" });
      if (
        data.blocks.some((block) => Object.values(block.fields).some((f) => f.kind === "richtext"))
      )
        import("./rich-text-editor.js").catch(() => {}); // startText reports a failure
    }
    if (data.type === "select" && data.block !== selected) {
      select(data.block);
      blockElement(data.block)?.scrollIntoView({ block: "nearest" });
    }
  });
  send({ type: "ready" });
  return () => {
    stopText();
    stopped.abort();
    resized.disconnect();
    sheet.remove();
    host.remove();
  };
}
