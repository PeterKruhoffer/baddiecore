import assert from "node:assert/strict";
import test from "node:test";
import { file, groupEntries, href, image, pageSource, region, richText, seo, sharedItems, text } from "../kit/fields.js";
import { richTextHtml } from "../kit/rich-text.js";

const component = {
  id: "intro",
  fields: {
    title: "Fish & chips",
    note: "",
    body: '{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"<b>"}]}]}',
    blank: '{"type":"doc","content":[{"type":"paragraph"}]}',
    photo: "m2",
    gone: "m9",
    report: "m3",
    linked:
      '{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"PDF","marks":[{"type":"link","attrs":{"href":"/media/m3/a.pdf"}}]},{"type":"text","text":"Page","marks":[{"type":"link","attrs":{"href":"/about"}}]}]}]}',
    cards: [{ title: "First" }, { title: "Second", note: "" }],
  },
};
const options = {
  media: [
    { id: "m1", alt: "One" },
    { id: "m2", alt: "Two" },
    { id: "m3", alt: "", filename: "Løn & pris.pdf", content_type: "application/pdf", size: 2048 },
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

test("a page's own fields say that they belong to the page, also in a group entry", () => {
  const fields = { summary: "In short", facts: [{ fact: "One" }] };
  const page = pageSource({ page: { title: "Headline", fields } });
  assert.deepEqual(text(page, "title"), {
    value: "Headline",
    attributes: { "data-baddie-field": "title", "data-baddie-page": "" },
  });
  assert.deepEqual(text(groupEntries(page, "facts")[0], "fact").attributes, {
    "data-baddie-field": "facts/0/fact",
    "data-baddie-page": "",
  });
});

test("a PDF downloads from the CMS under its filename", () => {
  assert.deepEqual(file(component, "report", options), {
    href: "https://cms.example/media/m3/L%C3%B8n%20%26%20pris.pdf",
    filename: "Løn & pris.pdf",
    size: 2048,
    attributes: { "data-baddie-field": "report" },
  });
  // Links to pages stay on the app's own site.
  assert.equal(
    richText(component, "linked", options).html,
    '<p><a href="https://cms.example/media/m3/a.pdf">PDF</a><a href="/about">Page</a></p>',
  );
  assert.equal(image(component, "report", options).src, undefined);
  assert.equal(file(component, "photo", options).href, undefined);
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

test("a region holds only the components of its own parent, in page order", () => {
  const at = (id, region, parent) => ({ id, type_id: "text", region, parent, fields: {} });
  const components = [
    at("b", "main", "tab"),
    at("tab", "main"),
    at("other", "main", "tab2"),
    at("last", "main", null),
    at("c", "main", "tab"),
    at("side", "aside", "tab"),
  ];
  const ids = (...of) => region({ page: { components } }, ...of).components.map(({ id }) => id);
  assert.deepEqual(ids("main"), ["tab", "last"]);
  assert.deepEqual(ids("main", { id: "tab" }), ["b", "c"]);
  assert.deepEqual(region({ page: { components } }, "empty"), {
    components: [],
    attributes: { "data-baddie-region": "empty" },
  });
});

test("a url or page field leads to a live page, a file on the CMS or a safe address", () => {
  const links = [{ id: "about", slug: "/om", title: "Om" }];
  const lead = (value) => href({ fields: { value } }, "value", { links, cmsUrl: "https://cms.example/" });
  assert.equal(lead("about"), "/om");
  assert.equal(lead("/book"), "/book");
  assert.equal(lead("https://example.com/"), "https://example.com/");
  assert.equal(lead("/media/m3/a.pdf"), "https://cms.example/media/m3/a.pdf");
  // A page that is not live, a script and an empty field lead nowhere.
  for (const value of ["draft-page", "javascript:alert(1)", "//evil.example", "", undefined])
    assert.equal(lead(value), undefined);
});

test("a page's head falls back to its title and leaves out what is empty", () => {
  const of = (written) =>
    seo(
      {
        page: { title: "About", slug: "/about", seo: { title: "", description: "", image: null, ...written } },
        media: options.media,
      },
      { cmsUrl: options.cmsUrl, siteUrl: "https://example.com/" },
    );
  assert.deepEqual(of({}), {
    title: "About",
    description: "",
    canonical: "https://example.com/about",
    image: null,
  });
  const written = of({ title: "Who we are", description: "Us", image: "m2" });
  assert.equal(written.title, "Who we are");
  assert.equal(written.description, "Us");
  assert.deepEqual(written.image, { src: "https://cms.example/media/m2", alt: "Two" });
});

test("rich text links to email addresses and phone numbers, but not to scripts", () => {
  const link = (href, attrs) =>
    richTextHtml(
      JSON.stringify({
        type: "doc",
        content: [
          {
            type: "paragraph",
            content: [{ type: "text", text: "Go", marks: [{ type: "link", attrs: { href, ...attrs } }] }],
          },
        ],
      }),
    );
  for (const href of ["mailto:mette@example.com?subject=Hi", "mailto:?subject=Hi", "tel:+4533123456"])
    assert.equal(link(href), `<p><a href="${href}">Go</a></p>`);
  for (const href of ["mailto:nobody", "tel:me", "javascript:alert('a@b.dk')", "//evil.test"])
    assert.equal(link(href), "<p>Go</p>");
  // The editor writes target="_blank" on every link; only new_tab is the choice of a person.
  assert.equal(link("/a", { target: "_blank" }), '<p><a href="/a">Go</a></p>');
  assert.equal(
    link("/a", { new_tab: true }),
    '<p><a href="/a" target="_blank" rel="noopener">Go</a></p>',
  );
});
