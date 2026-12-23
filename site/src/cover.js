const $ = (s, r = document) => r.querySelector(s);
const cover = $(".cover"), bar = $("#toolbar"), state = $("#state"), undo = $("#undo"), publish = $("#publish"), toast = $("#toast");
const columns = [...cover.querySelectorAll("[data-column]")], backdrops = ["bone", "blush", "pink", "black"];
const lines = [...cover.querySelectorAll("[data-line]")], fields = [...cover.querySelectorAll("[data-edit]")];
let selected = null, history = [], published;

// A snapshot of the cover: each field's text, each column's order, and the backdrop.
const snap = () => ({ text: fields.map((f) => f.textContent), order: columns.map((c) => [...c.children]), backdrop: cover.dataset.backdrop });
const same = (a, b) => a.backdrop === b.backdrop && a.text.every((t, i) => t === b.text[i]) && a.order.every((c, i) => c.every((l, j) => l === b.order[i][j]));
let current = snap();
published = current;

function refresh() {
  const draft = !same(current, published);
  state.textContent = draft ? "Draft" : "Published";
  state.toggleAttribute("data-draft", draft);
  publish.disabled = !draft;
  undo.disabled = !history.length;
  place();
}
function commit() {
  const next = snap();
  if (same(next, current)) return;
  history.push(current);
  current = next;
  refresh();
}
function place() {
  bar.hidden = !selected;
  if (!selected) return;
  const star = selected.id === "star";
  $("b", bar).textContent = star ? "Cover star" : selected.dataset.line;
  for (const b of bar.querySelectorAll("button")) b.hidden = (b.dataset.do === "backdrop") !== star;
  $("[data-do=up]", bar).disabled = !selected.previousElementSibling;
  $("[data-do=down]", bar).disabled = !selected.nextElementSibling;
  const c = cover.getBoundingClientRect(), r = selected.getBoundingClientRect();
  const x = star ? r.x + r.width / 2 - bar.offsetWidth / 2 : r.x;
  const y = star ? r.y + Math.min(r.height, c.height) * 0.62 : r.y - bar.offsetHeight - 12;
  bar.style.left = Math.max(8, Math.min(x - c.x, c.width - bar.offsetWidth - 8)) + "px";
  bar.style.top = y - c.y + "px";
}
const select = (el) => { selected = el; place(); };

for (const field of fields) {
  field.contentEditable = "plaintext-only";
  field.spellcheck = false;
  field.setAttribute("aria-label", field.dataset.edit + ", editable");
  let before;
  field.addEventListener("focus", () => { before = field.textContent; select(field.closest("[data-line]")); });
  field.addEventListener("input", () => { state.textContent = "Draft"; state.dataset.draft = ""; publish.disabled = false; place(); });
  field.addEventListener("keydown", (e) => {
    if (e.key === "Escape") field.textContent = before;
    if (e.key === "Enter" || e.key === "Escape") { e.preventDefault(); field.blur(); }
  });
  field.addEventListener("blur", () => { if (!field.textContent.trim()) field.textContent = before; commit(); refresh(); });
}
$("#star").addEventListener("click", () => select($("#star")));
addEventListener("pointerdown", (e) => { if (!e.target.closest("[data-line], #toolbar, #star")) select(null); });
addEventListener("resize", place);
document.fonts.ready.then(place);

bar.addEventListener("click", (e) => {
  const action = e.target.closest("button")?.dataset.do;
  if (action === "up") selected.previousElementSibling.before(selected);
  if (action === "down") selected.nextElementSibling.after(selected);
  if (action === "backdrop") cover.dataset.backdrop = backdrops[(backdrops.indexOf(cover.dataset.backdrop) + 1) % backdrops.length];
  commit();
});
undo.addEventListener("click", () => {
  current = history.pop();
  fields.forEach((f, i) => (f.textContent = current.text[i]));
  columns.forEach((c, i) => c.append(...current.order[i]));
  cover.dataset.backdrop = current.backdrop;
  refresh();
});
let timer;
publish.addEventListener("click", () => {
  published = current;
  select(null);
  refresh();
  toast.textContent = "Published in this tab only. Nobody else sees your changes.";
  toast.hidden = false;
  clearTimeout(timer);
  timer = setTimeout(() => (toast.hidden = true), 6000);
});

// Barcode bars from the letters of the name.
let x = 0, bars = "";
for (const ch of "baddiecorebad") for (let b = 0; b < 4; b++) { const w = 1 + ((ch.charCodeAt(0) >> b) & 1) * 1.4; if (b % 2 === 0) bars += `<rect x="${x}" width="${w}" height="40"/>`; x += w; }
const code = $(".barcode svg"); code.setAttribute("viewBox", `0 0 ${x} 40`); code.innerHTML = bars;

const copy = $("#copy");
copy.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText($("#commands").textContent);
    copy.textContent = "Copied";
  } catch {
    getSelection().selectAllChildren($("#commands"));
    copy.textContent = "Selected";
  }
  setTimeout(() => (copy.textContent = "Copy"), 2500);
});

const demo = $("#demo");
if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
  new IntersectionObserver(([e], o) => { if (e.isIntersecting) { o.disconnect(); demo.play().catch(() => {}); } }, { threshold: 0.6 }).observe(demo);
