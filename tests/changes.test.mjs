// What a reviewer reads about a submission, from web/src/lib/changes.ts.
import assert from "node:assert/strict";
import test from "node:test";
import { placeholders, starterFields } from "../web/src/lib/fields.ts";
import { excerpt, itemChanges, pageChanges, textChanges } from "../web/src/lib/changes.ts";

const field = (name, kind = "text", more = {}) => ({ name, label: name, kind, required: false, ...more });
const types = [
  { id: "text", name: "Text", fields: [field("title"), field("body", "richtext")] },
  { id: "box", name: "Box", fields: [field("title")], regions: [{ name: "inside" }] },
];
const names = { media: [{ id: "m1", filename: "a.png" }], links: [], items: [{ id: "anna", name: "Anna" }] };
const component = (id, title, more = {}) => ({ id, type_id: "text", region: "main", fields: { title }, ...more });
const content = (components, page = {}) => ({
  page: { title: "Pauser", slug: "/pauser", aliases: [], seo: { title: "", description: "", image: null }, fields: {}, components, ...page },
  template: { id: "article", name: "Article", regions: [{ name: "main" }], fields: [field("summary"), field("picture", "media"), field("author", "item"), field("front", "boolean")] },
  component_types: types,
});
const doc = (...content) => JSON.stringify({ type: "doc", content: [{ type: "paragraph", content }] });
/** Changes in short: `[removed]` and `{added}`. */
const short = (parts) =>
  parts.map(({ kind, text }) => (kind === "same" ? text : kind === "added" ? `{${text}}` : `[${text}]`)).join("");
const listed = (changes) => changes.components.map(({ id, kind, moved }) => `${id} ${kind}${moved && kind !== "moved" ? " moved" : ""}`);

test("texts are compared word by word, Danish letters included", () => {
  assert.equal(short(textChanges("Blandt 1.200 medlemmer på øen.", "Blandt 1.450 medlemmer på Ærø.")), "Blandt [1.200]{1.450} medlemmer på [øen]{Ærø}.");
  assert.equal(short(textChanges("", "Ny")), "{Ny}");
  assert.equal(short(textChanges("En to tre", "En to tre")), "En to tre");
  // A rewritten sentence reads as one change, not as a word salad around "a" and spaces.
  assert.equal(short(textChanges("one a two", "three a four")), "[one a two]{three a four}");
});

test("both versions can be read back from the parts, whatever changed", () => {
  const vocabulary = ["og", "at", "ø", "pause", " ", "  ", "\n", ".", ",", "1"];
  let seed = 7;
  const next = (n) => (seed = (seed * 48271) % 2147483647) % n;
  for (let i = 0; i < 2000; i++) {
    const make = () => Array.from({ length: next(12) }, () => vocabulary[next(vocabulary.length)]).join("");
    const [before, after] = [make(), make()];
    const parts = textChanges(before, after);
    const without = (kind) => parts.filter((part) => part.kind !== kind).map((part) => part.text).join("");
    assert.equal(without("added"), before);
    assert.equal(without("removed"), after);
  }
});

test("a very long rewritten text is still compared in a moment", () => {
  const make = (word) => Array.from({ length: 20000 }, (_, i) => `${word}${i}`).join(" ");
  const start = performance.now();
  const parts = textChanges(`Same start ${make("a")} same end`, `Same start ${make("b")} same end`);
  assert.ok(performance.now() - start < 1000);
  assert.deepEqual(parts.map((part) => part.kind), ["same", "removed", "added", "same"]);
});

test("an excerpt keeps the words around a change", () => {
  const long = "ord ".repeat(100);
  const [head, , , tail] = excerpt(textChanges(`${long}gammel ${long}`, `${long}ny ${long}`));
  assert.ok(head.text.startsWith("…") && head.text.endsWith("ord ") && head.text.length < 60);
  assert.ok(tail.text.endsWith("…") && tail.text.length < 60);
});

test("components are added, removed, changed and moved, in the order of the page", () => {
  const live = content([component("a", "A"), component("b", "B"), component("c", "C"), component("d", "D"), component("e", "E")]);
  assert.deepEqual(listed(pageChanges(live, content(live.page.components), names)), []);
  const next = content([component("a", "A"), component("new", "New"), component("d", "D2"), component("b", "B"), component("c", "C")]);
  assert.deepEqual(listed(pageChanges(live, next, names)), ["new added", "d changed moved", "e removed"]);
  // Only the one that was moved counts, not all those it passed.
  const last = content([component("b", "B"), component("c", "C"), component("d", "D"), component("e", "E"), component("a", "A")]);
  assert.deepEqual(listed(pageChanges(live, last, names)), ["a moved"]);
});

