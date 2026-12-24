// The page inside the zip. Its blocks can be dragged onto each other to trade places, recolored, edited, drawn on,
// added and deleted, the way components are in the CMS. Nothing is saved.
const $ = (s) => document.querySelector(s);
const inside = $("#inside"), grid = $("#blocks"), state = $("#state"), publish = $("#publish"), reset = $("#reset"), add = $("#add"), menu = $("#add-menu");
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const looks = ["pink", "black", "bone", "white"], most = 6;
const start = grid.innerHTML;
const blocks = () => [...grid.querySelectorAll(".block")];
const kinds = {
  Headline: ["black", '<h2 class="big" data-edit>Your headline</h2>'],
  List: ["bone", '<ul class="list"><li data-edit>First</li><li data-edit>Second</li><li data-edit>Third</li></ul>'],
  Photo: ["pink", '<div class="photo" role="img" aria-label="A set of keys"></div>'],
  Drawing: ["white", '<canvas></canvas><p class="draw-hint">Draw here</p>'],
};

/** The grid's shape depends on how many blocks there are, and on which come first. */
function arrange() {
  const all = blocks();
  grid.dataset.count = all.length;
  all.forEach((b, i) => { b.classList.toggle("first", i === 0); b.classList.toggle("second", i === 1); });
}
/** Runs a change and shows each block moving from where it was. */
function glide(change) {
  const before = new Map(blocks().map((b) => [b, b.getBoundingClientRect()]));
  change();
  arrange();
  if (still) return;
  for (const b of blocks()) {
    const from = before.get(b), to = b.getBoundingClientRect();
    if (!from) { b.animate([{ scale: 0.92, opacity: 0 }, { scale: 1, opacity: 1 }], { duration: 220, easing: "ease-out" }); continue; }
    if (from.x === to.x && from.y === to.y && from.width === to.width && from.height === to.height) continue;
    b.style.zIndex = 5;
    b.animate([{ transform: `translate(${from.x - to.x}px,${from.y - to.y}px)`, width: `${from.width}px`, height: `${from.height}px` }, { transform: "none", width: `${to.width}px`, height: `${to.height}px` }], { duration: 340, easing: "cubic-bezier(.2,.85,.25,1)" }).finished.then(() => (b.style.zIndex = ""), () => {});
  }
}
function changed() {
  reset.hidden = false;
  add.disabled = blocks().length >= most;
}
function swap(a, b) {
  const mark = document.createComment("");
  a.replaceWith(mark);
  b.replaceWith(a);
  mark.replaceWith(b);
}

// ---------- Drawing ----------

const drawings = new WeakMap();
function paint(block) {
  const canvas = block.querySelector("canvas"), { strokes } = drawings.get(block);
  const w = canvas.clientWidth, h = canvas.clientHeight, dpr = Math.min(2, devicePixelRatio || 1);
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const c = canvas.getContext("2d");
  c.setTransform(dpr, 0, 0, dpr, 0, 0);
  c.clearRect(0, 0, w, h);
  Object.assign(c, { lineWidth: Math.max(6, Math.min(w, h) / 24), lineCap: "round", lineJoin: "round", strokeStyle: getComputedStyle(block).getPropertyValue("--mark") });
  // Points are kept relative to the middle, in units of the height, so a drawing keeps its shape in any block.
  const at = ([x, y]) => [w / 2 + x * h, h / 2 + y * h];
  for (const points of strokes) {
    c.beginPath();
    c.moveTo(...at(points[0]));
    if (points.length === 1) c.lineTo(at(points[0])[0] + 0.1, at(points[0])[1]);
    for (let i = 1; i < points.length; i++) {
      const [a, b] = at(points[i - 1]), [d, e] = at(points[i]);
      c.quadraticCurveTo(a, b, (a + d) / 2, (b + e) / 2);
    }
    c.lineTo(...at(points.at(-1)));
    c.stroke();
  }
}
function drawable(block) {
  const canvas = block.querySelector("canvas"), strokes = [];
  drawings.set(block, { strokes });
  let line = null;
  const at = (e) => {
    const box = canvas.getBoundingClientRect();
    return [(e.clientX - box.x - box.width / 2) / box.height, (e.clientY - box.y - box.height / 2) / box.height];
  };
  canvas.addEventListener("pointerdown", (e) => {
    if (e.button || !e.isPrimary || inside.classList.contains("live")) return;
    canvas.setPointerCapture(e.pointerId);
    strokes.push((line = [at(e)]));
    block.classList.add("drawn");
    paint(block);
    changed();
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!line || !e.isPrimary) return;
    const all = e.getCoalescedEvents?.() ?? [];
    for (const event of all.length ? all : [e]) line.push(at(event));
    paint(block);
  });
  for (const type of ["pointerup", "pointercancel"]) canvas.addEventListener(type, () => (line = null));
  new ResizeObserver(() => paint(block)).observe(canvas);
}

// ---------- Blocks ----------

