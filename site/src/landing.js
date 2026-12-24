// The parts below the top: the Copy button and the article editor.
const $ = (s) => document.querySelector(s);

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
