// Connects a page your app renders in preview mode to the Baddiecore editor
// that shows it in a frame, so editors change the page by working on it. Plain
// browser JavaScript, so any framework can load it. See
// docs/headless.md#edit-on-the-page.
//
// Mark each rendered component's root element with data-baddie-component="<component id>",
// and each element that shows a field with data-baddie-field="<field name>".
// Text is then typed in place, and images and files get a button that opens the
// media library. A group entry's field is "<group>/<index>/<field>", as in "cards/0/title".
// fields.js writes these attributes for you. A field marked `hidden` because it is
// empty is shown here, so editors can fill it.
//
// Mark an element that shows a shared item with data-baddie-item="<item id>". Fields
// inside it belong to that item, whose name is the field "name", instead of the component.
// It works anywhere on the page, such as in a footer outside every component.
//
// The bridge never saves. It reports what the editor did, and the CMS answers
// with a fresh render of your page. Messages are {source: "baddiecore", type, …}:
//   to the CMS    ready {items} | select {component?, item?} | edit {component | item, field, value}
//                 move {component, target, after} | editing {on} | scroll {y}
//                 act {action, component? | item?, field?}
//   from the CMS  page {components, items, selected?, item?, scroll, reveal} | select {component?}
// The bridge talks only to the editor at cmsOrigin.

