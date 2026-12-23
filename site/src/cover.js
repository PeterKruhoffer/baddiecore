const $ = (s, r = document) => r.querySelector(s);
const stage = $("#stage"), grip = $("#grip"), hint = $("#hint"), words = $(".under .right");

// ---------- The tear ----------

// Each step along the tear has an offset for the cover's edge and a width for the white paper behind it.
let seed = 7;
const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const steps = 46;
const jag = Array.from({ length: steps + 1 }, (_, i) => [(random() - 0.5) * 15 + Math.sin(i * 0.55) * 11, 5 + random() * 15]);

// How much of the stage the cover hides, in percent. A tall stage tears from top to bottom.
let at;
const tall = () => stage.clientWidth < stage.clientHeight;
/** Where the tear rests: across her face, or on a tall stage just above the words underneath. */
const home = () => (tall() ? ((words.offsetTop - 34) / stage.clientHeight) * 100 - 4.5 : 53);

function draw() {
  const w = stage.clientWidth, h = stage.clientHeight, down = tall();
  const along = down ? w : h, across = down ? h : w, lean = across * (down ? 0.09 : 0.1);
  const edge = (t) => (at / 100) * across + (0.5 - t) * lean;
  const shape = (paper) => {
    const line = jag.map(([offset, white], i) => {
      const a = edge(i / steps) + offset + (paper ? white : 0), b = (i / steps) * along;
      return down ? `${b}px ${a}px` : `${a}px ${b}px`;
    });
    return `polygon(0 0,${line},${down ? `${w}px 0` : `0 ${h}px`})`;
  };
  stage.style.setProperty("--cut-line", shape(false));
  stage.style.setProperty("--paper-line", shape(true));
  const g = down ? 0.84 : 0.89, a = Math.max(48, Math.min(across - 48, edge(g)));
  stage.style.setProperty("--grip-x", `${down ? g * w : a}px`);
  stage.style.setProperty("--grip-y", `${down ? a : g * h}px`);
  grip.textContent = down ? "↕" : "↔";
  const covered = Math.round(Math.max(0, Math.min(100, at)));
  grip.setAttribute("aria-orientation", down ? "vertical" : "horizontal");
  grip.setAttribute("aria-valuenow", covered);
  grip.setAttribute("aria-valuetext", `${covered}% covered`);
}
function set(value) {
  at = Math.max(-8, Math.min(108, value));
  draw();
}

let frame;
if (matchMedia("(prefers-reduced-motion: reduce)").matches) set(home());
else {
  set(106);
  const start = performance.now() + 700;
  const rip = (now) => {
    const k = Math.max(0, Math.min(1, (now - start) / 1100));
    set(106 + (home() - 106) * (1 - (1 - k) ** 4));
    if (k < 1) frame = requestAnimationFrame(rip);
  };
  frame = requestAnimationFrame(rip);
}
function take() {
  cancelAnimationFrame(frame);
  hint.classList.add("gone");
}

const pointerAt = (e) => {
  const box = stage.getBoundingClientRect();
  return tall() ? ((e.clientY - box.y) / box.height) * 100 : ((e.clientX - box.x) / box.width) * 100;
};
let grab = 0;
grip.addEventListener("pointerdown", (e) => {
  take();
  grip.setPointerCapture(e.pointerId);
  grab = at - pointerAt(e);
});
grip.addEventListener("pointermove", (e) => {
  if (grip.hasPointerCapture(e.pointerId)) set(pointerAt(e) + grab);
});
grip.addEventListener("keydown", (e) => {
  const to = { ArrowLeft: at - 4, ArrowUp: at - 4, ArrowRight: at + 4, ArrowDown: at + 4, Home: -8, End: 108 }[e.key];
  if (to === undefined) return;
  e.preventDefault();
  take();
  set(to);
});
addEventListener("resize", draw);

// ---------- The words on the cover ----------

const copies = document.querySelectorAll("[data-copy]");
document.querySelectorAll("[data-edit]").forEach((field, i) => {
  const mirror = () => (copies[i].textContent = field.textContent);
  let before;
  field.contentEditable = "plaintext-only";
  field.spellcheck = false;
  field.addEventListener("focus", () => (before = field.textContent));
  field.addEventListener("input", mirror);
  field.addEventListener("keydown", (e) => {
    if (e.key === "Escape") field.textContent = before;
    if (e.key === "Enter" || e.key === "Escape") {
      e.preventDefault();
      field.blur();
    }
  });
  field.addEventListener("blur", () => {
    if (!field.textContent.trim()) field.textContent = before;
    mirror();
  });
  mirror();
});
// Tabbing to something on the cover puts the cover back when it was torn off.
$(".front").addEventListener("focusin", (e) => {
  const { x, y, width, height } = e.target.getBoundingClientRect();
  if (e.target.contains(document.elementFromPoint(x + width / 2, y + height / 2))) return;
  take();
  set(home());
});

// ---------- The rest of the page ----------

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

// The demo loads when the visitor gets near it, so it costs the first screen nothing.
new IntersectionObserver(([entry], observer) => {
  if (!entry.isIntersecting) return;
  observer.disconnect();
  import("./demo/demo.js");
}, { rootMargin: "100px" }).observe($("#demo .bench"));
