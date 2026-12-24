import assert from "node:assert/strict";
import test from "node:test";
import { searchContent } from "../web/src/admin/contentSearch.ts";

const componentTypes = [{ id: "hero", name: "Hero banner", description: "Opening promotion", fields: [] }];
const templates = [{ id: "article", name: "Article", description: "Editorial layout" }];
const pages = [
  { id: "home", title: "Welcome", slug: "/" },
  { id: "guide", title: "Bakery guide", slug: "/guides/bread" },
];
// What the server answers; tests/api.rs and src/search.rs cover which components it finds.
const found = [{ page_id: "guide", component_id: "details", component_type: "Hero banner", snippet: "Rye bread" }];
const search = (query, components = [], manages = true) => searchContent(query, pages, components, componentTypes, templates, manages);

test("blank search returns no results; title and path searches retain page identity", () => {
  assert.deepEqual(search(" \n ", found), []);
  assert.deepEqual(search(" WELCOME "), [{ kind: "page", pageId: "home", title: "Welcome", detail: "/" }]);
  assert.equal(search("/guides")[0].pageId, "guide");
  assert.deepEqual(search("unmatched"), []);
});

test("found components follow their page, and are left out when the admin does not have that page", () => {
  assert.deepEqual(search("bread", found), [
    { kind: "page", pageId: "guide", title: "Bakery guide", detail: "/guides/bread" },
    { kind: "component", pageId: "guide", componentId: "details", title: "Hero banner · Bakery guide", detail: "/guides/bread · Rye bread" },
  ]);
  assert.deepEqual(search("rye", [{ ...found[0], page_id: "elsewhere" }]), []);
});

test("definitions search names and descriptions, for administrators only", () => {
  assert.deepEqual(search("editorial"), [{ kind: "templates", definitionId: "article", title: "Article", detail: "Editorial layout" }]);
  assert.equal(search("promotion")[0].definitionId, "hero");
  assert.deepEqual(search("editorial", [], false), []);
  assert.deepEqual(search("promotion", [], false), []);
});
