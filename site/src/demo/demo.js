// The CMS side of the demo. The page in the frame runs the kit's real bridge, and this answers it
// as the page editor does (web/src/admin/PageEditor.tsx and AppPreview.tsx), with the admin's own
// rules for placing components and checking fields. Only saving and publishing are pretend: they
// stay in this tab.
import { fieldIssues } from "/cms/admin/fieldIssues.js";
import { componentsIn, placeKey, placesFor, placesOf } from "/cms/lib/components.js";
import { pageFields, setField, starterFields } from "/cms/lib/fields.js";
import { el } from "./el.js";

const $ = (selector) => document.querySelector(selector);
const editFrame = $("#edit-frame"), liveFrame = $("#live-frame");
const form = $("#demo-form"), panel = $("#demo-panel");
const addDialog = $("#demo-add"), mediaDialog = $("#demo-media");

const { page, template, component_types: types, media } = await (await fetch("/demo/content.json")).json();
let draft = page, published, past = [], future = [];
// The header starts selected, so its tools show that the page can be edited.
let selected = page.components[0].id, onPage = true, panelOpen = false;
/** Whether someone types or drags in the frame, which the page must not be rendered under. */
let working = false;
let unsaved = false, timer, lastEdit = 0, lastField;

const typeOf = (component) => types.find(({ id }) => id === component.type_id);
const find = (id) => draft.components.find((component) => component.id === id);
const places = () => placesOf(draft.components, template, types);
const blocked = () => fieldIssues(draft, template, types)[0];

// ---------- Editing ----------

/** Changes the components. Typing in one field without a pause is one step to undo. */
function update(components, field) {
  if (!field || field !== lastField || Date.now() - lastEdit > 1000) past.push(draft.components);
  lastEdit = Date.now();
  lastField = field;
  future = [];
  apply(components, !field);
}
function apply(components, now) {
  draft = { ...draft, components };
  if (!find(selected)) selected = undefined;
  unsaved = true;
  if (now) {
    working = false;
    render();
  }
  saveSoon();
  showState();
}
function saveSoon() {
  clearTimeout(timer);
  timer = setTimeout(() => {
    save();
    render();
  }, 500);
}
function save() {
  if (unsaved && !blocked()) {
    draft = { ...draft, revision: draft.revision + 1 };
    unsaved = false;
  }
  showState();
}
function step(from, to) {
  if (!from.length) return;
  to.push(draft.components);
  lastField = undefined;
  apply(from.pop(), true);
  showFields();
}
function edit(id, name, value) {
  update(draft.components.map((c) => (c.id === id ? { ...c, fields: setField(c.fields, name, value) } : c)), `${id}/${name}`);
}
function move(id, by) {
  const siblings = componentsIn(draft.components, find(id).region);
  const other = siblings[siblings.findIndex((c) => c.id === id) + by];
  if (other) drop(id, { target: other.id, after: by > 0 });
}
function drop(id, { target, after, region }) {
  const component = find(id);
  const key = region ?? placeKey(find(target));
  const place = placesFor(component, draft.components, places()).find((p) => p.key === key);
  if (!place || target === id) return;
  const list = draft.components.filter((c) => c !== component);
  const at = target ? list.findIndex((c) => c.id === target) + (after ? 1 : 0) : list.length;
  list.splice(at, 0, { ...component, region: place.region.name });
  selected = id;
  update(list);
  showFields();
}
function remove(id) {
  update(draft.components.filter((c) => c.id !== id));
  showFields();
}
function add(place, type, below) {
  const component = { id: crypto.randomUUID(), type_id: type.id, region: place.region.name, fields: starterFields(type.fields) };
  const list = [...draft.components];
  const at = list.findIndex((c) => c.id === below);
  list.splice(at < 0 ? list.length : at + 1, 0, component);
  selected = component.id;
  update(list);
  showFields();
}
function select(id) {
  selected = id;
  showFields();
}
function publish() {
  clearTimeout(timer);
  save();
  if (blocked()) return;
  const before = published;
  draft = { ...draft, published_revision: draft.revision };
  // As the API answers: fields in alphabetical order, and only the media the page uses.
  const used = draft.components.map((c) => c.fields.image);
  published = {
    page: {
      ...draft,
      components: draft.components.map((c) => ({ ...c, fields: Object.fromEntries(Object.entries(c.fields).sort(([a], [b]) => (a < b ? -1 : 1))) })),
    },
    template: "…",
    component_types: "…",
    media: media.filter(({ id }) => used.includes(id)),
    links: [],
    items: [],
  };
  render();
  showLive();
  showResponse(before);
  showState();
  if (before) $("#demo-done").hidden = false;
}

// ---------- The page in the frames ----------