function equip(block) {
  const name = block.dataset.name, short = name.toLowerCase();
  const tools = document.createElement("div");
  tools.className = "tools";
  const button = (text, label, className, run) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = text;
    b.className = className;
    b.setAttribute("aria-label", label);
    if (run) b.addEventListener("click", run);
    tools.append(b);
    return b;
  };
  const move = button(name, `Move ${short}. The arrow keys trade its place with the block before or after it.`, "move");
  button("Color", `Change the color of ${short}`, "color", () => {
    block.dataset.look = looks[(looks.indexOf(block.dataset.look) + 1) % looks.length];
    if (drawings.has(block)) paint(block);
    changed();
  });
  button("Delete", `Delete ${short}`, "delete", () => {
    const all = blocks(), next = all[all.indexOf(block) + 1] ?? all[all.indexOf(block) - 1];
    glide(() => block.remove());
    changed();
    (next?.querySelector(".move") ?? add).focus({ preventScroll: true });
  });
  block.append(tools);
  if (block.querySelector("canvas")) drawable(block);

  move.addEventListener("keydown", (e) => {
    const step = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const all = blocks(), other = all[all.indexOf(block) + step];
    if (!other) return;
    glide(() => swap(block, other));
    changed();
    move.focus({ preventScroll: true });
  });
  for (const field of block.querySelectorAll("[data-edit]")) {
    let before;
    field.contentEditable = "plaintext-only";
    field.spellcheck = false;
    field.setAttribute("aria-description", "Editable");
    field.addEventListener("focus", () => (before = field.textContent));
    field.addEventListener("input", changed);
    field.addEventListener("blur", () => { if (!field.textContent.trim()) field.textContent = before; });
    field.addEventListener("keydown", (e) => {
      if (e.key === "Escape") field.textContent = before;
      if (e.key !== "Enter" && e.key !== "Escape") return;
      e.preventDefault();
      field.blur();
    });
  }

  // With a mouse the whole block drags, except what can be used in it. A finger drags the name, so the page still scrolls.
  block.addEventListener("pointerdown", (e) => {
    const handle = e.target.closest(".move");
    if (e.button || !e.isPrimary || inside.classList.contains("live") || (!handle && (e.pointerType !== "mouse" || e.target.closest("button,a,canvas,[data-edit]")))) return;
    if (!handle) e.preventDefault();
    const from = [e.clientX, e.clientY];
    let over = null, held = false;
    const go = (m) => {
      if (m.pointerId !== e.pointerId) return;
      const dx = m.clientX - from[0], dy = m.clientY - from[1];
      if (!held && Math.hypot(dx, dy) < 5) return;
      held = true;
      block.classList.add("held");
      block.style.translate = `${dx}px ${dy}px`;
      block.style.rotate = still ? "" : `${Math.max(-3, Math.min(3, dx / 90))}deg`;
      const under = document.elementFromPoint(m.clientX, m.clientY)?.closest(".block") ?? null;
      if (under !== over) { over?.classList.remove("over"); over = under; over?.classList.add("over"); }
    };
    const drop = (m) => {
      if (m.pointerId !== e.pointerId) return;
      removeEventListener("pointermove", go);
      removeEventListener("pointerup", drop);
      removeEventListener("pointercancel", drop);
      over?.classList.remove("over");
      if (!held) return;
      glide(() => {
        block.classList.remove("held");
        block.style.translate = block.style.rotate = "";
        if (over && m.type === "pointerup") { swap(block, over); changed(); }
      });
    };
    addEventListener("pointermove", go);
    addEventListener("pointerup", drop);
    addEventListener("pointercancel", drop);
  });
}

// ---------- The bar ----------

const closeMenu = () => { menu.hidden = true; add.setAttribute("aria-expanded", "false"); };
add.addEventListener("click", () => {
  menu.hidden = !menu.hidden;
  add.setAttribute("aria-expanded", !menu.hidden);
  if (!menu.hidden) menu.querySelector("button").focus({ preventScroll: true });
});
for (const [name, [look, html]] of Object.entries(kinds)) {
  const item = document.createElement("button");
  item.type = "button";
  item.textContent = name;
  item.addEventListener("click", () => {
    const block = document.createElement("section");
    block.className = "block";
    block.dataset.name = name;
    block.dataset.look = look;
    block.innerHTML = html;
    glide(() => { grid.append(block); equip(block); });
    closeMenu();
    changed();
    block.querySelector(".move").focus({ preventScroll: true });
  });
  menu.append(item);
}
document.addEventListener("pointerdown", (e) => !e.target.closest(".adder") && closeMenu());
menu.parentElement.addEventListener("keydown", (e) => { if (e.key === "Escape") { closeMenu(); add.focus({ preventScroll: true }); } });

publish.addEventListener("click", () => {
  const live = inside.classList.toggle("live");
  closeMenu();
  state.textContent = live ? "Live" : "Draft";
  publish.textContent = live ? "Edit" : "Publish";
  for (const field of grid.querySelectorAll("[data-edit]")) field.contentEditable = live ? "false" : "plaintext-only";
});
reset.addEventListener("click", () => {
  grid.innerHTML = start;
  blocks().forEach(equip);
  arrange();
  reset.hidden = true;
  add.disabled = false;
  add.focus({ preventScroll: true });
});
blocks().forEach(equip);
arrange();
