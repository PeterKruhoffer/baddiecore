import assert from "node:assert/strict";
import test from "node:test";
import { groupEntries, image, richText, sharedItems, text } from "../kit/fields.js";

const component = {
  id: "intro",
  fields: {
    title: "Fish & chips",
    note: "",
    body: '{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"<b>"}]}]}',
    blank: '{"type":"doc","content":[{"type":"paragraph"}]}',
    photo: "m2",
    gone: "m9",
    cards: [{ title: "First" }, { title: "Second", note: "" }],
  },
};
const options = {
  media: [
    { id: "m1", alt: "One" },
    { id: "m2", alt: "Two" },
  ],
  cmsUrl: "https://cms.example/",
};

test("a field comes with the name the editor saves it under", () => {
  assert.deepEqual(text(component, "title"), {
    value: "Fish & chips",
    attributes: { "data-baddie-field": "title" },
  });
  const second = groupEntries(component, "cards")[1];
  assert.deepEqual(text(second, "title"), {
    value: "Second",
    attributes: { "data-baddie-field": "cards/1/title" },
  });
  assert.deepEqual(groupEntries(component, "missing"), []);
  assert.equal(richText(component, "body").html, "<p>&lt;b&gt;</p>");
  assert.deepEqual(image(component, "photo", options), {
    src: "https://cms.example/media/m2",
    alt: "Two",
    attributes: { "data-baddie-field": "photo" },
  });
});

test("a field with nothing to show is hidden from visitors", () => {
  const hidden = (name) => ({ "data-baddie-field": name, hidden: true });
  assert.deepEqual(text(component, "note"), { value: "", attributes: hidden("note") });
  assert.deepEqual(text(component, "missing").attributes, hidden("missing"));
  assert.deepEqual(text(groupEntries(component, "cards")[1], "note").attributes, hidden("cards/1/note"));
  assert.deepEqual(richText(component, "blank"), { html: "", attributes: hidden("blank") });
  assert.deepEqual(image(component, "gone", options), {
    src: undefined,
    alt: "",
    attributes: hidden("gone"),
  });
});

test("a field's shared items come in its order, without the ones that are not live", () => {
  const live = ["a", "b"].map((id) => ({ id, name: id.toUpperCase(), fields: { job: "" }, media: [] }));
  const source = { fields: { many: ["b", "gone", "a"], one: "a", none: "" } };
  const names = (field) => sharedItems(source, field, live).map((i) => text(i, "name").value);
  assert.deepEqual(names("many"), ["B", "A"]);
  assert.deepEqual(names("one"), ["A"]);
  assert.deepEqual([...names("none"), ...names("missing")], []);
});