const post = (frame, message) => frame.contentWindow.postMessage(message, location.origin);
function render() {
  if (working) return;
  post(editFrame, { source: "demo", edit: true, content: { page: draft, media } });
  describe();
}
const showLive = () => post(liveFrame, { source: "demo", content: published });

let order;
/** Tells the bridge what is on the page and what may be done with it. */
function describe() {
  const all = places(), before = order;
  order = draft.components.map(({ id }) => id).join();
  post(editFrame, {
    source: "baddiecore",
    type: "page",
    selected,
    reveal: before !== undefined && before !== order,
    items: [],
    regions: all.map(({ key, region, label }) => ({ key, name: region.name, label, empty: !componentsIn(draft.components, region.name).length })),
    components: draft.components.map((component) => {
      const siblings = componentsIn(draft.components, component.region);
      return {
        id: component.id,
        name: typeOf(component).name,
        region: placeKey(component),
        regions: placesFor(component, draft.components, all).map(({ key }) => key),
        up: siblings[0] !== component,
        down: siblings.at(-1) !== component,
        fields: pageFields(typeOf(component).fields, component.fields),
      };
    }),
  });
}
const actions = {
  undo: () => step(past, future),
  redo: () => step(future, past),
  up: ({ component }) => move(component, -1),
  down: ({ component }) => move(component, 1),
  remove: ({ component }) => remove(component),
  add: ({ component, region }) => openAdd(component, region),
  image: ({ component, field }) => openMedia(component, field),
  settings: ({ component }) => {
    selected = component;
    showPanel(true);
  },
};
// Checks the origin and not the sending window, which Safari can get wrong within one origin.
addEventListener("message", ({ origin, data }) => {
  if (origin !== location.origin) return;
  if (data.type === "loaded") {
    render();
    showLive();
  }
  if (data.type === "ready") describe();
  if (data.type === "select") select(data.component);
  if (data.type === "edit") {
    edit(data.component, data.field, data.value);
    showFields();
  }
  if (data.type === "move") drop(data.component, data);
  if (data.type === "act") actions[data.action]?.(data);
  if (data.type === "editing") {
    working = data.on;
    if (!working) saveSoon();
  }
});

// ---------- Around the page ----------

function showState() {
  const issue = blocked(), current = draft.published_revision === draft.revision && !unsaved;
  const badge = $("#demo-status");
  badge.textContent = current ? "Published" : "Published · Newer draft";
  badge.dataset.status = current ? "published" : "newer";
  $("#demo-saved").textContent = issue ? "Not saved" : unsaved ? "Saving draft…" : "Draft saved";
  $("#demo-saved").classList.toggle("danger", !!issue);
  $("#demo-revision").textContent = issue
    ? `Not saved. ${issue.label}: ${issue.message}`
    : unsaved ? `Editing revision ${draft.revision}` : `Saved draft · Revision ${draft.revision}`;
  $("#demo-publish").disabled = current || !!issue;
  $("#demo-undo").disabled = !past.length;
  $("#demo-redo").disabled = !future.length;
  if (!current) $("#demo-done").hidden = true;
}

/** The published content as JSON, with the lines marked that the last publication changed. */
function showResponse(before) {
  const lines = (content) =>
    JSON.stringify(content, null, 2)
      .replace('"template": "…"', '"template": { … }')
      .replace('"component_types": "…"', '"component_types": [ … ]')
      .split("\n");
  const old = before && lines(before).map((line) => line.replace(/,$/, ""));
  const code = $("#response");
  code.replaceChildren(...lines(published).flatMap((line) => {
    const at = old ? old.indexOf(line.replace(/,$/, "")) : 0;
    if (old && at >= 0) old.splice(at, 1);
    return [at < 0 ? el("mark", {}, line) : line, "\n"];
  }));
  $("#live-revision").textContent = `Revision ${draft.revision}`;
  const box = code.parentElement, first = code.querySelector("mark");
  if (first) box.scrollTop += first.getBoundingClientRect().top - box.getBoundingClientRect().top - 40;
}

