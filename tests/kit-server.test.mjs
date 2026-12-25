import assert from "node:assert/strict";
import http from "node:http";
import test from "node:test";
import {
  fetchItem,
  fetchPage,
  fetchPages,
  fetchPreview,
  queryItems,
  queryPages,
  sitemap,
} from "../kit/server.js";

/** Answers every request with `status` and `body`, and returns what the kit asked for. */
async function asked(run, status = 200, body = {}) {
  const requests = [];
  const server = http.createServer((request, response) => {
    requests.push(request);
    response.writeHead(status, { "Content-Type": "application/json" });
    response.end(JSON.stringify(body));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const cms = { cmsUrl: `http://127.0.0.1:${server.address().port}/`, key: "secret" };
  try {
    const answer = await run(cms).catch((error) => error);
    assert.equal(requests[0].headers.authorization, "Bearer secret");
    return { answer, url: decodeURIComponent(requests[0].url) };
  } finally {
    server.close();
  }
}

test("a query reaches the CMS as the parameters in CONTRACT.md", async () => {
  const pages = await asked((cms) =>
    queryPages({
      ...cms,
      parent: "/news",
      template: ["article", "column"],
      where: {
        category: ["jobs", "law"],
        hide_in_nav: false,
        year: { gte: 2026, lt: 2028 },
        author: undefined,
      },
      sort: ["-field.date", "title"],
      fields: ["teaser", "date"],
      limit: 10,
      offset: 0,
    }),
  );
  assert.equal(
    pages.url,
    "/api/headless/query?parent=/news&template=article&template=column&limit=10&offset=0" +
      "&field.category=jobs&field.category=law&field.hide_in_nav=false" +
      "&field.year.gte=2026&field.year.lt=2028&sort=-field.date,title&fields=teaser,date",
  );
  // No fields at all differs from every field.
  const items = await asked((cms) => queryItems({ ...cms, type: "teacher", fields: [], sort: "name" }));
  assert.equal(items.url, "/api/headless/items?type=teacher&sort=name&fields=");
  assert.equal((await asked(fetchPages)).url.replace(/\?$/, ""), "/api/headless/pages");
});

test("a route alias gives the page it leads to, also when the page moves again meanwhile", async () => {
  const slugs = [];
  const moves = { "/old": "/newer", "/newer": "/newest", "/newest": "/new", "/a": "/b", "/b": "/a" };
  const server = http.createServer((request, response) => {
    const slug = new URL(request.url, "http://cms").searchParams.get("slug");
    slugs.push(slug);
    response.statusCode = slug === "/new" ? 200 : 404;
    response.end(JSON.stringify(slug === "/new" ? { page: { slug } } : { error: "not found", moved_to: moves[slug] }));
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const cmsUrl = `http://127.0.0.1:${server.address().port}`;
  const content = await fetchPage({ cmsUrl, key: "secret", slug: "/old" });
  const endless = await fetchPage({ cmsUrl, key: "secret", slug: "/a" }).catch((error) => error);
  server.close();
  assert.equal(content.page.slug, "/new");
  assert.deepEqual(slugs, ["/old", "/newer", "/newest", "/new", "/a", "/b", "/a", "/b"]);
  // The page exists, so this must not pass for a missing page.
  assert.match(String(endless), /kept moving/);
});

test("a page or item that is not live is null, and any other failure throws", async () => {
  const page = (cms) => fetchPage({ ...cms, slug: "/about" });
  const item = (cms) => fetchItem({ ...cms, id: "footer", token: "t" });
  assert.equal((await asked(page, 404)).answer, null);
  assert.equal((await asked(page, 400)).answer, null);
  assert.equal((await asked(item, 404)).answer, null);
  assert.equal((await asked(item)).url, "/api/headless/items/footer?token=t");
  for (const [run, status] of [[page, 401], [page, 503], [fetchPages, 404], [item, 403]]) {
    const { answer } = await asked(run, status, { error: "why" });
    assert.match(answer.message, new RegExp(`${status}.*why`));
  }
});

test("a failing preview does not put its token in the error, which apps log", async () => {
  const preview = (cms) => fetchPreview({ ...cms, token: "private" });
  assert.equal((await asked(preview, 403)).answer, null);
  const { answer } = await asked(preview, 500);
  assert.ok(answer instanceof Error);
  assert.doesNotMatch(answer.message, /private/);
});

test("a sitemap lists each page at the site's address", () => {
  const xml = sitemap([{ slug: "/" }, { slug: "/about" }], "https://example.com/");
  assert.deepEqual(xml.match(/(?<=<loc>)[^<]*/g), ["https://example.com/", "https://example.com/about"]);
});
