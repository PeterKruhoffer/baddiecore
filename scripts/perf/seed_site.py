"""Seeds the site that scripts/perf/site measures, and writes the requests its visitors cause.
Usage: python3 -I scripts/perf/seed_site.py ARTICLES URLS_FILE   (reads BASE_URL and ADMIN_PASSWORD from env)

A news site: a home page, and articles with an image, an author, a category, 3 to 12
rich-text sections and links to three other articles. A footer is a shared item.
URLS_FILE gets 10,000 paths to pick from at random: 90% published pages, where the
page at popularity rank r is read in proportion to 1/r; 5% the footer; and 5% the ten
latest articles of a category."""
import base64, http.cookiejar, json, os, random, sys, urllib.parse, urllib.request

articles, urls_file = int(sys.argv[1]), sys.argv[2]
base = os.environ["BASE_URL"]
random.seed(1)  # the same site and traffic every time
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))


def call(method, path, body=None):
    data = body if body is None or isinstance(body, bytes) else json.dumps(body).encode()
    req = urllib.request.Request(base + path, method=method, data=data,
                                 headers={"content-type": "application/json", "origin": base})
    with opener.open(req) as r:
        raw = r.read()
        return json.loads(raw) if raw else None


def field(name, kind, **more):
    return {"name": name, "label": name.title(), "kind": kind, "required": False, **more}


def item(type_id, name, fields):
    made = call("POST", "/api/admin/items", {"type_id": type_id, "name": name, "fields": fields})
    return call("POST", f"/api/admin/items/{made['id']}/publish", {"revision": made["revision"]})["id"]


WORDS = ("council harbour school budget summer bridge library evening market project teacher river "
         "station village plan report season concert ticket garden winter museum street morning").split()


def words(n):
    return " ".join(random.choice(WORDS) for _ in range(n)).capitalize()


def paragraph(n):
    return {"type": "paragraph", "content": [{"type": "text", "text": words(n) + "."}]}


def rich(paragraphs):
    return json.dumps({"type": "doc", "content": [paragraph(random.randint(30, 80)) for _ in range(paragraphs)]})


def publish(page):
    page = call("PUT", f"/api/admin/pages/{page['id']}", page)
    call("POST", f"/api/admin/pages/{page['id']}/publish", {"revision": page["revision"]})


call("POST", "/api/login", {"username": "admin", "password": os.environ["ADMIN_PASSWORD"]})
types = {}
for name, fields in {
    "Author": [field("role", "text"), field("bio", "textarea")],
    "Category": [],
    "Footer": [field("address", "textarea"), field("phone", "text"), field("opening_hours", "textarea")],
}.items():
    types[name] = call("POST", "/api/admin/item-types", {"name": name, "description": "", "fields": fields})["id"]
authors = [item(types["Author"], words(2), {"role": "Reporter", "bio": words(30)}) for _ in range(12)]
categories = [item(types["Category"], words(1), {}) for _ in range(6)]
footer = item(types["Footer"], "Footer", {"address": words(8), "phone": "+45 12 34 56 78", "opening_hours": words(12)})
png = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
images = [call("POST", f"/api/admin/media?filename=photo-{i}.png", png)["id"] for i in range(20)]
template = call("POST", "/api/admin/templates", {
    "name": "Article", "description": "",
    "regions": [{"name": "main", "allowed_component_types": ["hero", "text", "callout", "cards"], "max_components": 20}],
    "fields": [field("teaser", "textarea"), field("date", "date"),
               field("author", "item", item_types=[types["Author"]]),
               field("category", "item", item_types=[types["Category"]])]})["id"]


def component(number, type_id, fields):
    return {"id": f"c{number}", "type_id": type_id, "region": "main", "fields": fields}


pages = []
for i in range(articles):
    pages.append(call("POST", "/api/admin/pages", {
        "title": words(6), "slug": f"/news/article-{i}", "template_id": template,
        "fields": {"teaser": words(25), "date": f"2026-{i % 12 + 1:02}-{i % 28 + 1:02}",
                   "author": random.choice(authors), "category": random.choice(categories)}}))
for page in pages:
    related = [{"title": other["title"], "body": words(15), "link": other["id"]} for other in random.sample(pages, 3)]
    parts = [component(0, "hero", {"title": page["title"], "body": rich(1), "image": random.choice(images)})]
    parts += [component(n, "text", {"title": words(5), "body": rich(random.randint(1, 3))})
              for n in range(1, random.randint(3, 12) + 1)]
    parts.append(component(len(parts), "cards", {"title": "Read more", "cards": related}))
    publish({**page, "components": parts})
home = next(page for page in call("GET", "/api/admin/bootstrap")["pages"] if page["slug"] == "/")
latest = [{"title": page["title"], "body": words(15), "link": page["id"]} for page in pages[:9]]
publish({**home, "components": home["components"] + [component(0, "cards", {"title": "Latest", "cards": latest})]})

ranked = ["/"] + [page["slug"] for page in pages]
content = random.choices(ranked, [1 / rank for rank in range(1, len(ranked) + 1)], k=9000)
paths = ["/api/headless/content?" + urllib.parse.urlencode({"slug": slug}, safe="/") for slug in content]
paths += [f"/api/headless/items/{footer}"] * 500
paths += ["/api/headless/query?" + urllib.parse.urlencode(
    {"under": "/news", "field.category": random.choice(categories), "sort": "-field.date", "limit": 10}, safe="/")
    for _ in range(500)]
random.shuffle(paths)
with open(urls_file, "w") as out:
    out.writelines(path + "\n" for path in paths)
print("seeded", articles, "articles")
