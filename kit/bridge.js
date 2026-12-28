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
// Mark the element that holds a region's components, and nothing else, with
// data-baddie-region="<region name>". It belongs to the page, or to the component whose
// element it is in. Render it while it is empty too: editors see a box there, to add a
// component or drop one.
//
// Content that starts out of sight, such as a closed accordion or another tab, has to show
// when an editor selects something in it. The bridge opens <details> by itself. For anything
// else, listen for "baddie-reveal", which it fires on the component's element and which bubbles.
//
// Mark an element that shows a shared item with data-baddie-item="<item id>". Fields
// inside it belong to that item, whose name is the field "name", instead of the component.
// It works anywhere on the page, such as in a footer outside every component.
//
// Mark an element that shows a field of the page itself, such as its headline, with
// data-baddie-page beside data-baddie-field. The field "title" is the page title.
//
// The bridge never saves. It reports what the editor did, and the CMS answers
// with a fresh render of your page. Messages are {source: "baddiecore", type, …}:
//   to the CMS    ready {items, reviews, tables} | select {component?, item? | page, field} | edit {component | item | page, field, value}
//                 move {component, target, after} | move {component, region} | editing {on} | scroll {y}
//                 act {action, component? | item? | page? | region?, field?, link?, halves?} | key {key}
//   from the CMS  page {components, regions, items, page {fields, selected?}, selected?, item?, scroll, reveal, asksLinks}
//                 select {component?} | link {link?}, the answer to act link: null removes the link
//                 review {changed, items} | show {component | item} | turn {pages}
//                 focus {}, when this page replaces one that had the keyboard
// The CMS answers "ready" with "page" to edit, or with "review" for a reviewer, who only reads.
// In them, a region is a key that the CMS makes, since two components can each have a region
// of the same name.
// The bridge talks only to the editor at cmsOrigin.

