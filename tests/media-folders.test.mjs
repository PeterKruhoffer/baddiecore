import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

registerHooks({
  resolve: (name, context, next) =>
    next(name, name === "solid-js" ? { ...context, parentURL: new URL("../web/src/main.tsx", import.meta.url).href } : context),
});
const { buildFolders, folderPath } = await import("../web/src/admin/mediaFolders.ts");

test("folders nest by slash, count the files below them, and keep empty ones", () => {
  const media = ["News/2026", "News / 2026/", "News/2025/Spring", "Newsletter", "", undefined].map(
    (folder, id) => ({ id: String(id), folder }),
  );
  const { top, folders } = buildFolders(media, ["News/2027", "News/2026"]);
  const outline = (list) => list.map((f) => [f.name, f.files, ...outline(f.children)]);
  assert.deepEqual(outline(top), [
    ["News", 3, ["2025", 1, ["Spring", 1]], ["2026", 2], ["2027", 0]],
    ["Newsletter", 1],
  ]);
  assert.equal(folders.get("News/2025").files, 1);
  assert.equal(folderPath("/ A //B "), "A/B");
});