const pageStyle = `
[data-baddie-component] { cursor: pointer; }
[data-baddie-component]:hover { outline: 2px dashed #d4006f; outline-offset: -2px; }
[data-baddie-component][data-baddie-selected] { outline: 2px solid #d4006f; outline-offset: -2px; }
[data-baddie-item]:hover { outline: 2px dashed #6b4000; outline-offset: -2px; }
[data-baddie-item][data-baddie-selected] { outline: 2px solid #6b4000; outline-offset: -2px; }
[data-baddie-text] { cursor: text; }
[data-baddie-text]:hover { background: #d4006f14; }
[data-baddie-text][contenteditable] { outline: 2px solid #d4006f; outline-offset: 3px; white-space: pre-wrap; }
[data-baddie-text]:empty { min-width: 4em; min-height: 1.2em; }
[data-baddie-text]:empty::before { content: attr(data-baddie-text); opacity: .45; }
[data-baddie-file]:empty::before { content: attr(data-baddie-file); opacity: .45; }
[data-baddie-image]:empty:not(img) { display: grid; place-items: center; min-width: 8em; min-height: 6em; outline: 2px dashed; outline-offset: -2px; opacity: .45; }
[data-baddie-image]:empty:not(img)::before { content: attr(data-baddie-image); }
[data-baddie-dragging] { opacity: .35; }
`;
const toolStyle = `
.bar { position: fixed; display: flex; align-items: center; z-index: 2147483647; max-width: 100vw;
  background: #171313; color: #fffdfa; font: 600 12px/1 system-ui, sans-serif; box-shadow: 0 4px 16px #0004; }
.bar[hidden] { display: none; }
b { padding: 0 10px; line-height: 32px; white-space: nowrap; user-select: none; }
b.handle { cursor: grab; touch-action: none; }
.dragging .handle { cursor: grabbing; }
.dragging button { display: none; }
.line { position: fixed; z-index: 2147483646; background: #d4006f; pointer-events: none; }
.line[hidden] { display: none; }
.shared { background: #ffe9ad; color: #3d2500; flex-wrap: wrap; }
.shared span { padding: 8px 10px 8px 0; font-weight: 400; }
.shared button:hover { color: #fffdfa; }
button { all: unset; box-sizing: border-box; min-width: 32px; height: 32px; padding: 0 10px; text-align: center;
  cursor: pointer; white-space: nowrap; }
button:hover, button[aria-pressed="true"] { background: #d4006f; }
button:focus-visible { outline: 2px solid #ff5c9e; outline-offset: -2px; }
button:disabled { opacity: .35; pointer-events: none; }
input { width: 220px; height: 24px; margin: 4px; border: 0; padding: 0 8px; font: 13px system-ui, sans-serif; }
input[aria-invalid="true"] { outline: 2px solid #ff9a62; }
`;
/** The kinds of field that hold something from the media library, with their button's text and action. */
const libraryKinds = { media: ["Image", "image"], file: ["File", "file"] };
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
  const send = (message) =>
    window.parent.postMessage({ source: "baddiecore", ...message }, origin);
  const listen = (target, type, handler, options) =>
    target.addEventListener(type, handler, { ...options, signal: stopped.signal });

  const sheet = document.createElement("style");
  sheet.textContent = pageStyle;
  document.head.append(sheet);
  // The tools live in a shadow root, so your styles and theirs never meet.
  const host = document.createElement("baddie-tools");
  const root = host.attachShadow({ mode: "open" });
  root.innerHTML = `<style>${toolStyle}</style>
    <div class="bar" role="toolbar" aria-label="Component" hidden></div>
    <div class="bar shared" role="toolbar" aria-label="Shared content" hidden></div>
    <div class="bar" role="toolbar" aria-label="Text formatting" hidden></div>
    <div class="line" hidden></div>`;
  const [componentBar, itemBar, textBar] = root.querySelectorAll(".bar");
  const line = root.querySelector(".line");
  document.body.append(host);

  /** What the CMS says about each component: {id, name, region, regions, up, down, fields}. */
  let components = new Map();
  /** The shared items on the page: {id, name, type, live, fields}. */
  let items = new Map();
  let selected;
  /** The element of the shared item the editor clicked last. An item may show more than once. */
  let itemElement;
  /** The image or file the editor clicked last; the toolbar's button changes it. */
  let chosen;
  /** The text being typed: {element, stop, rich?}. */
  let editing;
  /** Stops the drag that is going on. */
  let stopDrag;

  const componentElement = (id) =>
    [...document.querySelectorAll("[data-baddie-component]")].find(
      (element) => element.dataset.baddieComponent === id,
    );
  function fieldAt(target) {
    const element = target.closest("[data-baddie-field]");
    const holder = element?.closest("[data-baddie-item], [data-baddie-component]");
    const { baddieItem: item, baddieComponent: component } = holder?.dataset ?? {};
    const name = element?.dataset.baddieField;
    const field = (item ? items.get(item) : components.get(component))?.fields[name];
    // Messages about the field name its owner, which is an item or a component.
    return field && { element, owner: item ? { item } : { component }, name, field };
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

  /** A button for each kind of library field in `fields`: the one clicked last, or the first. */
  const libraryButtons = (fields, act) =>
    Object.entries(libraryKinds).flatMap(([kind, [text, action]]) => {
      const name =
        fields[chosen]?.kind === kind
          ? chosen
          : Object.keys(fields).find((key) => fields[key].kind === kind);
      return name ? [button(`Change ${fields[name].label}`, text, act(action, name))] : [];
    });

  function showComponentBar() {
    const component = components.get(selected);
    componentBar.hidden = !component;
    if (!component) return;
    const act = (action, field) => () => send({ type: "act", action, component: component.id, field });
    const name = document.createElement("b");
    name.textContent = component.name;
    if (dropPlaces(component).length) {
      name.textContent = `⠿ ${component.name}`;
      name.className = "handle";
      name.title = `Drag to move ${component.name}`;
      name.addEventListener("pointerdown", (event) => startDrag(component, event));
    }
    const up = button(`Move ${component.name} up`, "↑", act("up"));
    const down = button(`Move ${component.name} down`, "↓", act("down"));
    up.disabled = !component.up;
    down.disabled = !component.down;
    componentBar.replaceChildren(
      name,
      up,
      down,
      ...libraryButtons(component.fields, act),
      button(`${component.name} settings`, "Settings", act("settings")),
      button(`Add a component below ${component.name}`, "+ Add", act("add")),
      button(`Remove ${component.name}`, "Remove", act("remove")),
    );
    place();
  }

  /** The components on the page that `component` may be dropped beside. */
  const dropPlaces = (component) =>
    [...components.values()]
      .filter(({ id, region }) => id !== component.id && component.regions.includes(region))
      .map(({ id }) => ({ id, element: componentElement(id) }))
      .filter(({ element }) => element);

  /** Drags a component by its name in the toolbar, with a line where it would land. */
  function startDrag(component, { button, currentTarget: handle, pointerId, clientX, clientY }) {
    if (button !== 0) return;
    stopText();
    const element = componentElement(component.id);
    const places = [...dropPlaces(component), { id: component.id, element }];
    const ended = new AbortController();
    let [x, y] = [clientX, clientY];
    let drop;
    let frame;

    function follow() {
      if (y < 60) scrollBy({ top: -14, behavior: "instant" });
      if (y > innerHeight - 60) scrollBy({ top: 14, behavior: "instant" });
      const boxes = places.map((place) => ({ ...place, box: place.element.getBoundingClientRect() }));
      const distance = ({ box }) =>
        Math.hypot(
          Math.max(box.left - x, 0, x - box.right),
          Math.max(box.top - y, 0, y - box.bottom),
        );
      const { box, ...near } = boxes.reduce((a, b) => (distance(b) < distance(a) ? b : a));
      // Components that share a row are dropped to the left or right of each other.
      const row = boxes.some(
        ({ box: other }) =>
          (other.left >= box.right - 1 || other.right <= box.left + 1) &&
          Math.min(other.bottom, box.bottom) - Math.max(other.top, box.top) > box.height / 2,
      );
      const after = row ? x > box.left + box.width / 2 : y > box.top + box.height / 2;
      drop = near.id === component.id ? undefined : { ...near, after };
      line.hidden = !drop;
      const edge = row ? (after ? box.right : box.left) : after ? box.bottom : box.top;
      const at = Math.max(0, Math.min(edge - 2, (row ? innerWidth : innerHeight) - 4));
      line.style.left = `${row ? at : box.left}px`;
      line.style.top = `${row ? box.top : at}px`;
      line.style.width = `${row ? 4 : box.width}px`;
      line.style.height = `${row ? box.height : 4}px`;
      componentBar.style.left = `${x + 12}px`;
      componentBar.style.top = `${y + 12}px`;
      frame = requestAnimationFrame(follow);
    }
    const on = (target, type, handler) =>
      target.addEventListener(type, handler, { capture: true, signal: ended.signal });
    stopDrag = () => {
      ended.abort();
      stopDrag = undefined;
      if (!frame) return;
      cancelAnimationFrame(frame);
      line.hidden = true;
      componentBar.classList.remove("dragging");
      element.removeAttribute("data-baddie-dragging");
      place();
      send({ type: "editing", on: false });
    };
    handle.setPointerCapture(pointerId);
    on(handle, "pointermove", (event) => {
      x = event.clientX;
      y = event.clientY;
      if (frame || Math.hypot(x - clientX, y - clientY) < 4) return;
      // The CMS keeps this page in place while the component is held, as it does for typing.
      send({ type: "editing", on: true });
      componentBar.classList.add("dragging");
      element.setAttribute("data-baddie-dragging", "");
      follow();
    });
    on(handle, "pointerup", () => {
      if (drop) {
        send({ type: "move", component: component.id, target: drop.id, after: drop.after });
        // Show the new order at once; the page as your app renders it follows.
        drop.element[drop.after ? "after" : "before"](element);
      }
      stopDrag();
    });
    on(handle, "lostpointercapture", () => stopDrag());
    on(window, "keydown", (event) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") stopDrag();
    });
  }

  function showItemBar() {
    const item = items.get(itemElement?.dataset.baddieItem);
    itemBar.hidden = !item;
    if (!item) return;
    const act = (action, field) => () => send({ type: "act", action, item: item.id, field });
    const name = document.createElement("b");
    name.textContent = `${item.type}: ${item.name}`;
    const note = document.createElement("span");
    note.textContent = item.live
      ? "Shared. Once published, changes show on every page that uses it."
      : "Shared, and not live yet. Readers don't see it.";
    itemBar.replaceChildren(
      name,
      note,
      ...libraryButtons(item.fields, act),
      button(`Open ${item.name}`, "Open", act("settings")),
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

  /** Keeps the toolbars at their component and text while the page scrolls or grows. */
  function place() {
    if (componentBar.classList.contains("dragging")) return;
    const at = (bar, element, right) => {
      if (bar.hidden || !element) return;
      const box = element.getBoundingClientRect();
      const x = right ? box.right - bar.offsetWidth : box.left;
      const above = box.top - bar.offsetHeight - (right ? 0 : 8);
      const below = right ? 0 : box.bottom + 8;
      bar.style.left = `${Math.max(0, Math.min(x, innerWidth - bar.offsetWidth))}px`;
      bar.style.top = `${above >= 0 ? above : Math.max(0, right ? Math.min(box.top, box.bottom) : below)}px`;
    };
    at(componentBar, componentElement(selected), true);
    // Below the item, where neither the component's tools nor the text's are.
    if (!itemBar.hidden && itemElement) {
      const box = itemElement.getBoundingClientRect();
      const x = Math.max(0, Math.min(box.left, innerWidth - itemBar.offsetWidth));
      itemBar.style.left = `${x}px`;
      itemBar.style.top = `${Math.max(0, Math.min(box.bottom + 4, innerHeight - itemBar.offsetHeight))}px`;
    }
    at(textBar, editing?.element, false);
  }

  function select(id, item) {
    if (selected !== id || itemElement !== item) chosen = undefined;
    selected = id;
    itemElement = item;
    for (const element of document.querySelectorAll("[data-baddie-selected]"))
      element.removeAttribute("data-baddie-selected");
    // Inside a component, only the item is outlined, so it is clear what is being changed.
    (item ?? componentElement(id))?.setAttribute("data-baddie-selected", "");
    showComponentBar();
    showItemBar();
  }

  function startText({ element, owner, name, field }, event) {
    if (editing?.element === element) return;
    stopText();
    // Rich text replaces what was pressed, so the browser may send no click to select the component.
    const component = element.closest("[data-baddie-component]")?.dataset.baddieComponent;
    const item = owner.item ? element.closest("[data-baddie-item]") : undefined;
    if (selected !== component || itemElement !== item) {
      select(component, item);
      send({ type: "select", component, item: owner.item });
    }
    const change = (value) => {
      field.value = value;
      send({ type: "edit", ...owner, field: name, value });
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
          send({ type: "act", action: "settings", ...owner });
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
  // components are edited instead of followed. Editing starts before the browser
  // places the caret, so the caret lands where the editor clicked.
  listen(
    document,
    "pointerdown",
    (event) => {
      if (event.composedPath().includes(host) || !(event.target instanceof Element)) return;
      if (editing?.element.contains(event.target)) return;
      const hit = event.button === 0 && fieldAt(event.target);
      if (hit && !libraryKinds[hit.field.kind]) startText(hit, event);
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
      const id = event.target.closest("[data-baddie-component]")?.dataset.baddieComponent;
      const item = event.target.closest("[data-baddie-item]");
      select(id, items.has(item?.dataset.baddieItem) ? item : undefined);
      const hit = fieldAt(event.target);
      if (libraryKinds[hit?.field.kind]) {
        chosen = hit.name;
        showComponentBar();
        showItemBar();
      }
      send({ type: "select", component: id, item: itemElement?.dataset.baddieItem });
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
    if (event.origin !== origin || event.source !== window.parent) return;
    const { data } = event;
    if (data?.source !== "baddiecore") return;
    if (data.type === "page") {
      components = new Map(data.components.map((component) => [component.id, component]));
      items = new Map(data.items.map((item) => [item.id, item]));
      for (const element of document.querySelectorAll("[data-baddie-field]")) {
        const field = fieldAt(element)?.field;
        if (!field) continue;
        element.hidden = false;
        element.setAttribute(
          `data-baddie-${libraryKinds[field.kind]?.[1] ?? "text"}`,
          field.label,
        );
      }
      select(
        data.selected,
        [...document.querySelectorAll("[data-baddie-item]")].find(
          (e) => e.dataset.baddieItem === data.item,
        ),
      );
      if (data.scroll) scrollTo({ top: data.scroll, behavior: "instant" });
      if (data.reveal)
        componentElement(selected)?.scrollIntoView({ block: "nearest", behavior: "instant" });
      if (
        [...data.components, ...data.items].some((owner) =>
          Object.values(owner.fields).some((f) => f.kind === "richtext"),
        )
      )
        import("./rich-text-editor.js").catch(() => {}); // startText reports a failure
    }
    if (data.type === "select" && data.component !== selected) {
      select(data.component);
      componentElement(data.component)?.scrollIntoView({ block: "nearest" });
    }
  });
  const shown = [...document.querySelectorAll("[data-baddie-item]")];
  send({ type: "ready", items: [...new Set(shown.map((element) => element.dataset.baddieItem))] });
  return () => {
    stopDrag?.();
    stopText();
    stopped.abort();
    resized.disconnect();
    sheet.remove();
    host.remove();
  };
}
