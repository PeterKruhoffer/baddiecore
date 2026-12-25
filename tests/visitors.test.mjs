import assert from "node:assert/strict";
import test from "node:test";
import { placeKey, placesFor, placesOf } from "../web/src/lib/components.ts";
import { componentsWith } from "../web/src/lib/fields.ts";
import { canRead, isPersonalized, seenBy, visitorWith } from "../web/src/lib/visitors.ts";

const component = (id, more = {}) => ({ id, type_id: "text", region: "main", fields: {}, ...more });
const students = { groups: ["students"] };
const members = { groups: [] };
// The page of `a_visitor_gets_the_first_version_shown_to_them` in src/audience.rs, and what is hidden.
const page = [
  component("intro"),
  component("off", { hidden: true, version_of: "pay" }),
  component("in-off", { parent: "off" }),
  component("students", { shown_to: students, version_of: "pay" }),
  component("members", { shown_to: "members", version_of: "pay" }),
  component("pay"),
  component("in-students", { parent: "students" }),
  component("join", { shown_to: "guests" }),
];

test("the admin shows a visitor the versions that the server picks", () => {
  for (const [visitor, expected] of [
    ["guests", ["intro", "pay", "join"]],
    [members, ["intro", "members"]],
    [{ groups: ["private"] }, ["intro", "members"]],
    [{ groups: ["private", "students"] }, ["intro", "students", "in-students"]],
  ])
    assert.deepEqual(
      seenBy(visitor, page).map((c) => c.id),
      expected,
      JSON.stringify(visitor),
    );
  assert.equal(canRead(members, students), false);
  assert.equal(canRead("guests", "members"), false);
  assert.equal(canRead(students, { groups: ["retired", "students"] }), true);
  assert.equal(canRead(students, { groups: [] }), false);
});

test("of versions that are all for everyone, each visitor gets the first", () => {
  const versions = [component("copy", { version_of: "pay" }), component("pay")];
  assert.equal(isPersonalized(versions), true);
  assert.equal(isPersonalized([component("pay")]), false);
  for (const visitor of ["guests", members, students])
    assert.deepEqual(
      seenBy(visitor, versions).map((c) => c.id),
      ["copy"],
    );
});

test("a change is shown as a visitor who gets it, and stays with the chosen one when they do", () => {
  const find = (id, audience, now) => visitorWith([id], page, audience, now);
  assert.deepEqual(find("in-students", "public", "guests"), students);
  assert.deepEqual(find("intro", "public", students), students);
  assert.deepEqual(find("members", "public", "guests"), members);
  // Nobody who can read the page gets what is for visitors who are not signed in.
  assert.equal(find("join", "members", members), undefined);
});

test("a version that takes several groups is shown as a member of just those", () => {
  const version = (id) => component(id, { shown_to: { groups: [id] }, version_of: "pay" });
  const versions = [
    component("off", { hidden: true, shown_to: { groups: ["retired"] }, version_of: "pay" }),
    version("employees"),
    version("retired"),
    component("pay"),
    component("in-retired", { parent: "retired" }),
    component("other", { shown_to: { groups: ["private"] } }),
  ];
  const find = (id, groups) => visitorWith([id], versions, { groups }, { groups: ["students"] });
  for (const id of ["retired", "in-retired"])
    assert.deepEqual(find(id, ["students"]), { groups: ["students", "retired"] });
  // Whoever can read this page gets the version for employees.
  assert.equal(find("retired", ["employees"]), undefined);
});

test("a shared item is found in the components that show it, also through other items", () => {
  const field = (kind, more = {}) => [{ name: "ref", kind, ...more }];
  const items = [
    { id: "list", definitions: field("items"), fields: { ref: ["fact"] } },
    { id: "group", definitions: field("group", { fields: field("item") }), fields: { ref: [{ ref: "list" }] } },
    { id: "else", definitions: field("item"), fields: { ref: "list-2" } },
  ];
  const content = {
    page: {
      fields: {},
      components: ["fact", "group", "else"].map((ref) => component(`c-${ref}`, { fields: { ref } })),
    },
    template: { fields: field("item") },
    component_types: [{ id: "text", fields: field("item") }],
    items,
  };
  assert.deepEqual(componentsWith("fact", content), ["c-fact", "c-group"]);
  assert.deepEqual(componentsWith("list", content), ["c-group"]);
  // Everyone who reads the page gets what its own fields show.
  content.page.fields = { ref: "list" };
  assert.deepEqual(componentsWith("fact", content), []);
});

test("a component with versions stays in its region, which the server requires", () => {
  const region = (name) => ({ name, allowed_component_types: ["text"], max_components: 9 });
  const places = placesOf(page, { regions: [region("main"), region("side")] }, []);
  const regions = (id) =>
    placesFor(page.find((c) => c.id === id), page, places).map(({ key }) => key);
  const [main, side] = ["main", "side"].map((region) => placeKey({ region }));
  assert.deepEqual(regions("intro"), [main, side]);
  for (const id of ["students", "pay"]) assert.deepEqual(regions(id), [main]);
});