// One color for each level of components inside components, the same as in the CMS's form.
const levelColors = ["#d4006f", "#0b6bcb", "#0a7f4f", "#8a7000", "#c2500a"];
const pageStyle = `
:root { --baddie-color: ${levelColors[0]}; }
${levelColors.map((color, i) => `[data-baddie-level="${i + 1}"] { --baddie-color: ${color}; }`).join("\n")}
[data-baddie-component] { cursor: pointer; }
[data-baddie-component]:hover:not(:has([data-baddie-component]:hover)) { outline: 2px dashed var(--baddie-color); outline-offset: -2px; }
[data-baddie-pointed] { outline: 2px dashed var(--baddie-color); outline-offset: -2px; }
[data-baddie-component][data-baddie-selected] { outline: 2px solid var(--baddie-color); outline-offset: -2px; }
[data-baddie-item]:hover { outline: 2px dashed #6b4000; outline-offset: -2px; }
[data-baddie-item][data-baddie-selected] { outline: 2px solid #6b4000; outline-offset: -2px; }
[data-baddie-page][data-baddie-field][data-baddie-selected] { outline: 2px solid var(--baddie-color); outline-offset: 3px; }
[data-baddie-text] { cursor: text; }
[data-baddie-text]:hover { background: color-mix(in srgb, var(--baddie-color) 8%, transparent); }
[data-baddie-text][contenteditable] { outline: 2px solid var(--baddie-color); outline-offset: 3px; white-space: pre-wrap; }
[data-baddie-text][contenteditable] :is(td, th) { min-width: 3em; outline: 1px dashed color-mix(in srgb, var(--baddie-color) 50%, transparent); }
[data-baddie-text] .selectedCell { background: color-mix(in srgb, var(--baddie-color) 20%, transparent); }
[data-baddie-text]:empty { min-width: 4em; min-height: 1.2em; }
[data-baddie-text]:empty::before { content: attr(data-baddie-text); opacity: .45; }
[data-baddie-file]:empty::before { content: attr(data-baddie-file); opacity: .45; }
[data-baddie-image]:empty:not(img) { display: grid; place-items: center; min-width: 8em; min-height: 6em; outline: 2px dashed; outline-offset: -2px; opacity: .45; }
[data-baddie-image]:empty:not(img)::before { content: attr(data-baddie-image); }
[data-baddie-empty] { display: grid !important; place-items: center; min-height: 72px; cursor: pointer; outline: 2px dashed color-mix(in srgb, var(--baddie-color) 50%, transparent); outline-offset: -4px; }
[data-baddie-empty]:hover { background: color-mix(in srgb, var(--baddie-color) 8%, transparent); }
[data-baddie-empty]::before { content: attr(data-baddie-empty); padding: 8px; font: 600 13px/1.4 system-ui, sans-serif; color: var(--baddie-color); text-align: center; }
[data-baddie-dragging] { opacity: .35; }
`;
/** For a reviewer: marks the components that differ from the live page, and nothing else. */
const reviewStyle = `
[data-baddie-changed] { outline: 2px solid ${levelColors[0]}; outline-offset: 2px; }
[data-baddie-shown] { outline-width: 4px; }
`;
const toolStyle = `
.bar { position: fixed; display: flex; flex-wrap: wrap; align-items: center; z-index: 2147483647; width: max-content; max-width: 100vw;
  background: #171313; color: #fffdfa; font: 600 12px/1 system-ui, sans-serif; box-shadow: 0 4px 16px #0004; }
.bar[hidden] { display: none; }
b { padding: 0 10px; line-height: 32px; white-space: nowrap; user-select: none; }
b.handle { cursor: grab; touch-action: none; }
.dragging .handle { cursor: grabbing; }
.dragging button { display: none; }
.line { position: fixed; z-index: 2147483646; background: var(--baddie-color); pointer-events: none; }
.line[hidden] { display: none; }
.line.into { background: color-mix(in srgb, var(--baddie-color) 20%, transparent); outline: 2px solid var(--baddie-color); outline-offset: -2px; }
.text { flex-direction: column; flex-wrap: nowrap; align-items: stretch; }
.row { display: flex; flex-wrap: wrap; }
.row + .row { border-top: 1px solid #fffdfa40; }
.note { max-width: 60ch; padding: 8px 10px; font-weight: 400; line-height: 1.4; }
.shared { background: #ffe9ad; color: #3d2500; }
.shared span { padding: 8px 10px 8px 0; font-weight: 400; }
.shared button:hover { color: #fffdfa; }
button { all: unset; box-sizing: border-box; min-width: 32px; height: 32px; padding: 0 10px; text-align: center;
  cursor: pointer; white-space: nowrap; }
button:hover, button[aria-pressed="true"] { background: #d4006f; }
button:focus-visible { outline: 2px solid #ff5c9e; outline-offset: -2px; }
button:disabled { opacity: .35; pointer-events: none; }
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
    <div class="bar" role="toolbar" aria-label="Component" hidden></div>
    <div class="bar shared" role="toolbar" aria-label="Shared content" hidden></div>
    <div class="bar text" role="toolbar" aria-label="Text formatting" hidden></div>
    <div class="line" hidden></div>`;
  const [componentBar, itemBar, textBar] = root.querySelectorAll(".bar");
  const line = root.querySelector(".line");
  document.body.append(host);

  /** What the CMS says about each component: {id, name, parent?, region, regions, up, down, split, fields}. */
  let components = new Map();
  /** The regions without a component that could hold one: {key, name, parent?, element}. */
  let emptyRegions = [];
  /** The shared items on the page: {id, name, type, live, fields}. */
  let items = new Map();
  /** The fields of the page itself, by name. */
  let pageFields = {};
  let selected;
  /** The element of the shared item the editor clicked last. An item may show more than once. */
  let itemElement;
  /** The element of the page's own field that the editor clicked last. */
  let pageElement;
  /** The image or file the editor clicked last; the toolbar's button changes it. */
  let chosen;
  let reviewing = false;
  /** The text being typed: {element, owner, name, stop, rich?, linking?}. */
  let editing;
  /** Whether the CMS has a form for links. One from before it does not say so. */
  let asksLinks = false;
  /** Stops the drag that is going on. */
  let stopDrag;

  const componentAt = (element) =>
    element?.closest("[data-baddie-component]")?.dataset.baddieComponent;
  const isShown = (element) => element.checkVisibility();
  /** Everything marked as this component, such as a tab's label and its panel. */
  const componentElements = (id) =>
    [...document.querySelectorAll("[data-baddie-component]")].filter(
      (element) => element.dataset.baddieComponent === id,
    );
  const itemElements = (id) =>
    [...document.querySelectorAll("[data-baddie-item]")].filter(
      (element) => element.dataset.baddieItem === id,
    );
  const componentElement = (id) => {
    const elements = componentElements(id);
    return elements.find(isShown) ?? elements[0];
  };
  /** How deep a component is, counting one placed directly on the page as 1. */
  function levelOf(id) {
    const component = components.get(id);
    return component ? levelOf(component.parent) + 1 : 0;
  }
  /** Brings a component into sight when it is in a closed part of the page. */
  function reveal(id) {
    for (const element of componentElements(id)) {
      const own = [...element.querySelectorAll("details")].filter((d) => componentAt(d) === id);
      if (own.length === 1) own[0].open = true;
      for (let at = element.closest("details"); at; at = at.parentElement.closest("details"))
        at.open = true;
      element.dispatchEvent(new CustomEvent("baddie-reveal", { bubbles: true }));
    }
  }
  /** Shows a box in each region that has no component yet and could hold one. */
  function markEmptyRegions(regions) {
    for (const element of document.querySelectorAll("[data-baddie-empty]")) {
      element.removeAttribute("data-baddie-empty");
      element.removeAttribute("data-baddie-level");
    }
    const elements = [...document.querySelectorAll("[data-baddie-region]")];
    emptyRegions = regions
      .filter(({ empty }) => empty)
      .flatMap((region) => {
        const element = elements.find(
          (e) => e.dataset.baddieRegion === region.name && componentAt(e) === region.parent,
        );
        element?.setAttribute("data-baddie-empty", `+ Add a component to ${region.label}`);
        element?.setAttribute("data-baddie-level", levelOf(region.parent) + 1);
        return element ? [{ ...region, element }] : [];
      });
  }
  function fieldAt(target) {
    const element = target.closest("[data-baddie-field]");
    const name = element?.dataset.baddieField;
    if (element?.hasAttribute("data-baddie-page")) {
      const field = pageFields[name];
      return field && { element, owner: { page: true }, name, field };
    }
    const holder = element?.closest("[data-baddie-item], [data-baddie-component]");
    const { baddieItem: item, baddieComponent: component } = holder?.dataset ?? {};
    const field = (item ? items.get(item) : components.get(component))?.fields[name];
    // Messages about the field name its owner: an item, a component or the page.
    return field && { element, owner: item ? { item } : { component }, name, field };
  }

  /** Outlines a component on the page while the pointer is on its button. */
  function pointing(element, id) {
    element.addEventListener("pointerenter", () =>
      componentElement(id)?.setAttribute("data-baddie-pointed", ""),
    );
    element.addEventListener("pointerleave", () =>
      componentElement(id)?.removeAttribute("data-baddie-pointed"),
    );
    return element;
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
    componentBar.hidden = !component && !pageElement;
    if (!component) return showPageTools();
    const act = (action, field) => () =>
      send({ type: "act", action, component: component.id, field });
    const name = document.createElement("b");
    name.textContent = component.name;
    if (dropPlaces(component).length) {
      name.textContent = `⠿ ${component.name}`;
      name.className = "handle";
      name.title = `Drag to move ${component.name}`;
      name.addEventListener("pointerdown", (event) => startDrag(component, event));
    }
    const parent = components.get(component.parent);
    const up = button(`Move ${component.name} up`, "↑", act("up"));
    const down = button(`Move ${component.name} down`, "↓", act("down"));
    up.disabled = !component.up;
    down.disabled = !component.down;
    componentBar.replaceChildren(
      ...(parent
        ? [
            pointing(
              button(`Select ${parent.name}, which this is in`, `‹ ${parent.name}`, () => {
                stopText();
                select(parent.id);
                send({ type: "select", component: parent.id });
              }),
              parent.id,
            ),
          ]
        : []),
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

  /** The tools for a field of the page itself take the place of the component's. */
  function showPageTools() {
    if (!pageElement) return;
    const act = (action, field) => () => send({ type: "act", action, page: true, field });
    const name = document.createElement("b");
    name.textContent = "Page";
    componentBar.replaceChildren(
      name,
      ...libraryButtons(pageFields, act),
      button("Page settings", "Settings", act("settings")),
    );
    place();
  }

  /** Where `component` may be dropped: beside other components, and in empty regions. */
  const dropPlaces = (component) =>
    [
      ...[...components.values()]
        .filter(({ id, region }) => id !== component.id && component.regions.includes(region))
        .map(({ id, region }) => ({ id, region, element: componentElement(id) })),
      ...emptyRegions
        .filter(({ key }) => component.regions.includes(key))
        .map(({ key, parent, element }) => ({ region: key, parent, element })),
    ].filter(({ element }) => element);
  /** The place that a drag at (x, y) is over or nearest to, with its box. */
  function nearestPlace(places, dragged, x, y) {
    const shown = places
      .filter(({ id, element }) => id === dragged || isShown(element))
      .map((place) => {
        const box = place.element.getBoundingClientRect();
        const distance = Math.hypot(
          Math.max(box.left - x, 0, x - box.right),
          Math.max(box.top - y, 0, y - box.bottom),
        );
        return { ...place, box, distance };
      });
    // Over a component that this one can't be beside but can be in, only the places in it count…
    let within = shown;
    let at = document.elementFromPoint(x, y)?.closest("[data-baddie-component]");
    for (; at; at = at.parentElement.closest("[data-baddie-component]")) {
      const over = componentAt(at);
      if (shown.some(({ id }) => id === over)) break;
      const elements = componentElements(over);
      const inside = shown.filter((place) => elements.some((e) => e.contains(place.element)));
      if (!inside.length) continue;
      within = inside;
      break;
    }
    // …and of places inside each other, which can be equally near, the innermost one is meant…
    const near = within.reduce((a, b) =>
      b.distance < a.distance || (b.distance === a.distance && a.element.contains(b.element))
        ? b
        : a,
    );
    // …except along the top and bottom edge of a component, which is how to drop beside a
    // component that is filled by what is inside it.
    const around = shown.filter(
      ({ id, element, box, distance }) =>
        id &&
        id !== dragged &&
        distance === 0 &&
        element !== near.element &&
        element.contains(near.element) &&
        Math.min(y - box.top, box.bottom - y) < 10,
    );
    const place = around.find((a) => around.every((b) => a.element.contains(b.element))) ?? near;
    // Components that share a row are dropped to the left or right of each other.
    const row = shown.some(
      ({ id, region, box }) =>
        id &&
        region === place.region &&
        (box.left >= place.box.right - 1 || box.right <= place.box.left + 1) &&
        Math.min(box.bottom, place.box.bottom) - Math.max(box.top, place.box.top) >
          place.box.height / 2,
    );
    return { ...place, row };
  }

  /** Drags a component by its name in the toolbar, with a line where it would land. */
  function startDrag(component, { button, currentTarget: handle, pointerId, clientX, clientY }) {
    if (button !== 0) return;
    stopText();
    const element = componentElement(component.id);
    const places = [
      ...dropPlaces(component),
      { id: component.id, region: component.region, element },
    ];
    const ended = new AbortController();
    let [x, y] = [clientX, clientY];
    let drop;
    let frame;
    /** The component under the pointer, and since when. */
    let over;
    let since = 0;

    function follow() {
      if (y < 60) scrollBy({ top: -14, behavior: "instant" });
      if (y > innerHeight - 60) scrollBy({ top: 14, behavior: "instant" });
      // Resting on a closed part of the page, such as an accordion section, opens it.
      const under = componentAt(document.elementFromPoint(x, y));
      if (under !== over) [over, since] = [under, Date.now()];
      else if (since && Date.now() - since > 600) {
        since = 0;
        if (over && over !== component.id) reveal(over);
      }
      const { box, row, ...near } = nearestPlace(places, component.id, x, y);
      const after = row ? x > box.left + box.width / 2 : y > box.top + box.height / 2;
      drop = near.id === component.id ? undefined : { ...near, after };
      line.hidden = !drop;
      line.classList.toggle("into", !near.id);
      const level = near.id ? levelOf(near.id) : levelOf(near.parent) + 1;
      line.style.setProperty("--baddie-color", levelColors[level - 1]);
      frame = requestAnimationFrame(follow);
      componentBar.style.left = `${x + 12}px`;
      componentBar.style.top = `${y + 12}px`;
      if (!near.id) {
        for (const side of ["left", "top", "width", "height"]) line.style[side] = `${box[side]}px`;
        return;
      }
      const edge = row ? (after ? box.right : box.left) : after ? box.bottom : box.top;
      const at = Math.max(0, Math.min(edge - 2, (row ? innerWidth : innerHeight) - 4));
      line.style.left = `${row ? at : box.left}px`;
      line.style.top = `${row ? box.top : at}px`;
      line.style.width = `${row ? 4 : box.width}px`;
      line.style.height = `${row ? box.height : 4}px`;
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
      // Show the new order at once; the page as your app renders it follows.
      if (drop?.id) {
        send({ type: "move", component: component.id, target: drop.id, after: drop.after });
        drop.element[drop.after ? "after" : "before"](element);
      } else if (drop) {
        send({ type: "move", component: component.id, region: drop.region });
        drop.element.removeAttribute("data-baddie-empty");
        drop.element.append(element);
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
    if (asksLinks && editing.field.features.includes("link")) {
      const tool = button("Link", "Link", askLink);
      tool.setAttribute("aria-pressed", String(rich.active("link")));
      tool.disabled = !rich.canLink();
      tools.push(tool);
    }
    if (editing.field.features.includes("table")) {
      const tool = button("Table", "Table", () => rich.insertTable());
      tool.disabled = !rich.canInsertTable();
      tools.push(tool);
    }
    // A group entry, a shared item and the page have no component to put beside them.
    const component = components.get(editing.owner.component);
    if (component?.split && !editing.name.includes("/")) {
      const halves = rich.split();
      const tool = button("Split here, to put something in between", "Split", () => {
        const { owner, name } = editing;
        stopText();
        send({ type: "act", action: "split", ...owner, field: name, halves });
      });
      tool.disabled = !halves;
      tools.push(tool);
    }
    const tableTools = rich.tableTools().map(({ id, label, keys, pressed, disabled, run }) => {
      const tool = button(label, label, run);
      tool.dataset.table = id;
      if (keys) tool.title = keys;
      if (pressed !== undefined) tool.setAttribute("aria-pressed", String(pressed));
      tool.disabled = !!disabled;
      return tool;
    });
    const rows = [tools, tableTools].filter((row) => row.length);
    if (editing.notes?.length) {
      const note = document.createElement("span");
      note.className = "note";
      note.setAttribute("role", "status");
      note.textContent = editing.notes.join(" ");
      rows.push([note]);
    }
    textBar.replaceChildren(
      ...rows.map((items) => {
        const row = document.createElement("div");
        row.className = "row";
        row.append(...items);
        return row;
      }),
    );
    place();
  }
  /** Asks the CMS where the link leads. It has the list of pages, and answers with a link message. */
  function askLink() {
    const { rich, owner, name } = editing;
    if (!asksLinks || !rich?.canLink()) return;
    editing.linking = true;
    send({ type: "act", action: "link", ...owner, field: name, link: rich.link() });
  }

  /** Keeps the toolbars at their component and text while the page scrolls or grows. */
  function place() {
    if (componentBar.classList.contains("dragging")) return;
    const at = (bar, element, right) => {
      if (bar.hidden || !element) return;
      bar.style.visibility = isShown(element) ? "" : "hidden";
      const box = element.getBoundingClientRect();
      const x = right ? box.right - bar.offsetWidth : box.left;
      const above = box.top - bar.offsetHeight - (right ? 0 : 8);
      const below = right ? 0 : box.bottom + 8;
      bar.style.left = `${Math.max(0, Math.min(x, innerWidth - bar.offsetWidth))}px`;
      bar.style.top = `${above >= 0 ? above : Math.max(0, right ? Math.min(box.top, box.bottom) : below)}px`;
    };
    at(componentBar, componentElement(selected) ?? pageElement, true);
    // Below the item, where neither the component's tools nor the text's are.
    if (!itemBar.hidden && itemElement) {
      const box = itemElement.getBoundingClientRect();
      const x = Math.max(0, Math.min(box.left, innerWidth - itemBar.offsetWidth));
      itemBar.style.left = `${x}px`;
      itemBar.style.top = `${Math.max(0, Math.min(box.bottom + 4, innerHeight - itemBar.offsetHeight))}px`;
    }
    at(textBar, editing?.element, false);
    // The tools for a table are wide. What they would half cover comes back after the text.
    const [text, own] = [textBar, componentBar].map((bar) => bar.getBoundingClientRect());
    if (own.left < text.right && own.right > text.left && own.top < text.bottom && own.bottom > text.top)
      componentBar.style.visibility = "hidden";
  }

  function select(id, item, ofPage) {
    if (selected !== id || itemElement !== item || pageElement !== ofPage) chosen = undefined;
    selected = id;
    itemElement = item;
    pageElement = ofPage;
    for (const mark of ["data-baddie-selected", "data-baddie-pointed"])
      for (const element of document.querySelectorAll(`[${mark}]`)) element.removeAttribute(mark);
    // Inside a component, only the item is outlined, so it is clear what is being changed.
    if (id !== undefined) reveal(id);
    (ofPage ?? item ?? componentElement(id))?.setAttribute("data-baddie-selected", "");
    showComponentBar();
    showItemBar();
  }

  /** Edits a text on the page: where the pointer went down, or from the end by keyboard. */
  function startText({ element, owner, name, field }, event) {
    if (editing?.element === element) return;
    stopText();
    // Rich text replaces what was pressed, so the browser may send no click to select the component.
    const component = owner.page ? undefined : componentAt(element);
    const item = owner.item ? element.closest("[data-baddie-item]") : undefined;
    const ofPage = owner.page ? element : undefined;
    if (selected !== component || itemElement !== item || pageElement !== ofPage) {
      select(component, item, ofPage);
      send({
        type: "select",
        component,
        item: owner.item,
        ...(owner.page && { page: true, field: name }),
      });
    }
    const change = (value) => {
      field.value = value;
      send({ type: "edit", ...owner, field: name, value });
      place();
    };
    send({ type: "editing", on: true });
    if (field.kind === "richtext") {
      const current = { element, owner, name, field, stop: () => current.rich?.stop() };
      editing = current;
      const at = event && { x: event.clientX, y: event.clientY };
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
            onLink: askLink,
            onTools: () => {
              const tool = textBar.querySelector("[data-table]:enabled") ?? textBar.querySelector("button:enabled");
              tool?.focus();
            },
            onPasted: (notes) => {
              current.notes = notes;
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
    // A new component's required text is its label, for the editor to replace by typing.
    const starter = field.value === field.label;
    if (!event) {
      element.focus();
      getSelection().selectAllChildren(element);
      if (!starter) getSelection().collapseToEnd();
    } else if (starter)
      element.addEventListener("pointerup", () => getSelection().selectAllChildren(element), { once: true });
    editing = {
      element,
      owner,
      name,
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

  /** Selects what an element on the page shows: a component, a shared item or a field. */
  function selectAt(element) {
    const hit = fieldAt(element);
    if (hit?.owner.page) {
      select(undefined, undefined, hit.element);
      chosen = hit.name;
      showComponentBar();
      return send({ type: "select", page: true, field: hit.name });
    }
    const id = componentAt(element);
    const item = element.closest("[data-baddie-item]");
    select(id, items.has(item?.dataset.baddieItem) ? item : undefined);
    if (libraryKinds[hit?.field.kind]) {
      chosen = hit.name;
      showComponentBar();
      showItemBar();
    }
    send({ type: "select", component: id, item: itemElement?.dataset.baddieItem });
  }

  // By keyboard, Tab goes from component to component, and between fields while one is edited.
  // Enter edits. The page's own links are no stops, since they are not followed here.
  const controls = "a[href], button, input, select, textarea, summary";
  /** What Tab stops at, in the order of the page. */
  function stops() {
    const marks =
      "[data-baddie-component], [data-baddie-item], [data-baddie-page], [data-baddie-empty]";
    const seen = new Set();
    return [...document.querySelectorAll(`${marks}, [data-baddie-interactive]`)].flatMap(
      (element) => {
        if (!isShown(element)) return [];
        const { baddieComponent: component, baddieItem: item } = element.dataset;
        if (element.hasAttribute("data-baddie-interactive"))
          return element.matches(controls)
            ? [element]
            : [...element.querySelectorAll(controls)].filter(isShown);
        if (component === undefined && item === undefined)
          return element.hasAttribute("data-baddie-page") && !fieldAt(element) ? [] : [element];
        const key = component === undefined ? `item ${item}` : `component ${component}`;
        // A tab's label and its panel are both marked as the tab; the first one stands for it.
        if (seen.has(key) || !(components.has(component) || items.has(item))) return [];
        seen.add(key);
        return [element];
      },
    );
  }
  const shownFields = () =>
    [...document.querySelectorAll("[data-baddie-field]")].filter((e) => isShown(e) && fieldAt(e));
  /** What the keys act on: the focused element, or after a click what was selected. */
  function focused() {
    const marks = ["component", "item", "field", "empty"].map((mark) => `[data-baddie-${mark}]`);
    const active = document.activeElement;
    if (active.matches(marks.join()) || active.closest("[data-baddie-interactive]")) return active;
    return pageElement ?? itemElement ?? componentElement(selected);
  }
  function focusOn(element) {
    if (!element) return;
    if (!element.matches(controls)) element.tabIndex = -1;
    element.focus();
  }
  /** Focuses what a field belongs to. A field of the page itself stands for itself. */
  const focusOwner = (element, owner) =>
    focusOn(
      owner.page
        ? element
        : element.closest(owner.item ? "[data-baddie-item]" : "[data-baddie-component]"),
    );
  function goTo(element) {
    focusOn(element);
    if (element.closest("[data-baddie-interactive]")) return;
    if (emptyRegions.some((region) => region.element === element)) select();
    else selectAt(element);
  }
  function moveFocus(event) {
    const inText = editing;
    if (inText?.rich?.usesTab(event.shiftKey)) return;
    const from = inText?.element ?? focused();
    const byField =
      inText || (from && fieldAt(from)?.element === from && !from.hasAttribute("data-baddie-page"));
    const list = byField ? shownFields() : stops();
    const at = list.indexOf(from);
    const next =
      at < 0 ? (event.shiftKey ? list.at(-1) : list[0]) : list[at + (event.shiftKey ? -1 : 1)];
    event.stopPropagation();
    stopText();
    if (!next) {
      // From here the browser goes on to what comes after the page in the CMS, or before it.
      leaving = true;
      (event.shiftKey ? before : after).focus();
      leaving = false;
      return;
    }
    event.preventDefault();
    const hit = byField && fieldAt(next);
    if (hit && !libraryKinds[hit.field.kind]) startText(hit);
    else goTo(next);
  }
  /** Edits what is focused: its first text, else its picture or file, else its settings. */
  function open(element) {
    const own = fieldAt(element);
    const holder = own?.element === element ? undefined : element;
    const hits = holder
      ? shownFields()
          .filter((e) => holder.contains(e))
          .map(fieldAt)
          .filter(({ owner }) =>
            holder === itemElement
              ? owner.item === itemElement.dataset.baddieItem
              : owner.component === selected,
          )
      : [own];
    const text = hits.find(({ field }) => !libraryKinds[field.kind]);
    if (text) return startText(text);
    const owner = itemElement ? { item: itemElement.dataset.baddieItem } : { component: selected };
    if (!hits.length) return send({ type: "act", action: "settings", ...owner });
    const [{ owner: of, name, field }] = hits;
    send({ type: "act", action: libraryKinds[field.kind][1], ...of, field: name });
  }
  function useKey(event) {
    const element = focused();
    if (!element) return;
    const empty = emptyRegions.find((region) => region.element === element);
    const component = itemElement ? undefined : components.get(selected);
    const act = (action) => component && send({ type: "act", action, component: component.id });
    const bar = itemBar.hidden ? componentBar : itemBar;
    const keys = {
      Enter: () =>
        empty ? send({ type: "act", action: "add", region: empty.key }) : open(element),
      Escape: () => {
        const field = fieldAt(element);
        if (field?.element === element && !field.owner.page) focusOwner(element, field.owner);
        else goTo(componentElement(component?.parent) ?? element);
      },
      "Alt+ArrowUp": () => component?.up && act("up"),
      "Alt+ArrowDown": () => component?.down && act("down"),
      "+": () => act("add"),
      Delete: () => act("remove"),
      Backspace: () => act("remove"),
      "Alt+F10": () => bar.querySelector("button:not(:disabled)")?.focus(),
    };
    const key = `${event.altKey ? "Alt+" : ""}${event.key}`;
    if (!Object.hasOwn(keys, key) || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    event.stopPropagation();
    keys[key]();
  }
  // Tab into the page lands on one of these first, and goes on to what was selected.
  let leaving = false;
  const [before, after] = [0, 1].map((last) => {
    const edge = document.createElement("div");
    edge.tabIndex = 0;
    edge.style.cssText =
      "position: fixed; width: 1px; height: 1px; opacity: 0; pointer-events: none;";
    listen(edge, "focus", () => {
      if (leaving) return;
      const list = stops();
      const current = pageElement ?? itemElement ?? componentElement(selected);
      const next = list.includes(current) ? current : list.at(last ? -1 : 0);
      if (next) goTo(next);
    });
    return edge;
  });
  document.body.prepend(before);
  document.body.append(after);
  // Escape in the tools goes back to what they belong to.
  listen(root, "keydown", (event) => {
    if (event.key === "Escape" && textBar.contains(event.target)) {
      event.stopPropagation();
      editing?.rich.focus();
      return;
    }
    if (
      event.key !== "Escape" ||
      !(componentBar.contains(event.target) || itemBar.contains(event.target))
    )
      return;
    event.stopPropagation();
    focusOn(pageElement ?? itemElement ?? componentElement(selected));
  });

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
      if (reviewing) {
        // Menus, tabs and accordions work, but a link would leave the page under review.
        const link = event.target.closest("a[href]");
        if (!link || link.getAttribute("href").startsWith("#")) return;
        event.preventDefault();
        event.stopPropagation();
        return;
      }
      // The app's own controls, such as a theme switch, keep working while editing.
      if (event.target.closest("[data-baddie-interactive]")) return;
      event.preventDefault();
      event.stopPropagation();
      const empty = emptyRegions.find(({ element }) => element === event.target);
      if (empty) return send({ type: "act", action: "add", region: empty.key });
      selectAt(event.target);
    },
    { capture: true },
  );
  listen(
    document,
    "keydown",
    (event) => {
      if (event.composedPath().includes(host)) return;
      if (reviewing) {
        // The CMS's shortcuts keep working after a click on the page.
        const typing = event.target.closest?.("input, textarea, select, [contenteditable]");
        if (!typing && !event.metaKey && !event.ctrlKey && !event.altKey)
          send({ type: "key", key: event.key });
        return;
      }
      if (event.key === "Tab" && !event.altKey && !event.ctrlKey && !event.metaKey)
        return moveFocus(event);
      if (editing) {
        if (
          event.key !== "Escape" &&
          (event.key !== "Enter" || editing.rich || editing.field.kind === "textarea")
        )
          return;
        event.preventDefault();
        const { element, owner } = editing;
        stopText();
        focusOwner(element, owner);
      } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z") {
        event.preventDefault();
        send({ type: "act", action: event.shiftKey ? "redo" : "undo" });
      } else if (!event.target.closest("[data-baddie-interactive]")) useKey(event);
    },
    { capture: true },
  );
  listen(window, "blur", () => {
    // Focus moved to the CMS around the frame, and not to its form for this text's link.
    if (!document.hasFocus() && !editing?.linking) stopText();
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
      asksLinks = data.asksLinks === true;
      pageFields = data.page?.fields ?? {}; // a CMS from before editable page fields sends none
      for (const element of document.querySelectorAll("[data-baddie-component]"))
        element.setAttribute("data-baddie-level", levelOf(componentAt(element)));
      markEmptyRegions(data.regions ?? []); // a CMS from before nested components sends none
      for (const element of document.querySelectorAll("[data-baddie-field]")) {
        const field = fieldAt(element)?.field;
        if (!field) continue;
        element.hidden = false;
        element.setAttribute(`data-baddie-${libraryKinds[field.kind]?.[1] ?? "text"}`, field.label);
      }
      select(
        data.selected,
        [...document.querySelectorAll("[data-baddie-item]")].find(
          (e) => e.dataset.baddieItem === data.item,
        ),
        [...document.querySelectorAll("[data-baddie-page]")].find(
          (e) => e.dataset.baddieField === data.page?.selected,
        ),
      );
      for (const [id, { name }] of components) {
        const element = componentElement(id);
        if (!element || element.matches("[role], [aria-label]")) continue;
        element.setAttribute("role", "group");
        element.setAttribute("aria-label", name);
      }
      if (data.scroll) scrollTo({ top: data.scroll, behavior: "instant" });
      if (data.reveal)
        componentElement(selected)?.scrollIntoView({ block: "nearest", behavior: "instant" });
      if (
        [...data.components, ...data.items, { fields: pageFields }].some((owner) =>
          Object.values(owner.fields).some((f) => f.kind === "richtext"),
        )
      )
        import("./rich-text-editor.js").catch(() => {}); // startText reports a failure
    }
    if (data.type === "review") {
      reviewing = true;
      sheet.textContent = reviewStyle;
      const changed = [...data.changed.flatMap(componentElements), ...data.items.flatMap(itemElements)];
      for (const element of changed) element.setAttribute("data-baddie-changed", "");
    }
    if (data.type === "show") {
      for (const element of document.querySelectorAll("[data-baddie-shown]"))
        element.removeAttribute("data-baddie-shown");
      const [item] = data.item ? itemElements(data.item) : [];
      reveal(item ? componentAt(item) : data.component);
      const element = item ?? componentElement(data.component);
      element?.setAttribute("data-baddie-shown", "");
      element?.scrollIntoView({ block: "center", behavior: "instant" });
    }
    if (data.type === "turn") scrollBy({ top: innerHeight * data.pages });
    if (data.type === "focus" && !editing) focusOn(pageElement ?? itemElement ?? componentElement(selected));
    if (data.type === "link" && editing?.linking) {
      editing.linking = false;
      window.focus();
      editing.rich.setLink(data.link);
      showTextBar();
    }
    if (data.type === "select" && data.component !== selected) {
      select(data.component);
      componentElement(data.component)?.scrollIntoView({ block: "nearest" });
    }
  });
  const shown = [...document.querySelectorAll("[data-baddie-item]")];
  send({
    type: "ready",
    items: [...new Set(shown.map((element) => element.dataset.baddieItem))],
    tables: true, // a kit from before tables leaves them out, and its editor would drop the whole text
    reviews: true, // a kit from before the CMS's review view says nothing
  });
  return () => {
    stopDrag?.();
    stopText();
    stopped.abort();
    resized.disconnect();
    sheet.remove();
    before.remove();
    after.remove();
    host.remove();
  };
}
