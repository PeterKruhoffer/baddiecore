import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import test from "node:test";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
/** The code without what formatting and removing types change. */
const code = (source) =>
  source.replace(/^\/\/.*$/gm, "").replace(/\s+/g, "").replace(/,(?=[)\]}])/g, "");

for (const name of ["paste", "tables"])
  test(`kit/${name}.js does what web/src/lib/${name}.ts does`, () => {
    const web = stripTypeScriptTypes(read(`../web/src/lib/${name}.ts`));
    assert.equal(
      code(read(`../kit/${name}.js`)),
      code(web),
      `make the same change in kit/${name}.js and web/src/lib/${name}.ts; the kit ships without web/`,
    );
  });
