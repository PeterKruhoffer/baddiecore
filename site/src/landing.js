// The Copy buttons and the article editor.
const $ = (s) => document.querySelector(s);

/** Makes `button` copy the text of `source` and then say `done`. `failed` runs when the browser does not allow it, and returns the button's text. */
function copies(button, source, done, failed) {
  const label = button.textContent;
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(source.textContent);
      button.textContent = done;
    } catch {
      button.textContent = failed();
    }
    setTimeout(() => (button.textContent = label), 2500);
  });
}
const select = (element) => getSelection().selectAllChildren(element);
copies($("#copy"), $("#commands"), "Copied", () => (select($("#commands")), "Selected"));
copies($("#copy-prompt"), $("#prompt-text"), "Prompt copied", () => {
  $("#prompt").showModal();
  select($("#prompt-text"));
  return "Let your agent install";
});

// The demo loads when the visitor gets near it, so it costs the first screen nothing.
new IntersectionObserver(([entry], observer) => {
  if (!entry.isIntersecting) return;
  observer.disconnect();
  import("./demo/demo.js");
}, { rootMargin: "100px" }).observe($("#demo .bench"));
