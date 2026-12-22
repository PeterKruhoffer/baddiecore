"""Seeds a perf run: publishes Home and N pages with 8 text components and one alias each.
Usage: python3 -I scripts/perf/seed.py N   (reads BASE_URL and ADMIN_PASSWORD from env)"""
import http.cookiejar, json, os, sys, urllib.request

base = os.environ["BASE_URL"]
jar = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))


def call(method, path, body=None):
    req = urllib.request.Request(base + path, method=method,
                                 data=None if body is None else json.dumps(body).encode(),
                                 headers={"content-type": "application/json", "origin": base})
    with opener.open(req) as r:
        raw = r.read()
        return json.loads(raw) if raw else None


call("POST", "/api/login", {"username": "admin", "password": os.environ["ADMIN_PASSWORD"]})
boot = call("GET", "/api/admin/bootstrap")
home = boot["pages"][0]
call("POST", f"/api/admin/pages/{home['id']}/publish", {"revision": home["revision"]})
text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. " * 12
for i in range(int(sys.argv[1])):
    page = call("POST", "/api/admin/pages", {"title": f"Page {i}", "slug": f"/p{i}", "template_id": "homepage"})
    page["components"] = [
        {"id": f"b{j}", "type_id": "text", "region": "main",
         "fields": {"title": f"Section {j}", "body": text}}
        for j in range(8)
    ]
    page["aliases"] = [f"/old{i}"]
    page = call("PUT", f"/api/admin/pages/{page['id']}", page)
    call("POST", f"/api/admin/pages/{page['id']}/publish", {"revision": page["revision"]})
print("seeded", sys.argv[1])
