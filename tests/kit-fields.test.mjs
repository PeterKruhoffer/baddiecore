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
  const { src, alt, attributes } = image(component, "photo", options);
  assert.deepEqual(
    { src, alt, attributes },
    {
      src: "https://cms.example/media/m2",
      alt: "Two",
      attributes: { "data-baddie-field": "photo" },
    },
  );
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
  const gone = image(component, "gone", options);
  assert.deepEqual([gone.src, gone.img, gone.attributes], [undefined, undefined, hidden("gone")]);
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

test("rich text shows a table with its headers named", () => {
  const cell = (type, text, more = {}) => ({
    type,
    content: [{ type: "paragraph", content: [{ type: "text", text, ...more }] }],
  });
  const table = (...rows) =>
    richTextHtml(
      JSON.stringify({
        type: "doc",
        content: [{ type: "table", content: rows.map((content) => ({ type: "tableRow", content })) }],
      }),
      { cmsUrl: "https://cms.example" },
    );
  const pdf = { marks: [{ type: "link", attrs: { href: "/media/1/pay.pdf" } }] };
  assert.equal(
    table(
      [cell("tableHeader", "Year"), cell("tableHeader", "<Pay>")],
      [cell("tableHeader", "2026"), cell("tableCell", "42", pdf)],
    ),
    '<div style="overflow-x: auto" tabindex="0"><table><thead><tr><th scope="col"><p>Year</p></th>' +
      '<th scope="col"><p>&lt;Pay&gt;</p></th></tr></thead><tbody><tr><th scope="row"><p>2026</p></th>' +
      '<td><p><a href="https://cms.example/media/1/pay.pdf">42</a></p></td></tr></tbody></table></div>',
  );
  const striped = { type: "table", attrs: { striped: true }, content: [{ type: "tableRow", content: [cell("tableCell", "a")] }] };
  assert.match(richTextHtml(JSON.stringify({ type: "doc", content: [striped] })), /<table data-striped><tbody>/);
  assert.match(table([cell("tableCell", "a")]), /<table><tbody><tr><td><p>a<\/p><\/td><\/tr><\/tbody>/);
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

test("an image loads a copy that suits the screen, as large as the field or your code says", () => {
  const photo = { id: "p", alt: "", content_type: "image/jpeg", width: 4000, height: 3000 };
  const at = (w) => `https://cms.example/media/p?w=${w}`;
  const show = (display_size, item = {}, own = {}) => {
    const content = {
      page: { components: [{ id: "c", type_id: "hero", region: "main", fields: { photo: "p" } }] },
      component_types: [{ id: "hero", fields: [{ name: "photo", kind: "media", display_size }] }],
    };
    const [hero] = region(content, "main").components;
    const media = [{ ...photo, ...item }];
    return image(hero, "photo", { media, cmsUrl: options.cmsUrl, ...own });
  };
  const size = ({ img }) => [img.width, img.height];
  const widths = ({ img }) => img.srcSet.match(/\S+w(?=,|$)/g);

  const plain = show();
  assert.deepEqual([plain.src, plain.width, plain.height], ["https://cms.example/media/p", 4000, 3000]);
  assert.deepEqual(size(plain), [4000, 3000]);
  assert.equal(plain.img.src, at(1600));
  assert.equal(plain.img.srcSet, `${at(640)} 640w, ${at(1600)} 1600w, ${at(2400)} 2400w`);
  // The copy for 1600 of a smaller image is as wide as that image.
  assert.deepEqual(widths(show(undefined, { width: 1000, height: 500 })), ["640w", "1000w"]);
  assert.deepEqual(widths(show(undefined, { width: 500, height: 250 })), ["500w"]);

  // A field's width keeps the shape, and never blows an image up.
  assert.deepEqual(size(show({ width: 800 })), [800, 600]);
  assert.equal(show({ width: 800 }).img.sizes, "(max-width: 800px) 100vw, 800px");
  assert.deepEqual(size(show({ width: 800 }, { width: 400, height: 300 })), [400, 300]);
  // With a height it crops. A square of a 4:3 photo needs a copy wider than the square.
  const square = show({ width: 600, height: 600 });
  assert.deepEqual(size(square), [600, 600]);
  assert.deepEqual(square.img.style, { aspectRatio: "600 / 600", objectFit: "cover" });
  assert.equal(square.img.sizes, "(max-width: 800px) 100vw, 800px");
  // Your own code wins.
  assert.deepEqual(size(show({ width: 800 }, {}, { width: 160 })), [160, 120]);
  assert.deepEqual(size(show(undefined, {}, { height: "300" })), [400, "300"]);
  assert.deepEqual(size(show(undefined, {}, { width: "100%" })), ["100%", undefined]);
  assert.equal(show({ width: 600, height: 600 }, {}, { width: 80, height: 60 }).img.style, undefined);
  assert.match(show(undefined, {}, { loading: "lazy" }).img.sizes, /^auto, /);

  // Published before the CMS measured images, or a kind that has no copies.
  const unmeasured = { width: undefined, height: undefined };
  assert.equal(show(undefined, unmeasured).img.src, at(1600));
  assert.equal(show(undefined, unmeasured, { width: 160 }).img.src, at(640));
  const { img: moving } = show(undefined, { content_type: "image/gif" });
  assert.deepEqual([moving.src, moving.srcSet], ["https://cms.example/media/p", undefined]);
});

test("an image in a group entry, a shared item or the page itself has its field's size", () => {
  const photo = { id: "p", alt: "", content_type: "image/png", width: 2000, height: 1000 };
  const fields = [{ name: "photo", kind: "media", display_size: { width: 100 } }];
  const width = (source) => image(source, "photo", { media: [photo], cmsUrl: "/" }).img.width;
  const page = pageSource({
    page: { title: "", fields: { photo: "p", list: [{ photo: "p" }] } },
    template: { fields: [...fields, { name: "list", kind: "group", fields }] },
  });
  assert.equal(width(page), 100);
  assert.equal(width(groupEntries(page, "list")[0]), 100);
  const item = { id: "i", name: "", fields: { photo: "p" }, media: [photo], definitions: fields };
  assert.equal(width(sharedItems({ fields: { of: "i" } }, "of", [item])[0]), 100);
});