test("moving a component into another one is a move, and so is nothing else", () => {
  const box = { ...component("box", "Box"), type_id: "box" };
  const live = content([box, component("a", "A"), component("b", "B")]);
  const next = content([box, component("a", "A", { region: "inside", parent: "box" }), component("b", "B")]);
  assert.deepEqual(listed(pageChanges(live, next, names)), ["a moved"]);
});

test("page fields show names and pictures instead of IDs, and unset values are no change", () => {
  const live = content([], { fields: { front: false, author: "" } });
  const same = content([], { fields: { summary: "", picture: "" } });
  assert.deepEqual(pageChanges(live, same, names).fields, []);
  const next = content([], { title: "Lange pauser", fields: { summary: "Kort", picture: "m1", author: "anna", front: true } });
  const changes = pageChanges(live, next, names).fields;
  assert.deepEqual(changes.map((change) => [change.field.label, short(change.parts)]), [
    ["Page title", "[Pauser]{Lange pauser}"],
    ["summary", "{Kort}"],
    ["picture", ""],
    ["author", "{Anna}"],
    ["front", "[No]{Yes}"],
  ]);
});

test("rich text tells when only a link or the formatting changed", () => {
  const body = (value) => content([component("a", "A", { fields: { title: "A", body: value } })]);
  const link = (href) => ({ type: "text", text: "her", marks: [{ type: "link", attrs: { href } }] });
  const change = (a, b) => pageChanges(body(a), body(b), names).components[0]?.fields[0];
  assert.match(change(doc(link("/a")), doc(link("/b"))).note, /went to \/a and now go to \/b/);
  assert.match(change(doc({ type: "text", text: "her" }), doc({ type: "text", text: "her", marks: [{ type: "bold" }] })).note, /formatting/);
  assert.equal(change("her", doc({ type: "text", text: "her" })), undefined);
});

test("a table reads row by row, and one without words counts as empty", () => {
  const table = (...rows) => {
    const paragraph = (text) => ({ type: "paragraph", ...(text && { content: [{ type: "text", text }] }) });
    const cell = (text) => ({ type: "tableCell", content: [paragraph(text)] });
    return JSON.stringify({ type: "doc", content: [{ type: "table", content: rows.map((row) => ({ type: "tableRow", content: row.map(cell) })) }] });
  };
  const body = (value) => content([component("a", "A", { fields: { title: "A", body: value } })]);
  const change = (a, b) => pageChanges(body(a), body(b), names).components[0]?.fields[0];
  const parts = change(table(["Uge", "Møder"], ["1", "31"]), table(["Uge", "Møder"], ["1", "32"], ["2", "8"])).parts;
  assert.equal(short(parts), "Uge | Møder\n1 | [31]{32\n2 | 8}");
  assert.equal(change("", table(["", ""], ["", ""])), undefined);
});

test("a shared item lists its name and its fields", () => {
  const item = (name, phone) => ({ item: { id: "x", name, fields: { phone } }, item_type: { fields: [field("phone")] }, media: [] });
  const changes = itemChanges(item("Desk", "12"), item("Desk", "34"), names);
  assert.deepEqual(changes.fields.map((change) => [change.field.label, short(change.parts)]), [["phone", "[12]{34}"]]);
});

test("text that a new component starts with is named until it is replaced or hidden", () => {
  const quote = { id: "quote", name: "Quote", fields: [
    field("text", "richtext", { label: "Citat", required: true }),
    field("by", "text", { label: "Kilde", required: true }),
    field("role", "text", { label: "Rolle" }),
  ] };
  const made = (id, fields = {}, more = {}) => ({ id, type_id: "quote", region: "main", fields: { ...starterFields(quote.fields), ...fields }, ...more });
  const left = (...components) => placeholders(components, [quote]).map(({ component, text }) => `${component}: ${text}`);
  assert.deepEqual(left(made("a")), ["Quote: Citat", "Quote: Kilde"]);
  // The page editor stores rich text as a document once someone clicks in it.
  assert.deepEqual(left(made("a", { text: doc({ type: "text", text: "Citat" }), by: "Anna" })), ["Quote: Citat"]);
  assert.deepEqual(left(made("a", { text: doc({ type: "text", text: "Citat fra Anna" }), by: "Anna" })), []);
  // Text that is optional starts empty, so the same word there was typed.
  assert.deepEqual(left(made("a", { text: "Ja", by: "Anna", role: "Rolle" })), []);
  // Hidden components are not published, nor is what is inside them.
  assert.deepEqual(left(made("a", {}, { hidden: true }), made("b", {}, { parent: "a" })), []);
});