/** Inputs for the fields of a component, as in Form and in Settings. */
function inputs(component) {
  return typeOf(component).fields.map(({ name, label, kind, required }) => {
    const value = component.fields[name] ?? "", key = `${component.id}/${name}`;
    if (kind === "media") {
      const file = media.find(({ id }) => id === value);
      return el("div", { class: "field" }, el("span", {}, label),
        ...(file ? [el("img", { src: `/media/${file.filename}`, alt: file.alt, width: 1200, height: 675 })] : []),
        el("button", { type: "button", "data-key": key, click: () => openMedia(component.id, name) }, "Choose media"));
    }
    const input = el(kind === "textarea" ? "textarea" : "input", { rows: kind === "textarea" && 3, required, "data-key": key, input: () => edit(component.id, name, input.value) });
    input.value = value;
    return el("label", { class: "field" }, el("span", {}, label), input);
  });
}
/** Replaces what `element` shows and keeps the keyboard focus where it was. */
function refill(element, ...children) {
  const key = element.contains(document.activeElement) && document.activeElement.dataset.key;
  element.replaceChildren(...children);
  if (key) element.querySelector(`[data-key="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
}
function showForm() {
  if (onPage) return;
  refill(form, ...places().map((place) => {
    const inPlace = componentsIn(draft.components, place.region.name);
    const choice = el("select", { "aria-label": `Add to ${place.label}`, "data-key": place.key, change: () => add(place, types.find(({ id }) => id === choice.value)) },
      el("option", { value: "" }, "+ Add component"),
      ...types.filter(({ id }) => place.region.allowed_component_types.includes(id)).map(({ id, name }) => el("option", { value: id }, name)));
    choice.disabled = inPlace.length >= place.region.max_components;
    return el("div", { class: "region", role: "group", "aria-label": place.label },
      el("p", {}, el("strong", {}, place.region.name), el("small", {}, `${inPlace.length}/${place.region.max_components}`)),
      ...inPlace.map((component) => {
        const { id } = component, { name } = typeOf(component), open = selected === id;
        return el("div", { class: "component" },
          el("div", { class: "row" },
            el("button", { type: "button", "aria-expanded": String(open), "data-key": id, click: () => { select(open ? undefined : id); describe(); } }, name),
            el("button", { type: "button", "aria-label": `Move ${name} up`, "data-key": `${id} up`, click: () => move(id, -1) }, "↑"),
            el("button", { type: "button", "aria-label": `Move ${name} down`, "data-key": `${id} down`, click: () => move(id, 1) }, "↓")),
          ...(open ? [el("div", { class: "fields" }, ...inputs(component), el("button", { type: "button", class: "danger", click: () => remove(id) }, "Remove component"))] : []));
      }),
      choice);
  }));
}
function showPanel(open) {
  const component = find(selected);
  panelOpen = open && !!component;
  panel.hidden = !panelOpen || !onPage;
  if (!panelOpen) return;
  refill(panel, el("div", { class: "panel-head" }, el("strong", {}, `${typeOf(component).name} settings`), el("button", { type: "button", "data-key": "close", click: () => showPanel(false) }, "Close")), ...inputs(component));
}
function showFields() {
  if (panelOpen) showPanel(true);
  showForm();
}
function show(page) {
  onPage = page;
  $("#demo-on-page").setAttribute("aria-pressed", String(page));
  $("#demo-form-tab").setAttribute("aria-pressed", String(!page));
  editFrame.hidden = !page;
  form.hidden = page;
  showPanel(false);
  showForm();
}

/** Asks which component to add: below another one, in one region, or anywhere on the page. */
function openAdd(below, key) {
  const own = below ? placeKey(find(below)) : key;
  const close = () => addDialog.close();
  addDialog.replaceChildren(
    el("h3", { id: "demo-add-title" }, "Add a component"),
    ...places().filter((place) => !own || place.key === own).map((place) => {
      const full = componentsIn(draft.components, place.region.name).length >= place.region.max_components;
      return el("div", { role: "group", "aria-label": place.label },
        el("p", {}, full ? `${place.label} is full` : below ? "Below the selected component" : `At the end of ${place.label}`),
        ...types.filter(({ id }) => !full && place.region.allowed_component_types.includes(id)).map((type) =>
          el("button", { type: "button", class: "choice", click: () => { close(); add(place, type, below); } }, el("strong", {}, type.name), type.description)));
    }),
    el("button", { type: "button", click: close }, "Cancel"),
  );
  addDialog.showModal();
}
function openMedia(id, field) {
  const close = () => mediaDialog.close();
  mediaDialog.replaceChildren(
    el("h3", { id: "demo-media-title" }, "Choose media"),
    el("div", { class: "library" }, ...media.map((file) =>
      el("button", { type: "button", class: "choice", "aria-pressed": String(find(id).fields[field] === file.id), click: () => { close(); choose(id, field, file.id); } },
        el("img", { src: `/media/${file.filename}`, alt: file.alt, width: 1200, height: 675 }), file.filename))),
    el("button", { type: "button", click: close }, "Cancel"),
  );
  mediaDialog.showModal();
}
function choose(id, field, value) {
  update(draft.components.map((c) => (c.id === id ? { ...c, fields: setField(c.fields, field, value) } : c)));
  showFields();
}

$("#demo-form-tab").addEventListener("click", () => show(false));
$("#demo-on-page").addEventListener("click", () => show(true));
$("#demo-undo").addEventListener("click", actions.undo);
$("#demo-redo").addEventListener("click", actions.redo);
$("#demo-insert").addEventListener("click", () => openAdd());
$("#demo-publish").addEventListener("click", publish);

editFrame.src = liveFrame.src = "/demo/page";
publish();
