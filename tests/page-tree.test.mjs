import assert from "node:assert/strict";
import test from "node:test";
import { buildPageTree, joinPath, parentPath, pathSegment, sectionPaths, segmentFor, usualTemplate } from "../web/src/admin/pageTree.ts";

test("tree keeps page identity, virtual ancestors, and prefix siblings separate", () => {
  const pages = [
    { id: "child", slug: "/about/team" },
    { id: "near", slug: "/about-us" },
    { id: "virtual", slug: "/news/2026/launch" },
    { id: "root", slug: "/" },
    { id: "parent", slug: "/about" },
  ];
  const root = buildPageTree(pages);
  assert.equal(root.page.id, "root");
  assert.deepEqual(root.children.map((n) => n.path), ["/about", "/about-us", "/news"]);
  assert.equal(root.children[0].page.id, "parent");
  assert.equal(root.children[0].children[0].page.id, "child");
  assert.equal(root.children[2].page, undefined);
  assert.equal(root.children[2].children[0].children[0].page.id, "virtual");
  assert.equal(pages[0].id, "child");
});

test("paths split and join", () => {
  assert.equal(parentPath("/about/team"), "/about");
  assert.equal(parentPath("/about"), "/");
  assert.equal(pathSegment("/about/team"), "team");
  assert.equal(joinPath("/", "about"), "/about");
  assert.equal(joinPath("/about", "team"), "/about/team");
  assert.equal(buildPageTree([]).page, undefined);
});

test("a title gives an address segment that the server accepts", () => {
  for (const [title, segment] of [
    ["Løn på 5 år: få det, du er værd!", "loen-paa-5-aar-faa-det-du-er-vaerd"],
    ["ÆØÅ", "aeoeaa"],
    // The same letters as a Mac pastes them from a file name, as a letter and a ring.
    ["A\u030Arhus", "aarhus"],
    ["  »Café« – Zoë's ", "cafe-zoes"],
    ["—", ""],
    [`${"ord ".repeat(19)}langtord`, "ord-".repeat(19).slice(0, -1)],
    ["a".repeat(100), "a".repeat(80)],
  ])
    assert.equal(segmentFor(title), segment, title);
});

test("a new page is offered the sections that the member may use, not the articles", () => {
  const page = (slug, template_id) => ({ slug, template_id });
  const pages = [
    page("/", "front"),
    page("/news", "section"),
    page("/culture", "section"),
    page("/contact", "plain"),
    page("/archive/2025/party", "article"),
    ...Array.from({ length: 30 }, (_, n) => page(`/news/a${n}`, "article")),
    // One article with a page below it does not make every article a section.
    page("/news/a1/gallery", "article"),
  ];
  const all = ["/", "/archive", "/archive/2025", "/culture", "/news", "/news/a1"];
  assert.deepEqual(sectionPaths(pages, ["/"]), all);
  assert.deepEqual(sectionPaths(pages, ["/news", "/new"]), ["/", "/new", "/news", "/news/a1"]);
  assert.equal(usualTemplate(pages, "/news"), "article");
  assert.equal(usualTemplate(pages, "/culture"), undefined);
});

test("a section whose template says so lists its pages by date, undated ones first", () => {
  const date = (name) => ({ name, label: name, kind: "date", required: false });
  const templates = [
    { id: "section", newest_first: true },
    { id: "plain" },
    { id: "article", fields: [date("date"), date("updated")] },
  ];
  const page = (slug, template_id, fields) => ({ id: slug, slug, template_id, fields });
  const articles = (section) => [
    page(`${section}/a`, "article", { date: "2025-01-01", updated: "2026-12-01" }),
    page(`${section}/b`, "article", { date: "2026-02-01" }),
    page(`${section}/c`, "article", {}),
  ];
  const root = buildPageTree(
    [page("/news", "section"), page("/about", "plain"), ...articles("/news"), ...articles("/about")],
    templates,
  );
  const names = (node) => node.children.map((child) => child.name).join("");
  assert.deepEqual(root.children.map((node) => [node.name, names(node)]), [["about", "abc"], ["news", "cba"]]);
});
