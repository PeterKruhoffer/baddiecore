import { type Locator, type Page as BrowserPage } from "@playwright/test";
import { bootstrap, expect, test, type Workspace } from "./admin-fixture";
import type {
  Activity,
  Component,
  ComponentType,
  Item,
  Media,
  Page,
  Schedule,
  Template,
} from "../src/types";

const organization = {
  revision: 1,
  members: [{ id: "admin", name: "Admin", role: "admin", paths: [], groups: [] }],
  groups: [],
  single_sign_on: [],
};

async function addComponent(within: Locator, region: string, name: string) {
  await within
    .getByRole("button", { name: `Add component to ${region}`, exact: true })
    .first()
    .click();
  await within
    .page()
    .getByRole("dialog", { name: "Add a component" })
    .getByRole("option", { name: new RegExp(`^${name}`) })
    .click();
}

async function openWorkspace(page: BrowserPage, data: Workspace = bootstrap()) {
  const writes: { url: string; body: Record<string, any> }[] = [];
  const failures = { save: false, publish: false, review: false, overview: false };
  /** Raise `page_history` to say that someone submitted, decided on or published something. */
  const activity: Activity & { page_history: number } = {
    page_history: 1,
    item_history: null,
    open: [],
    draft: null,
  };
  /** What the admin said it has open, oldest first. */
  const shown: string[] = [];
  await page.route("**/api/**", async (route) => {
    const req = route.request();
    const url = new URL(req.url()).pathname;
    const body = req.method() === "GET" ? undefined : req.postDataJSON();
    if (url === "/api/admin/activity") {
      const id = body.open?.id ?? "nothing";
      if (shown.at(-1) !== id) shown.push(id);
      return route.fulfill({ json: activity });
    }
    if (body) writes.push({ url, body });
    if (url === "/api/admin/overview" && failures.overview)
      return route.fulfill({ status: 502, json: { error: "Bad gateway" } });
    if (url === "/api/admin/overview")
      return route.fulfill({
        json: { ...data, pages: data.pages.map((p) => ({ ...p, components: null })) },
      });
    if (url === "/api/auth/config") return route.fulfill({ json: { method: "password" } });
    if (url === "/api/account/password")
      return body.current_password === "old-password"
        ? route.fulfill({ status: 204 })
        : route.fulfill({ status: 403, json: { error: "current password is incorrect" } });
    if (url === "/api/admin/agents") return route.fulfill({ json: { url: null, agents: [] } });
    if (url === "/api/admin/organization")
      return route.fulfill({
        json: req.method() === "PUT" ? { ...body, revision: body.revision + 1 } : organization,
      });
    if (/^\/api\/admin\/members\/[^/]+\/password$/.test(url)) return route.fulfill({ status: 204 });
    if (/^\/api\/admin\/pages\/[^/]+$/.test(url) && req.method() === "GET")
      return route.fulfill({ json: data.pages.find((p) => p.id === url.split("/").at(-1)) });
    if (/^\/api\/admin\/pages\/[^/]+$/.test(url) && req.method() === "PUT") {
      if (failures.save)
        return route.fulfill({
          status: 409,
          json: { error: "Draft changed. Reload before saving." },
        });
      const index = data.pages.findIndex((p) => p.id === url.split("/").at(-1));
      data.pages[index] = { ...body, revision: body.revision + 1 } as Page;
      return route.fulfill({ json: data.pages[index] });
    }
    if (url === "/api/admin/pages/home/publish") {
      if (failures.publish)
        return route.fulfill({
          status: 409,
          json: { error: "Publication conflict. Reload the draft." },
        });
      data.pages[0].published_revision = body.revision;
      if (body.unpublish_at)
        data.expiries = [{ page_id: "home", unpublish_at: body.unpublish_at, set_by: "test-user" }];
      return route.fulfill({ json: data.pages[0] });
    }
    if (url === "/api/admin/pages/home/unpublish") {
      data.pages[0].published_revision = null;
      return route.fulfill({ json: data.pages[0] });
    }
    const hidden = /^\/api\/admin\/pages\/home\/components\/([^/]+)\/unpublish$/.exec(url)?.[1];
    if (hidden) {
      const home = data.pages[0];
      home.components = home.components.map((b) => (b.id === hidden ? { ...b, hidden: true } : b));
      home.revision += 1;
      return route.fulfill({ json: home });
    }
    if (url === "/api/admin/pages/home/schedule" && req.method() === "PUT") {
      data.schedules = [
        { page_id: "home", ...body, scheduled_by: "test-user", error: null } as Schedule,
      ];
      return route.fulfill({ json: data.schedules[0] });
    }
    if (url === "/api/admin/pages/home/schedule" && req.method() === "DELETE") {
      data.schedules = [];
      return route.fulfill({ status: 204 });
    }
    if (url === "/api/admin/pages/home/expiry") {
      data.expiries =
        req.method() === "DELETE"
          ? []
          : [{ page_id: "home", unpublish_at: body.unpublish_at, set_by: "test-user" }];
      return req.method() === "DELETE"
        ? route.fulfill({ status: 204 })
        : route.fulfill({ json: data.expiries[0] });
    }
    if (url === "/api/admin/pages/home/live") {
      // What readers see: the page before its hero was reworded, with one more component.
      const live = structuredClone(data.reviews[0].content);
      live.page.title = "Welcome";
      live.page.components[0].fields.title = "A home for your first idea.";
      live.page.components.push({
        ...live.page.components[1],
        id: "old-text",
        fields: { title: "Closed in May" },
      });
      return route.fulfill({ json: live });
    }
    if (url === "/api/admin/pages/home/preview")
      return route.fulfill({
        json: {
          token: "preview-token",
          expires_at: 1_900_000_000,
          url: "https://app.example/api/preview?token=preview-token&slug=%2F",
        },
      });
    if (url === "/api/admin/webhooks")
      return route.fulfill({
        json: {
          url: "https://app.example/api/revalidate",
          deliveries: [
            {
              payload: {
                id: "b",
                occurred_at: 1_800_000_100,
                event: "page.unpublished",
                page_id: "news",
                revision: null,
                slug: null,
                paths: ["/news", "/old-news"],
              },
              attempts: 3,
              next_attempt_at: 1_800_000_400,
              delivered_at: null,
              error: "HTTP 503",
            },
            {
              payload: {
                id: "a",
                occurred_at: 1_800_000_000,
                event: "page.published",
                page_id: "home",
                revision: 12,
                slug: "/",
                paths: ["/"],
              },
              attempts: 1,
              next_attempt_at: null,
              delivered_at: 1_800_000_001,
              error: null,
            },
          ],
        },
      });
    if (url === "/api/admin/pages/home/submit") {
      data.reviews[0] = {
        ...data.reviews[0],
        status: "submitted",
        message: body.message,
        content: { ...data.reviews[0].content, page: structuredClone(data.pages[0]) },
      };
      return route.fulfill({ json: data.reviews[0] });
    }
    if (url.startsWith("/api/admin/reviews/") && req.method() === "GET")
      return route.fulfill({ json: data.reviews.find((r) => r.id === url.split("/").at(-1)) });
    if (url.startsWith("/api/admin/reviews/")) {
      if (failures.review)
        return route.fulfill({ status: 409, json: { error: "Submission changed. Submit again." } });
      const review = data.reviews.find((r) => r.id === url.split("/").at(-1))!;
      review.status = body.approve ? "approved" : "changes_requested";
      review.feedback = body.feedback;
      review.reviewed_by = data.access.id;
      return route.fulfill({ json: review });
    }
    if (url === "/api/admin/pages/home/history") return route.fulfill({ json: history });
    if (url === "/api/admin/pages/home/history/7") {
      const old = structuredClone(data.pages[0]);
      old.title = "Old home";
      old.revision = 9;
      old.components = [{ ...old.components[0], fields: { title: "Last spring's headline" } }];
      return route.fulfill({
        json: {
          entry: history[1],
          content: { ...data.reviews[0].content, page: old },
        },
      });
    }
    if (url === "/api/admin/pages" && req.method() === "POST") {
      const created = {
        ...body,
        id: "new",
        aliases: [],
        components: [],
        seo: { title: "", description: "", image: null },
        revision: 1,
        published_revision: null,
      } as Page;
      data.pages.push(created);
      return route.fulfill({ status: 201, json: created });
    }
    if (url === "/api/admin/templates" && req.method() === "POST") {
      const template = { ...body, id: "campaign" } as Template;
      data.templates.push(template);
      return route.fulfill({ json: template });
    }
    if (url === "/api/admin/templates/campaign" && req.method() === "PUT") {
      data.templates[1] = body;
      return route.fulfill({ json: body });
    }
    if (url === "/api/admin/component-types/hero" && req.method() === "PUT") {
      data.component_types[0] = body as ComponentType;
      return route.fulfill({ json: body });
    }
    return route.fulfill({ status: 500, json: { error: `Unexpected test request: ${url}` } });
  });
  await page.goto("/admin");
  await expect(page.getByRole("heading", { name: "Work queue" })).toBeVisible();
  if (!(await page.getByRole("navigation", { name: "Content navigation" }).isVisible())) {
    await page.getByRole("button", { name: "Navigation", exact: true }).click();
  }
  await page.getByRole("button", { name: /^All pages/ }).click();
  await expect(page.getByRole("heading", { name: "Pages", exact: true })).toBeVisible();
  return { data, writes, failures, activity, shown };
}

/** Lets the admin ask at once whether anything happened, as it does when its tab is shown. */
async function lookAgain(page: BrowserPage) {
  const answer = page.waitForResponse("**/api/admin/activity");
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await answer;
}

test("queue decisions return the submitted page to drafts without hiding newer edits", async ({
  page,
}) => {
  const data = bootstrap();
  data.pages[1].revision++;
  await openWorkspace(page, data);
  await page.getByRole("button", { name: "Work queue" }).click();
  const queue = page.getByRole("main");
  await expect(queue.getByRole("button", { name: /Other drafts 1/ })).toBeVisible();
  await expect(queue.getByRole("button", { name: /Team .*Edit$/ })).toBeVisible();
  await queue.getByRole("button", { name: /Home .*Review$/ }).click();
  // The row opens that submission in Reviews.
  const reviews = page.getByRole("region", { name: "Reviews" });
  await expect(reviews.getByRole("heading", { name: "Home", level: 2 })).toBeVisible();
  await reviews.getByRole("textbox", { name: /Feedback/ }).fill("Please shorten the title");
  await reviews.getByRole("button", { name: "Request changes" }).click();
  await expect(reviews.getByRole("status")).toContainText("Asked for changes to “Home”");
  await page.getByRole("button", { name: "Work queue" }).click();
  await expect(queue.getByRole("button", { name: /Other drafts 2/ })).toBeVisible();
  await queue
    .getByRole("button", { name: /Home .*you asked for changes.*Please shorten the title/ })
    .click();
  await expect(page.getByLabel("Page title")).toHaveValue("Home");
});

test("the queue tells what waits for this member from what waits for somebody else", async ({
  page,
}) => {
  const data = bootstrap("editor");
  const [home, team] = data.pages;
  const draft = (id: string) => ({ ...team, id, title: id, slug: `/${id}` });
  data.pages.push(draft("mine"), draft("theirs"), draft("late"));
  data.edits = ["mine", "theirs", "late"].map((page_id) => ({
    page_id,
    edited_at: 1_765_400_000,
    edited_by: page_id === "mine" ? "test-user" : "carla",
  }));
  Object.assign(data.reviews[0], {
    submitted_by: "test-user",
    status: "changes_requested",
    reviewed_by: "carla",
    feedback: "Shorter, please",
  });
  data.reviews[1].submitted_by = "test-user";
  // Saved after it was submitted, so the server refuses a decision on it.
  data.reviews.push({
    ...data.reviews[1],
    id: "late",
    submission_id: "submission-late",
    submitted_by: "carla",
    content: { ...data.reviews[1].content, page: { ...draft("late"), revision: 3 } },
  });
  await openWorkspace(page, data);
  const link = page.getByRole("button", { name: /^Work queue/ });
  const queue = page.getByRole("main");
  const only = async (tab: string, rows: RegExp[]) => {
    await queue.getByRole("button", { name: new RegExp(`^${tab}`) }).click();
    await expect(queue.getByRole("button", { name: /(Edit|View|Review)$/ })).toHaveText(rows);
  };
  await expect(link).toHaveText(/2 to do/);
  await link.click();
  await only("To do 2", [/Home.*carla asked for changes.*Shorter, please.*Edit/, /mine.*Edit/]);
  await only("Waiting 1", [/Team.*Submitted by you.*View/]);
  await only("Other drafts 2", [
    /theirs.*Last edited by carla.*Edit/,
    /late.*submitted again.*Edit/,
  ]);

  // The same content for a reviewer, who decides on what the editor waits for.
  data.access.role = "reviewer";
  data.access.id = "rikke";
  await page.reload();
  await expect(link).toHaveText(/1 to do/);
  await expect(queue.getByRole("button", { name: /^Waiting/ })).toHaveCount(0);
  await only("To do 1", [/Team.*Submitted by test-user.*Review/]);
  const decision = page.getByRole("complementary", { name: "Review decision" });
  const approve = decision.getByRole("button", { name: /^Approve/ });
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  await expect(approve).toBeVisible();
  await page
    .getByRole("navigation", { name: "Submissions" })
    .getByRole("button", { name: /^late/ })
    .click();
  await expect(decision).toContainText("nobody can approve this version");
  await expect(approve).toHaveCount(0);

  // Nothing waits for an editor whose section is all live.
  data.access.role = "editor";
  data.access.id = "nora";
  data.reviews = [];
  data.pages = [{ ...home, published_revision: home.revision }];
  await page.goto("/admin");
  await expect(queue.getByText("Nothing needs you now.")).toBeVisible();
  await expect(link).not.toContainText("to do");
});

const history = [
  {
    id: 8,
    page_id: "home",
    event: "changes_requested",
    revision: 12,
    title: "Home",
    slug: "/",
    by: "reviewer",
    at: 1_765_400_000,
    via: null,
    feedback: "Shorten the intro",
    publish_at: null,
  },
  {
    id: 7,
    page_id: "home",
    event: "published",
    revision: 9,
    title: "Old home",
    slug: "/",
    by: "admin",
    at: 1_765_300_000,
    via: "schedule",
    feedback: "",
    publish_at: null,
  },
];

async function capture(page: BrowserPage, name: string) {
  if (process.env.UI_SCREENSHOTS_DIR) {
    await page.screenshot({
      path: `${process.env.UI_SCREENSHOTS_DIR}/${name}.png`,
      fullPage: true,
    });
  }
}

const showPreview = (page: BrowserPage) =>
  page.getByRole("button", { name: "Preview", exact: true }).click();
const showContent = (page: BrowserPage) =>
  page.getByRole("button", { name: "Content", exact: true }).click();

test("a rejected draft links to the missing field even after switching components", async ({
  page,
}) => {
  await openWorkspace(page);
  await expect(page.getByRole("navigation").getByText("Page tree")).toHaveCount(0);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.route("**/api/admin/pages/home", (route) =>
    route.fulfill({ status: 400, json: { error: "field title is required" } }),
  );
  const title = page.getByRole("textbox", { name: "Title *", exact: true });
  await title.clear();
  await showPreview(page);
  await page.getByRole("heading", { name: "Built around your content." }).click();
  await page.getByRole("button", { name: "Save draft" }).click();
  await page.getByRole("button", { name: /Hero 1 · Title:/ }).click();
  await expect(title).toBeFocused();
  await title.fill("Corrected");
  await expect(page.getByRole("group", { name: "Fields to correct" })).toHaveCount(0);
});

test("fields retain focus, update the preview, and keep edits across modes and guarded navigation", async ({
  page,
}) => {
  await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const title = page.getByRole("textbox", { name: "Title *", exact: true });
  await title.fill("A better home");
  await title.pressSequentially(" for ideas");
  await expect(title).toBeFocused();
  await expect(title).toHaveValue("A better home for ideas");
  await showPreview(page);
  await expect(page.getByRole("heading", { name: "A better home for ideas" })).toBeVisible();
  await capture(page, "blue-editor");
  await page.getByRole("button", { name: "Content", exact: true }).click();
  await expect(page.getByRole("main")).toBeHidden();
  await expect(title).toHaveValue("A better home for ideas");
  await showPreview(page);
  await expect(page.getByRole("main")).toBeVisible();
  page.once("dialog", (dialog) => dialog.dismiss());
  await page.getByRole("button", { name: "Team", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Page title" })).toHaveValue("Home");
  await showContent(page);
  await expect(title).toHaveValue("A better home for ideas");
  await showPreview(page);
  const canvas = page.getByRole("main").locator(":scope > div").first();
  await page.getByRole("button", { name: "Tablet" }).click();
  await expect(canvas).toHaveCSS("width", "768px");
  await page.getByLabel("Custom width in pixels").fill("543");
  await page.getByRole("button", { name: "Add width" }).click();
  await expect(canvas).toHaveCSS("width", "543px");
  await page.getByRole("button", { name: "Mobile", exact: true }).click();
  await expect(page.getByRole("button", { name: "Mobile", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

test("preview selection, reordering and removal preserve component identity and region limits", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await showPreview(page);
  await page.getByRole("main").getByRole("heading", { name: "Built around your content." }).click();
  await page.getByRole("textbox", { name: "Title", exact: true }).fill("Reordered copy");
  await page.getByRole("button", { name: "Move Hero down", exact: true }).click();
  const aside = page.getByRole("button", { name: "Add component to aside", exact: true });
  const dialog = page.getByRole("dialog", { name: "Add a component" });
  await aside.click();
  await expect(dialog.getByRole("option")).toHaveText([/^Text/, /^Callout/]);
  // The search takes the first match with Enter.
  await page.keyboard.type("call");
  await expect(dialog.getByRole("option")).toHaveText([/^Callout/]);
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  await addComponent(page.locator("body"), "aside", "Callout");
  await expect(page.getByRole("alert")).toContainText("aside allows up to 2 components");
  await page.getByRole("button", { name: "Remove component", exact: true }).click();
  await addComponent(page.locator("body"), "aside", "Text");
  await page.getByRole("textbox", { name: "Title", exact: true }).fill("New aside copy");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  const components = state.writes[0].body.components;
  expect(components.slice(0, 3).map((component: { id: string }) => component.id)).toEqual([
    "copy",
    "intro",
    "note",
  ]);
  expect(components[0].fields.title).toBe("Reordered copy");
  expect(components[1].fields.title).toBe("A home for your next idea.");
  expect(components[2].fields.title).toBe("A separate region");
  expect(components).toHaveLength(4);
  expect(components[3]).toMatchObject({
    type_id: "text",
    region: "aside",
    fields: { title: "New aside copy", body: "" },
  });
});

test("confirmation cancels without writes; publishing saves first and uses the new revision only for this page", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("textbox", { name: "Title *", exact: true }).fill("Ready to publish");
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("Child pages will not be published");
  await capture(page, "blue-publishing");
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(state.writes).toEqual([]);
  await expect(page.getByRole("button", { name: "Publish", exact: true })).toBeFocused();
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  await dialog.getByRole("button", { name: "Save and publish" }).click();
  await expect(dialog).not.toBeVisible();
  expect(state.writes.map((w) => w.url)).toEqual([
    "/api/admin/pages/home",
    "/api/admin/pages/home/publish",
  ]);
  expect(state.writes[0].body.components[0].fields.title).toBe("Ready to publish");
  expect(state.writes[1].body).toEqual({ revision: 13 });
  expect(state.data.pages[1].published_revision).toBeNull();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
});

test("history lists publications and review decisions, previews a version and restores it into the draft", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "History", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "History" });
  const list = page.getByRole("list", { name: "Page history" });
  await expect(list).toContainText("Changes requested");
  await expect(list).toContainText("Shorten the intro");
  await expect(list).toContainText("Published on schedule");
  await expect(list.getByRole("button", { name: "View" })).toHaveCount(1);
  if (process.env.UI_SCREENSHOTS_DIR)
    await dialog.screenshot({
      path: `${process.env.UI_SCREENSHOTS_DIR}/history-list.png`,
    });
  await list.getByRole("button", { name: /View revision 9/ }).click();
  await expect(dialog.getByRole("heading", { name: "Old home" })).toBeVisible();
  await expect(dialog).toContainText("Last spring's headline");
  await capture(page, "history-version");
  await dialog.getByRole("button", { name: "Restore into draft" }).click();
  await expect(dialog).not.toBeVisible();
  // Restoring only changes the draft; nothing is written until the editor saves.
  expect(state.writes).toEqual([]);
  await expect(page.getByLabel("Page title")).toHaveValue("Old home");
  await expect(page.getByText("Unsaved changes", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  expect(state.writes.map((w) => w.url)).toEqual(["/api/admin/pages/home"]);
  expect(state.writes[0].body).toMatchObject({ title: "Old home", slug: "/", revision: 12 });
  expect(state.writes[0].body.components.map((b: { id: string }) => b.id)).toEqual(["intro"]);
});

test("history opens beside the page, and shows a version on the site itself", async ({ page }) => {
  const state = await openWorkspace(page, { ...bootstrap(), app_preview: true });
  const asked: string[] = [];
  await page.route("**/api/admin/pages/home/**/preview**", (route) => {
    const { pathname } = new URL(route.request().url());
    asked.push(pathname);
    const token = pathname.includes("/history/") ? "old" : "draft";
    return route.fulfill({
      json: { token, expires_at: 1, url: `https://app.example/api/preview?token=${token}` },
    });
  });
  await page.route("https://app.example/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.startsWith("/kit/"))
      return route.fulfill({ path: `..${url.pathname}`, contentType: "text/javascript" });
    return route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><title>App</title><h1>The ${url.searchParams.get("token")} page</h1>
        <script type="module">
          import { startBridge } from "/kit/bridge.js";
          startBridge({ cmsOrigin: "http://127.0.0.1:5173/admin" });
        </script>`,
    });
  });
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const history = page.getByRole("button", { name: "History", exact: true });
  await history.click();
  const dialog = page.getByRole("dialog", { name: "History" });
  await dialog.getByRole("button", { name: /View revision 9/ }).click();
  const version = page.frameLocator('iframe[title="Revision 9 as it was published"]');
  await expect(version.getByRole("heading", { name: "The old page" })).toBeVisible();
  expect(asked).toContain("/api/admin/pages/home/history/7/preview");
  await capture(page, "history-on-site");
  // Escape closes it from inside the site too.
  await version.getByRole("heading").click();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(history).toBeFocused();
  expect(state.writes.filter((w) => !w.url.includes("/preview"))).toEqual([]);

  await history.click();
  await dialog.getByRole("button", { name: /View revision 9/ }).click();
  await dialog.getByRole("button", { name: "Restore into draft" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByLabel("Page title")).toHaveValue("Old home");
  await expect.poll(() => state.writes.at(-1)?.body?.title).toBe("Old home");
});

test("editors hide a component from the live site and unpublish a page without losing unsaved edits", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Unpublish Hero", exact: true }).click();
  await expect(page.getByText("Hidden", { exact: true })).toBeVisible();
  await showPreview(page);
  await expect(page.getByText("Hidden from the live site", { exact: true })).toBeVisible();
  await capture(page, "hidden-component");
  await showContent(page);
  expect(state.writes.at(-1)).toEqual({
    url: `/api/admin/pages/home/components/${state.data.pages[0].components[0].id}/unpublish`,
    body: { revision: 12 },
  });

  await page.getByRole("textbox", { name: "Page title" }).fill("Unsaved title");
  await page.getByRole("button", { name: "Unpublish", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("Child pages stay published");
  await capture(page, "unpublish-page");
  await dialog.getByRole("button", { name: "Unpublish page", exact: true }).click();
  await expect(dialog).not.toBeVisible();
  await expect(page.getByRole("button", { name: "Unpublish", exact: true })).toHaveCount(0);
  await expect(page.getByRole("textbox", { name: "Page title" })).toHaveValue("Unsaved title");
  await expect(page.getByText("Unsaved changes", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Show Hero on live site", exact: true }).click();
  await showPreview(page);
  await expect(page.getByText("Hidden from the live site", { exact: true })).toHaveCount(0);
});

test("save conflicts prevent publication and retain edits; a later publish failure keeps the saved draft and dialog", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  state.failures.save = true;
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("textbox", { name: "Title *", exact: true }).fill("Keep my changes");
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Save and publish" }).click();
  await expect(dialog.getByRole("alert")).toContainText("Draft changed");
  expect(state.writes.map((w) => w.url)).toEqual(["/api/admin/pages/home"]);
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Title *", exact: true })).toHaveValue(
    "Keep my changes",
  );
  state.failures.save = false;
  state.failures.publish = true;
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  await dialog.getByRole("button", { name: "Save and publish" }).click();
  await expect(dialog.getByRole("alert")).toContainText("Publication conflict");
  await expect(dialog.getByRole("button", { name: "Publish page", exact: true })).toBeEnabled();
  await expect(dialog).toContainText("13");
  expect(state.data.pages[0].published_revision).toBe(11);
});

test("route aliases preserve multiline editing, save with the draft, and can be removed", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Team", exact: true }).click();
  await page.getByText("Page details · Landing page", { exact: true }).click();
  const aliases = page.getByRole("textbox", { name: "Route aliases", exact: true });
  await expect(aliases).toHaveValue("");
  await expect(aliases).toHaveAttribute("aria-describedby", "route-alias-help");
  await capture(page, "aliases-empty");
  await aliases.fill("/team");
  await aliases.press("End");
  await aliases.press("Enter");
  await aliases.pressSequentially("/meet-us");
  await expect(aliases).toHaveValue("/team\n/meet-us");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  expect(state.writes[0].body.aliases).toEqual(["/team", "/meet-us"]);
  expect(state.writes[0].body.slug).toBe("/about/team");
  await expect(page.getByText("Saved draft · Revision 5", { exact: true })).toBeVisible();
  await capture(page, "aliases-saved");
  await page.setViewportSize({ width: 390, height: 844 });
  await aliases.scrollIntoViewIfNeeded();
  await expect(aliases).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await capture(page, "aliases-narrow");
  await aliases.fill("");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  expect(state.writes[1].body.aliases).toEqual([]);
});

test("a move shows what it changes, sends exactly those pages, and can be undone", async ({
  page,
}) => {
  const data = bootstrap();
  data.templates.unshift({ ...data.templates[0], id: "article", name: "Article" });
  await openWorkspace(page, data);
  const sent: Record<string, any>[] = [];
  const row = { title: "Team", revision: 4, other_edits: true, scheduled: false, in_review: false };
  await page.route("**/api/admin/pages/team/move**", async (route) => {
    const request = route.request();
    if (request.method() === "POST") {
      sent.push(request.postDataJSON());
      return route.fulfill({
        json: { ...bootstrap().pages[1], slug: "/team", aliases: ["/about/team"], revision: 5 },
      });
    }
    const to = new URL(request.url()).searchParams.get("to")!;
    if (to === "/taken") return route.fulfill({ status: 409, json: { error: "/taken is used" } });
    const from = sent.length ? "/team" : "/about/team";
    const pages = [{ ...row, id: "team", from, to, live_path: from, live_to: to }];
    const home = { kind: "page", id: "home", name: "Home", path: "/" };
    return route.fulfill({
      json: {
        from,
        to,
        pages: to === from ? [{ ...pages[0], live_to: null }] : pages,
        dependents: [{ ...home, picks_page: true, names_path: false }],
        hidden_dependents: 2,
      },
    });
  });
  await page.getByRole("button", { name: "Team", exact: true }).click();
  await page.getByText("Page details · Landing page", { exact: true }).click();
  await page.getByRole("button", { name: "Move or rename…" }).click();
  const dialog = page.getByRole("dialog", { name: "Move Team" });
  await expect(dialog.getByRole("button", { name: "Move 1 page" })).toBeDisabled();
  await dialog.getByLabel("Parent").selectOption("/");
  await dialog.getByLabel("URL segment").fill("taken");
  await expect(dialog.getByRole("alert")).toContainText("/taken is used");
  await dialog.getByLabel("URL segment").fill("team");
  await expect(dialog.getByRole("heading", { name: "1 page moves, 1 of them live" })).toBeVisible();
  await expect(
    dialog.getByRole("heading", { name: "3 places point at these pages" }),
  ).toBeVisible();
  await expect(dialog.getByText("1 page keeps its other unpublished changes")).toBeVisible();
  await capture(page, "move-plan");
  await dialog.getByRole("button", { name: "Move 1 page" }).click();
  await expect(dialog).toBeHidden();
  expect(sent).toEqual([{ to: "/team", pages: [{ id: "team", from: "/about/team" }], live: true }]);
  await expect(page.getByRole("textbox", { name: "Route aliases" })).toHaveValue("/about/team");
  // A move loads the templates again, and the menu keeps the page's own.
  await expect(page.getByRole("combobox", { name: /^Template/ })).toHaveValue("landing");
  await page.getByRole("button", { name: "Move back…" }).click();
  await expect(dialog.getByLabel("Parent")).toHaveValue("/about");
  await expect(dialog.getByRole("button", { name: "Move 1 page" })).toBeEnabled();
});

test("search and sharing fields save with the draft", async ({ page }) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Team", exact: true }).click();
  await page.getByText("Search and sharing", { exact: true }).click();
  const title = page.getByRole("textbox", { name: "SEO title", exact: true });
  await expect(title).toHaveAttribute("placeholder", "Team");
  await title.fill("Mød holdet");
  await page.getByRole("textbox", { name: "Meta description", exact: true }).fill("Hvem vi er");
  await capture(page, "seo-filled");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  expect(state.writes[0].body.seo).toEqual({
    title: "Mød holdet",
    description: "Hvem vi er",
    image: null,
  });
});

test("editors choose who can read a page and see what is live until they publish", async ({
  page,
}) => {
  const data = bootstrap();
  data.pages[0].published_revision = 12;
  data.pages[1].audience = "members";
  const { writes } = await openWorkspace(page, data);
  const team = page.getByRole("button", { name: "Team Members only", exact: true });
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(team).toBeVisible();
  const field = page.getByLabel("Who can read this page");
  const badge = page.locator("header [data-audience]");
  await expect(field).toHaveValue("public");
  await expect(badge).toHaveCount(0);

  // The choice counts once it is published, so until then the page is still public.
  await field.selectOption("Members only");
  await expect(badge).toHaveText("Public until published");
  await expect(page.getByText("Files are separate")).toBeVisible();
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Publish Home?" });
  await expect(dialog).toContainText("Once this is published, only members can.");
  data.live_for_members = ["home"];
  await dialog.getByRole("button", { name: "Save and publish" }).click();
  await expect(dialog).toBeHidden();
  expect(writes.find((w) => w.url === "/api/admin/pages/home")?.body.audience).toBe("members");
  await expect(badge).toHaveText("Members only");

  // Opening it again says so before it happens.
  await field.selectOption("Everyone");
  await expect(badge).toHaveText("Members only until published");
  await page.getByRole("button", { name: "Submit for review" }).click();
  await expect(page.getByRole("dialog", { name: "Submit Home for review?" })).toContainText(
    "Once this is published, everyone can.",
  );
});

test("a review and a publication of several pages say who can read them from then on", async ({
  page,
}) => {
  const data = bootstrap();
  const live = structuredClone(data.reviews[0].content);
  data.pages[0].audience = "members";
  data.reviews[0].content.page.audience = "members";
  data.pages[1].published_revision = 3;
  data.live_for_members = ["team"];
  await openWorkspace(page, data);
  await page.route("**/api/admin/pages/home/live", (route) => route.fulfill({ json: live }));
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const panel = page.getByRole("complementary", { name: "Review decision" });
  await expect(panel).toContainText("Who can read it: Members only");
  await expect(panel).toContainText("Once this is published, only members can.");
  await expect(panel.getByRole("region", { name: "Changes" })).toContainText("Who can read it");

  await page.getByRole("button", { name: /^All pages/ }).click();
  await page.getByRole("checkbox", { name: /^Select all/ }).check();
  await page.getByRole("button", { name: "Publish…", exact: true }).click();
  await expect(page.getByRole("dialog").getByRole("listitem")).toHaveText([
    "Home / · Only members can read it from then on",
    "Team /about/team · Everyone can read it from then on",
  ]);
});

test("alias changes save before publication and survive a rejected save", async ({ page }) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByText("Page details · Landing page", { exact: true }).click();
  const aliases = page.getByRole("textbox", { name: "Route aliases", exact: true });
  await aliases.fill("/welcome");
  state.failures.save = true;
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("Draft changed");
  await expect(aliases).toHaveValue("/welcome");
  state.failures.save = false;
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Save and publish" }).click();
  await expect(page.getByRole("dialog")).not.toBeVisible();
  expect(state.writes.slice(1).map((write) => write.url)).toEqual([
    "/api/admin/pages/home",
    "/api/admin/pages/home/publish",
  ]);
  expect(state.data.pages[0].aliases).toEqual(["/welcome"]);
});

test("review decisions target the selected submitted snapshot, require change feedback, and retain feedback on conflicts", async ({
  page,
}) => {
  const data = bootstrap("reviewer");
  data.pages[0].components[0].fields.title = "A newer draft that is not submitted";
  data.pages[0].revision = 13;
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  await expect(page.getByRole("region", { name: "Submitted preview" })).toContainText(
    "A home for your next idea.",
  );
  await expect(page.getByRole("region", { name: "Submitted preview" })).not.toContainText(
    "A newer draft",
  );
  await capture(page, "blue-approvals");
  const requestChanges = page.getByRole("button", { name: "Request changes", exact: true });
  // The server refuses any decision once the draft has changed.
  await expect(page.getByText("The draft changed after it was submitted")).toBeVisible();
  await expect(requestChanges).toHaveCount(0);
  const queue = page.getByRole("navigation", { name: "Submissions" });
  await queue.getByRole("button", { name: /Team/ }).click();
  await expect(page.getByRole("region", { name: "Submitted preview" })).toContainText(
    "Meet the team",
  );
  await expect(requestChanges).toBeDisabled();
  const feedback = page.getByRole("textbox", { name: /Feedback/ });
  await feedback.fill("   ");
  await expect(requestChanges).toBeDisabled();
  expect(state.writes).toEqual([]);
  state.failures.review = true;
  await feedback.fill("Please describe each role.");
  await page.getByRole("button", { name: "Approve and publish", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("Submission changed");
  await expect(feedback).toHaveValue("Please describe each role.");
  expect(state.writes[0]).toEqual({
    url: "/api/admin/reviews/team",
    body: {
      revision: 4,
      submission_id: "submission-team",
      approve: true,
      feedback: "Please describe each role.",
    },
  });
  state.failures.review = false;
  await page.getByRole("button", { name: "Request changes", exact: true }).click();
  await expect(queue.getByRole("button", { name: /Team/ })).toHaveCount(0);
  await page.getByRole("button", { name: /Changes requested \(1\)/ }).click();
  await expect(page.getByRole("complementary", { name: "Review decision" })).toContainText(
    "Please describe each role.",
  );
  await expect(page.getByRole("button", { name: "Approve and publish", exact: true })).toHaveCount(
    0,
  );
});

test("approval publishes with empty optional feedback and moves out of the pending queue", async ({
  page,
}) => {
  const data = bootstrap("reviewer");
  data.pages[0].published_revision = null;
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const changes = page.getByRole("region", { name: "Changes" });
  await expect(changes).toHaveText("All of it is new. Readers see nothing of it today.");
  data.pages[0].published_revision = 12;
  // A second click in the same place must not publish the next page, which nobody has read.
  await page
    .getByRole("button", { name: "Approve and publish", exact: true })
    .click({ clickCount: 2, delay: 50 });
  await expect(page.getByRole("button", { name: "Next: Team" })).toBeVisible();
  await expect(
    page.getByRole("navigation", { name: "Submissions" }).getByRole("button", { name: /Home/ }),
  ).toHaveCount(0);
  expect(state.writes[0].body).toEqual({
    revision: 12,
    submission_id: "submission-home",
    approve: true,
    feedback: "",
  });
  expect(state.writes).toHaveLength(1);
  await page.getByRole("button", { name: /Approved \(1\)/ }).click();
  await expect(page.getByText("Approved and published", { exact: true })).toBeVisible();
  await expect(changes).toHaveText("Nothing of it was live before. Now it is.");
});

test("a reviewer reads submissions on the app's own pages and decides from the keyboard", async ({
  page,
}) => {
  const state = await openWorkspace(page, { ...bootstrap("reviewer"), app_preview: true });
  await page.route("**/api/admin/reviews/*/preview", (route) => {
    const id = route.request().url().split("/").at(-2);
    const { submission_id } = route.request().postDataJSON();
    return route.fulfill({
      json: {
        token: submission_id,
        expires_at: 1_900_000_000,
        url: `https://app.example/api/preview?token=${submission_id}&page=${id}`,
      },
    });
  });
  await page.route("**/api/admin/pages/home/preview?live=true", (route) =>
    route.fulfill({
      json: { token: "live", expires_at: 1, url: "https://app.example/api/preview?token=live" },
    }),
  );
  await page.route("https://app.example/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.startsWith("/kit/"))
      return route.fulfill({ path: `..${url.pathname}`, contentType: "text/javascript" });
    const review = state.data.reviews.find(
      (r) => r.submission_id === url.searchParams.get("token"),
    );
    const shown = review?.content.page.components ?? [
      { id: "old-text", fields: { title: "Closed in May" } },
    ];
    const components = shown.map(
      ({ id, fields }) =>
        `<section data-baddie-component="${id}"><h2><a href="/away" data-baddie-field="title">${fields.title}</a></h2></section>`,
    );
    return route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><title>App</title>${components.join("")}
        <button onclick="this.textContent = 'Opened'">Menu</button>
        <script type="module">
          import { startBridge } from "/kit/bridge.js";
          startBridge({ cmsOrigin: "http://127.0.0.1:5173/admin" });
        </script>`,
    });
  });
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const heading = page
    .getByRole("complementary", { name: "Review decision" })
    .getByRole("heading", { level: 2 });
  const home = page.frameLocator('iframe[title="Home as submitted"]');
  const team = page.frameLocator('iframe[title="Team as submitted"]');

  // The page only reads: links stay, text is not edited, and the site's own buttons work.
  await home.getByRole("link", { name: "A home for your next idea." }).click();
  await expect(home.locator("[contenteditable]")).toHaveCount(0);
  await home.getByRole("button", { name: "Menu" }).click();
  await expect(home.getByRole("button", { name: "Opened" })).toBeVisible();

  // The changes since the live version, in words and marked on the page.
  const changes = page.getByRole("region", { name: "Changes" });
  await expect(changes.getByRole("listitem")).toHaveText([
    "Page fieldsChangedPage titleWelcomeHome",
    /^HeroChanged.*A home for your firstnext idea\.$/,
    /^TextRemoved.*Closed in May$/,
  ]);
  await expect(changes.locator("del").nth(1)).toHaveText("first");
  await expect(changes.locator("ins").nth(1)).toHaveText("next");
  await expect(home.locator("[data-baddie-changed]")).toHaveCount(1);
  // The live page shows what the submission removes.
  await page.keyboard.press("p");
  const live = page.frameLocator('iframe[title="What readers see now"]');
  await expect(live.locator("[data-baddie-shown]")).toContainText("Closed in May");
  await page.keyboard.press("l");
  await expect(home.getByRole("button", { name: "Opened" })).toBeVisible();

  // Keys work from inside the page too.
  await page.keyboard.press("j");
  await expect(changes).toContainText("All of it is new.");
  await expect(heading).toHaveText("Team");
  await expect(team.getByRole("link", { name: "Meet the team" })).toBeVisible();
  await page.keyboard.press("k");
  await expect(heading).toHaveText("Home");
  await page.keyboard.press("f");
  await expect(page.getByRole("region", { name: "Submitted preview" })).toContainText("Title");
  await page.keyboard.press("f");

  // Letters typed as feedback are only text.
  await page.keyboard.press("r");
  await page.keyboard.type("Jeg fik en fejl");
  await expect(heading).toHaveText("Home");
  await page.keyboard.press("Escape");

  // Approving says what happened and stays there until the reviewer opens the next one.
  const panel = page.getByRole("complementary", { name: "Review decision" });
  await page.keyboard.press("a");
  await page.keyboard.press("Enter");
  await expect(panel.getByRole("status")).toHaveText("Published “Home”.");
  await expect(heading).toHaveText("Home");
  await expect(panel.getByRole("button", { name: "Next: Team" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(heading).toHaveText("Team");
  await expect(heading).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.press("r");
  await page.keyboard.type("Name the roles");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(panel.getByRole("status")).toHaveText("Asked for changes to “Team”.");
  await expect(panel.getByText("Nothing else is waiting")).toBeFocused();
  const decisions = state.writes.filter((w) => !w.url.endsWith("/preview"));
  expect(decisions.map(({ url, body }) => [url, body.approve, body.feedback])).toEqual([
    ["/api/admin/reviews/home", true, "Jeg fik en fejl"],
    ["/api/admin/reviews/team", false, "Name the roles"],
  ]);
});

test("nobody can decide about a submission before it is on screen", async ({ page }) => {
  await openWorkspace(page, bootstrap("reviewer"));
  let answer = () => {};
  const asked = new Promise<void>((resolve) => (answer = resolve));
  let broken = true;
  await page.route("**/api/admin/reviews/home", async (route) => {
    if (route.request().method() !== "GET") return route.fallback();
    if (broken) return route.fulfill({ status: 400, json: { error: "No connection" } });
    await asked;
    return route.fallback();
  });
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const approve = page.getByRole("button", { name: "Approve and publish" });
  await expect(page.getByRole("heading", { name: "Home", exact: true })).toBeVisible();
  await expect(page.getByText("Could not open this submission: No connection")).toBeVisible();
  await expect(approve).toHaveCount(0);
  broken = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByText("Opening submission…")).toBeVisible();
  await expect(approve).toHaveCount(0);
  answer();
  await expect(approve).toBeVisible();
});

test("a site with a kit from before reviews still scrolls to a change, and says what is missing", async ({
  page,
}) => {
  await openWorkspace(page, { ...bootstrap("reviewer"), app_preview: true });
  const url = "https://app.example/api/preview?token=old";
  await page.route("**/api/admin/reviews/*/preview", (route) =>
    route.fulfill({ json: { token: "old", expires_at: 1_900_000_000, url } }),
  );
  await page.route("https://app.example/**", (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><p></p><script>
        addEventListener("message", ({ data }) => {
          if (data.type === "select") document.querySelector("p").textContent = data.component;
        });
        parent.postMessage({ source: "baddiecore", type: "ready", items: [] }, "*");
      </script>`,
    }),
  );
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  await expect(page.getByText("the site runs an older Baddiecore kit").first()).toBeVisible();
  await page.keyboard.press("n");
  await page.keyboard.press("n");
  await expect(page.frameLocator('iframe[title="Home as submitted"]').locator("p")).toHaveText(
    "intro",
  );
});

test("news of reviews arrives while an editor writes, and loses nothing that is unsaved", async ({
  page,
}) => {
  const data = bootstrap("editor");
  data.reviews[0].submitted_by = "test-user";
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("textbox", { name: "Title *", exact: true }).fill("Half a senten");
  const news = page.getByRole("status", { name: "News about reviews" });
  await expect(news).toBeEmpty();

  // A load that fails in the background leaves the work alone, and is tried again.
  Object.assign(data.reviews[0], { status: "changes_requested", reviewed_by: "carla" });
  data.reviews[0].feedback = "Shorter, please";
  state.activity.page_history++;
  state.failures.overview = true;
  await lookAgain(page);
  await expect(page.getByRole("textbox", { name: "Title *", exact: true })).toHaveValue(
    "Half a senten",
  );
  state.failures.overview = false;
  await expect(async () => {
    await lookAgain(page);
    await expect(news).toContainText("carla asked for changes to “Home”.", { timeout: 500 });
  }).toPass();
  await expect(page).toHaveTitle("(1) Home · Baddiecore");
  await expect(page.getByText("Shorter, please")).toBeVisible();
  const title = page.getByRole("textbox", { name: "Title *", exact: true });
  await expect(title).toHaveValue("Half a senten");
  await title.press("End");
  await title.pressSequentially("ce");
  await expect(title).toHaveValue("Half a sentence");

  // Opening it asks before it drops the edits, and stays when the answer is no.
  page.once("dialog", (dialog) => dialog.dismiss());
  await news.getByRole("button", { name: "Open" }).click();
  await expect(title).toHaveValue("Half a sentence");
  await news.getByRole("button", { name: "Dismiss" }).click();
  await expect(news).toBeEmpty();
  await expect(page).toHaveTitle("Home · Baddiecore");
});

const anna = { id: "anna", name: "Anna" };
const me = { id: "test-user", name: "Test" };

test("an editor sees who else has the page open, in the editor and in the page tree", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  state.activity.open = [{ kind: "page", id: "home", by: anna }];
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const main = page.locator("#canvas");
  await expect(main.getByText("Anna has this open")).toBeVisible();
  const tree = page.getByRole("region", { name: "Site" });
  await expect(tree.getByRole("img", { name: "Anna has this open" })).toHaveText("A");

  state.activity.open.push({ kind: "page", id: "home", by: { id: "jonas", name: "Jonas" } });
  await lookAgain(page);
  await expect(main.getByText("Anna and Jonas have this open")).toBeVisible();
  await expect(tree.getByRole("img", { name: "Anna and Jonas have this open" })).toHaveText("2");

  // Another tab of the same member is said in the editor, and is nobody else in the tree.
  state.activity.open = [{ kind: "page", id: "home", by: me }];
  await lookAgain(page);
  await expect(main.getByText("You have this open in another tab")).toBeVisible();
  await expect(tree.getByRole("img", { name: /this open/ })).toHaveCount(0);

  await page.getByRole("button", { name: /^All pages/ }).click();
  await expect.poll(() => state.shown).toEqual(["nothing", "home", "nothing"]);
});

test("a newer version that someone saved stops saving here, and opens on request", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const title = page.getByRole("textbox", { name: "Title *", exact: true });
  await expect(title).toBeVisible();
  const saved = (revision: number, text: string) => {
    const home = state.data.pages.find((p) => p.id === "home")!;
    home.revision = revision;
    home.components[0].fields.title = text;
    state.activity.draft = { revision, edited_at: 1_800_000_000, edited_by: anna };
  };
  const buttons = ["Save draft", "Submit for review", "Publish"].map((name) =>
    page.getByRole("button", { name, exact: true }),
  );
  const load = page.getByRole("button", { name: "Load Anna’s version" });

  saved(13, "From Anna");
  await lookAgain(page);
  await expect(page.getByText(/^Anna saved a newer version, /)).toBeVisible();
  await expect(page.getByText("You have not changed anything.")).toBeVisible();
  for (const button of buttons) await expect(button).toBeDisabled();
  await load.click();
  await expect(title).toHaveValue("From Anna");
  await expect(load).toHaveCount(0);
  for (const button of buttons) await expect(button).toBeEnabled();

  // With text of one's own, it asks before that is gone.
  await title.fill("My own text");
  saved(14, "Anna again");
  await lookAgain(page);
  await expect(page.getByText(/^Yours can no longer be saved\./)).toBeVisible();
  page.once("dialog", (dialog) => dialog.dismiss());
  await load.click();
  await expect(title).toHaveValue("My own text");
  page.once("dialog", (dialog) => dialog.accept());
  await load.click();
  await expect(title).toHaveValue("Anna again");
  expect(state.writes).toEqual([]);
});

test("one's own save is never announced as someone else's, also when the news comes first", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("textbox", { name: "Title *", exact: true }).fill("Mine");
  let answer!: () => void;
  const held = new Promise<void>((resolve) => (answer = resolve));
  await page.route("**/api/admin/pages/home", async (route) => {
    if (route.request().method() === "PUT") await held;
    await route.fallback();
  });
  await page.getByRole("button", { name: "Save draft" }).click();
  state.activity.draft = { revision: 13, edited_at: 1_800_000_000, edited_by: me };
  await lookAgain(page);
  const news = page.getByText(/saved a newer version/);
  await expect(page.getByRole("button", { name: "Saving…" })).toBeVisible();
  await expect(news).toHaveCount(0);
  answer();
  await expect(page.getByText("Saved draft · Revision 13")).toBeVisible();
  await expect(news).toHaveCount(0);
});

test("the submission that a reviewer reads stays while others submit and decide", async ({
  page,
}) => {
  const data = bootstrap("reviewer");
  const [home, team] = data.reviews;
  data.reviews = [team];
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const panel = page.getByRole("complementary", { name: "Review decision" });
  const heading = panel.getByRole("heading", { level: 2 });
  await expect(heading).toHaveText("Team");
  const news = page.getByRole("status", { name: "News about reviews" });

  // One that sorts before it.
  data.reviews = [home, team];
  state.activity.page_history++;
  await lookAgain(page);
  await expect(news).toContainText("Editor 1 submitted “Home” for review.");
  await expect(page.getByRole("navigation", { name: "Submissions" })).toContainText("Home");
  await expect(heading).toHaveText("Team");

  // A newer version of the open one waits until the reviewer opens it.
  const newer = structuredClone(team);
  newer.submission_id = "submission-team-2";
  newer.content.page.title = "Our team";
  data.reviews = [home, newer];
  state.activity.page_history++;
  await lookAgain(page);
  await expect(panel).toContainText("Editor 1 submitted a newer version of this.");
  await expect(heading).toHaveText("Team");
  await expect(panel.getByRole("button", { name: "Approve and publish" })).toHaveCount(0);
  await panel.getByRole("button", { name: "Open the newer version" }).click();
  await expect(heading).toHaveText("Our team");
  await expect(panel.getByRole("button", { name: "Approve and publish" })).toBeVisible();

  // Another reviewer was faster.
  Object.assign(newer, { status: "approved", reviewed_by: "bo" });
  state.activity.page_history++;
  await lookAgain(page);
  await expect(panel).toContainText("Reviewed by bo");
  await expect(panel.getByRole("button", { name: "Approve and publish" })).toHaveCount(0);

  // A notice opens the submission it is about, and is gone with it.
  await news.getByRole("button", { name: "Review" }).first().click();
  await expect(heading).toHaveText("Home");
  await expect(news).toBeEmpty();

  // Coming to Reviews another way shows the submissions too, so no notice covers them.
  await page.getByRole("button", { name: /All pages/ }).click();
  data.reviews = [{ ...home, submission_id: "submission-home-2" }, newer];
  state.activity.page_history++;
  await lookAgain(page);
  await expect(news).toContainText("Editor 1 submitted “Home” for review.");
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  await expect(heading).toHaveText("Home");
  await expect(news).toBeEmpty();
});

test("templates preview each region's own allowlist and limits, then remain open for updates after creation", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Templates", exact: true }).click();
  await page.getByRole("textbox", { name: "Name", exact: true }).fill("Campaign page");
  await page
    .getByRole("textbox", { name: "Description", exact: true })
    .fill("Main content and a supporting callout.");
  await page.getByRole("spinbutton", { name: "Maximum components", exact: true }).fill("8");
  await page.getByRole("checkbox", { name: "Hero", exact: true }).check();
  await page.getByRole("checkbox", { name: "Cards", exact: true }).check();
  await page.getByRole("button", { name: "Add region", exact: true }).click();
  await page.getByRole("textbox", { name: "Region name", exact: true }).nth(1).fill("aside");
  await page.getByRole("spinbutton", { name: "Maximum components", exact: true }).nth(1).fill("2");
  await page.getByRole("checkbox", { name: "Callout", exact: true }).nth(1).check();
  const preview = page.getByRole("complementary", { name: "Structure preview" });
  await expect(preview.locator("section").nth(0)).toContainText("Up to 8 components");
  await expect(preview.locator("section").nth(0)).toContainText("Cards");
  await expect(preview.locator("section").nth(0)).not.toContainText("Callout");
  await expect(preview.locator("section").nth(1)).toContainText("Up to 2 components");
  await expect(preview.locator("section").nth(1)).not.toContainText("Hero");
  await capture(page, "blue-template");
  await page.getByRole("button", { name: "Save template", exact: true }).first().click();
  await expect(page.getByRole("heading", { name: "Campaign page", exact: true })).toBeVisible();
  expect(state.writes[0].body.regions).toEqual([
    { name: "main", allowed_component_types: ["hero", "cards"], max_components: 8 },
    { name: "aside", allowed_component_types: ["callout"], max_components: 2 },
  ]);
  await page.getByRole("textbox", { name: "Description", exact: true }).fill("Updated description");
  await page.getByRole("button", { name: "Save template", exact: true }).first().click();
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  expect(state.writes.map((w) => w.url)).toEqual([
    "/api/admin/templates",
    "/api/admin/templates/campaign",
  ]);
});

test("search finds text inside pages, and opens the page on that component", async ({ page }) => {
  await openWorkspace(page);
  await page.route("**/api/admin/search?*", (route) => {
    const query = new URL(route.request().url()).searchParams.get("query");
    return route.fulfill({
      json: {
        total: query === "small" ? 1 : 0,
        components:
          query === "small"
            ? [
                {
                  page_id: "team",
                  component_id: "team-copy",
                  component_type: "Text",
                  snippet: "Meet the team Small team, clear ideas.",
                },
              ]
            : [],
      },
    });
  });
  const search = page.getByRole("searchbox", { name: "Search pages and content" });
  const results = page.getByRole("region", { name: "Search results" });
  await search.fill("nothing here");
  await expect(results.getByRole("status")).toHaveText(/^No results/);
  await search.fill("small");
  await expect(results.getByRole("status")).toHaveText("1 result");
  await results.getByRole("button", { name: /Text · Team/ }).click();
  await expect(page.getByText("Meet the team").first()).toBeVisible();
});

test("a large folder draws its first pages, more on request, and always the open page", async ({
  page,
}) => {
  const data = bootstrap();
  const team = data.pages[1];
  for (let i = 0; i < 230; i++) {
    const number = String(i).padStart(3, "0");
    data.pages.push({
      ...team,
      id: `n${number}`,
      title: `News ${number}`,
      slug: `/news/n${number}`,
    });
  }
  await openWorkspace(page, data);
  await page.getByRole("button", { name: /^All pages/ }).click();
  const table = page.getByRole("list", { name: "Page tree" });
  const news = table.getByRole("button", { name: /^News / });
  await expect(news).toHaveCount(100);
  const more = table.getByRole("button", { name: /more pages in \/news$/ });
  await expect(more).toHaveText("Show 100 more of 130");
  await more.click();
  await expect(news).toHaveCount(200);
  await expect(more).toHaveText("Show 30 more of 30");
  await more.click();
  await expect(news).toHaveCount(230);
  await expect(more).toHaveCount(0);

  await news.last().click();
  const sidebar = page.getByRole("navigation", { name: "Content navigation" });
  await expect(sidebar.getByRole("button", { name: /^News / })).toHaveCount(101);
  await expect(sidebar.getByRole("button", { name: "News 229" })).toHaveAttribute(
    "aria-current",
    "page",
  );

  // The menu of parents has the page that was asked for, and a search reaches the rest.
  await page.getByRole("button", { name: /^All pages/ }).click();
  await table
    .getByRole("listitem")
    .filter({ hasText: "/about/team" })
    .last()
    .getByRole("button", { name: "+ Child" })
    .click();
  // By role, since the picker "Choose the parent page" stays in the page for a moment after it closes.
  const parent = page
    .getByRole("dialog", { name: "New page" })
    .getByRole("combobox", { name: "Parent" });
  await expect(parent).toHaveValue("/about/team");
  await expect(parent.getByRole("option", { name: /News \d/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Another page" }).click();
  await page.getByRole("combobox", { name: "Search titles and paths" }).fill("n229");
  await page.keyboard.press("Enter");
  await expect(parent).toHaveValue("/news/n229");
  await expect(page.getByText("/news/n229/", { exact: true })).toBeVisible();
});

test("a page is duplicated with the pages below it, to a free path", async ({ page }) => {
  const data = bootstrap();
  const team = data.pages[1];
  data.pages.push(
    { ...team, id: "about", title: "About", slug: "/about" },
    { ...team, id: "about-copy", title: "About copy", slug: "/about-copy" },
  );
  const { writes } = await openWorkspace(page, data);
  await page.route("**/api/admin/pages/about/duplicate", (route) => {
    if (route.request().postDataJSON().slug === "/taken")
      return route.fulfill({
        status: 409,
        json: { error: "a page or alias already uses this path" },
      });
    writes.push({ url: "duplicate", body: route.request().postDataJSON() });
    const copy = { ...team, id: "copy", title: "About us", slug: "/about-copy-2" };
    data.pages.push(copy);
    return route.fulfill({ status: 201, json: copy });
  });
  await page.getByRole("button", { name: /^All pages/ }).click();
  await page.getByRole("button", { name: "Duplicate /about", exact: true }).press("Enter");
  const dialog = page.getByRole("dialog", { name: "Duplicate About" });
  await expect(dialog.getByLabel("Title")).toBeFocused();
  await expect(dialog.getByLabel("Title")).toHaveValue("About copy");
  await expect(dialog.getByText("/about-copy-2", { exact: true })).toBeVisible();
  await expect(dialog.getByLabel("Template")).toHaveCount(0);
  // Closing it leaves nothing behind for the next page.
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "New page", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "New page" }).getByLabel("Title")).toHaveValue("");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Duplicate /about", exact: true }).press("Enter");
  await expect(dialog.getByLabel("Title")).toHaveValue("About copy");
  await dialog.getByLabel("URL segment").fill("taken");
  await dialog.getByLabel("Also duplicate the page below it").check();
  await dialog.getByRole("button", { name: "Duplicate" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("a page or alias already uses this path");
  await dialog.getByLabel("URL segment").fill("about-copy-2");
  await dialog.getByLabel("Title").fill("About us");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Page title")).toHaveValue("About us");
  expect(writes.filter((w) => w.url === "duplicate").map((w) => w.body)).toEqual([
    { title: "About us", slug: "/about-copy-2", descendants: true },
  ]);
});

test("filtered pages are selected and published together with the keyboard", async ({ page }) => {
  const data = bootstrap();
  const team = data.pages[1];
  const day = (text: string) => new Date(`${text}T12:00`).getTime() / 1000;
  for (const [id, by, at, published] of [
    ["a", "ann", "2026-03-01", 3],
    ["b", "ann", "2026-03-02", 4],
    ["c", "bo", "2026-03-02", null],
    ["d", "ann", "2026-03-03", null],
    ["e", "ann", "2026-03-04", null],
  ] as const) {
    const slug = `/news/${id}`;
    data.pages.push({ ...team, id, slug, title: `News ${id}`, published_revision: published });
    data.edits.push({ page_id: id, edited_at: day(at), edited_by: by });
  }
  await openWorkspace(page, data);
  const sent: unknown[] = [];
  await page.route("**/api/admin/batch", (route) => {
    sent.push(route.request().postDataJSON());
    if (sent.length === 1)
      return route.fulfill({
        status: 409,
        json: { error: "/news/d: someone saved a newer version" },
      });
    return route.fulfill({ json: ["a", "d"] });
  });
  await page.getByRole("button", { name: /^All pages/ }).click();
  const rows = page.getByRole("checkbox", { name: /^Select \/news\// });
  await rows.last().check();
  await page.getByLabel("Section").selectOption("/news");
  await page.getByLabel("Last edited by").selectOption("ann");
  await page.getByLabel("Edited until").fill("2026-03-03");
  await expect(rows).toHaveCount(3);
  await expect(page.getByText("3 of 7 pages")).toBeVisible();

  // The page ticked before is hidden now, so it is not among them.
  await rows.first().focus();
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await expect(page.getByText("3 selected")).toBeVisible();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Publish 2 pages?" });
  await expect(dialog.getByRole("listitem")).toHaveText(["News a /news/a", "News d /news/d"]);
  await expect(dialog).toContainText("Leaves out 1 page: already published");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog).toBeHidden();
  expect(sent).toEqual([]);

  await page.keyboard.press("Enter");
  // Opening it again at once keeps its content, although the browser reports the closing later.
  await dialog.getByRole("button", { name: "Cancel" }).evaluate((cancel: HTMLElement) => {
    cancel.click();
    document.querySelector<HTMLElement>("[data-batch=publish]")!.click();
  });
  await dialog.getByRole("button", { name: "Publish 2 pages" }).press("Enter");
  await expect(dialog.getByRole("alert")).toContainText("/news/d: someone saved a newer version");
  await dialog.getByRole("button", { name: "Publish 2 pages" }).press("Enter");
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("status").getByText("Published 2 pages.")).toBeVisible();
  const pages = ["a", "d"].map((id) => ({ id, revision: team.revision }));
  expect(sent).toEqual([
    { action: "publish", pages },
    { action: "publish", pages },
  ]);

  await page.reload();
  await expect(page.getByText("3 of 7 pages")).toBeVisible();
  await expect(page.getByLabel("Section")).toHaveValue("/news");
  await expect(page.getByLabel("Last edited by")).toHaveValue("ann");
  await page.getByRole("button", { name: "Clear filters" }).click();
  await page.reload();
  await expect(page.getByRole("checkbox", { name: /^Select \/news\// })).toHaveCount(5);
});

test("thousands of pages publish in steps that can be stopped or tried again", async ({ page }) => {
  const data = bootstrap();
  const team = data.pages[1];
  for (let n = 0; n < 650; n++) {
    const slug = `/news/${String(n).padStart(3, "0")}`;
    data.pages.push({ ...team, id: `n${n}`, slug, title: `News ${n}`, published_revision: null });
  }
  await openWorkspace(page, data);
  const sizes: number[] = [];
  const answers: ((ok: boolean) => void)[] = [];
  await page.route("**/api/admin/batch", async (route) => {
    const ids = route
      .request()
      .postDataJSON()
      .pages.map((p: { id: string }) => p.id);
    sizes.push(ids.length);
    const ok = await new Promise<boolean>((resolve) => answers.push(resolve));
    if (!ok) return route.fulfill({ status: 503, json: { error: "try again shortly" } });
    for (const p of data.pages) if (ids.includes(p.id)) p.published_revision = p.revision;
    return route.fulfill({ json: ids });
  });
  const answer = async (request: number, ok = true) => {
    await expect.poll(() => answers.length).toBe(request);
    answers[request - 1](ok);
  };
  await page.getByRole("button", { name: /^All pages/ }).click();
  await page.getByLabel("Section").selectOption("/news");
  await page.getByRole("checkbox", { name: "Select all 650 pages" }).check();

  await page.getByRole("button", { name: "Move…" }).click();
  const dialog = page.getByRole("dialog");
  // Pages cannot go below themselves, so the search leaves them out.
  await dialog.getByRole("button", { name: "Another page" }).click();
  const search = page.getByRole("combobox", { name: "Search titles and paths" });
  await search.fill("/news");
  await expect(page.getByText("0 found")).toBeVisible();
  await search.fill("/about/team");
  await search.press("Enter");
  await expect(dialog.getByRole("combobox", { name: "Parent" })).toHaveValue("/about/team");
  await expect(dialog.getByRole("alert")).toHaveText("Choose at most 200 pages at a time.");
  await expect(dialog.getByRole("button", { name: "Move 650 pages" })).toBeDisabled();
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await page.getByRole("button", { name: "Publish…", exact: true }).click();
  await expect(dialog).toContainText("And 450 more.");
  await dialog.getByRole("button", { name: "Publish 650 pages" }).click();
  await answer(1);
  await answer(2, false);
  await expect(dialog.getByRole("alert")).toContainText("try again shortly");
  await expect(dialog).toContainText("Published 200 of 650 pages.");
  await expect(dialog).toContainText("The other pages were not changed.");
  await dialog.getByRole("button", { name: "Publish 450 pages" }).click();
  await expect.poll(() => answers.length).toBe(3);
  await dialog.getByRole("button", { name: "Stop" }).click();
  await answer(3);
  await expect(dialog).toBeHidden();
  await expect(
    page.getByText("Published 400 pages, and stopped before the other 250."),
  ).toBeVisible();

  await page.getByLabel("Status").selectOption("never");
  await page.getByRole("checkbox", { name: "Select all 250 pages" }).check();
  await page.getByRole("button", { name: "Publish…", exact: true }).click();
  await dialog.getByRole("button", { name: "Publish 250 pages" }).click();
  await answer(4);
  await answer(5);
  await expect(page.getByText("Published 250 pages.")).toBeVisible();
  expect(sizes).toEqual([200, 200, 200, 200, 50]);
});

test("the 404 page is offered until there is one, and visitors see it at a missing address", async ({
  page,
}) => {
  const data = bootstrap();
  const { writes } = await openWorkspace(page, data);
  await page.route("**/api/admin/pages", (route) => {
    const body = route.request().postDataJSON();
    writes.push({ url: "create", body });
    const created = { ...data.pages[1], ...body, id: "missing" };
    data.pages.push(created);
    return route.fulfill({ status: 201, json: created });
  });
  await page.getByRole("button", { name: /^All pages/ }).click();
  await page.getByRole("button", { name: "Write your own 404 page" }).click();
  await expect(page.getByRole("dialog").getByText("Once published, visitors see")).toBeVisible();
  await page.getByRole("button", { name: "Create page" }).click();
  await expect(page.getByLabel("Page title")).toHaveValue("Page not found");
  expect(writes.find((w) => w.url === "create")!.body).toMatchObject({
    title: "Page not found",
    slug: "/404",
  });
  await page.getByRole("button", { name: /^All pages/ }).click();
  await expect(page.getByRole("button", { name: "Write your own 404 page" })).toHaveCount(0);
  await expect(page.getByText("404 page", { exact: true })).toBeVisible();

  const { content } = data.reviews[1];
  let published = true;
  await page.route("**/api/content?**", (route) => {
    const slug = new URL(route.request().url()).searchParams.get("slug");
    return slug === "/404" && published
      ? route.fulfill({ json: content })
      : route.fulfill({ status: 404, json: { error: "not found" } });
  });
  await page.goto("/no/such/page");
  await expect(page.getByText("Small team, clear ideas.")).toBeVisible();
  published = false;
  await page.reload();
  await expect(page.getByRole("heading", { name: "Page not found" })).toBeVisible();
});

test("the trash restores to a free path and never deletes on a double Enter", async ({ page }) => {
  await openWorkspace(page);
  const requests: string[] = [];
  const leftOut = ["About: alias /offer, which is now in use"];
  const deleted = { was_live: true, deleted_by: "admin", deleted_at: 1_790_000_000 };
  const trash = {
    pages: [
      { ...deleted, id: "about", title: "About", slug: "/about" },
      { ...deleted, id: "staff", title: "Staff", slug: "/about/staff", deleted_at: 1_780_000_000 },
    ],
    items: [{ ...deleted, id: "mette", name: "Mette", type_id: "gone", deleted_at: 1_770_000_000 }],
  };
  await page.route("**/api/admin/trash**", (route) => route.fulfill({ json: trash }));
  await page.route("**/api/admin/trash/**", (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const slug = url.searchParams.get("slug") ?? request.postDataJSON()?.slug;
    if (request.method() !== "GET")
      requests.push(`${request.method()} ${url.pathname.slice(16)} ${request.postData() ?? ""}`);
    if (request.method() === "DELETE") {
      trash.items = [];
      return route.fulfill({ status: 204 });
    }
    if (request.method() === "POST") {
      if (request.postDataJSON().left_out.length < 2) {
        leftOut.push("About, Hero “Hello”: the region main no longer allows it");
        return route.fulfill({ status: 409, json: { error: "confirm what cannot come back" } });
      }
      trash.pages = [];
    }
    return route.fulfill({
      json: { pages: [], taken: slug === "/about" ? ["/about"] : [], left_out: leftOut },
    });
  });
  await page.getByRole("button", { name: "Trash", exact: true }).click();
  const list = page.getByRole("list", { name: "Trash", exact: true });
  await expect(list.getByRole("listitem")).toHaveCount(3);

  await page.getByRole("button", { name: "Delete Mette permanently" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: "Delete Mette permanently?" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(requests).toEqual([]);

  await page.getByRole("button", { name: "Restore About" }).click();
  const dialog = page.getByRole("dialog", { name: "Restore About" });
  await expect(dialog.getByRole("alert")).toHaveText(
    "Another page now uses /about. Choose another path.",
  );
  await expect(dialog.getByRole("listitem")).toHaveText("About: alias /offer, which is now in use");
  await dialog.getByLabel("Also restore the deleted page below it").check();
  await dialog.getByLabel("Path").fill("/about-us");
  await page.keyboard.press("Enter");
  // The template changed meanwhile, so the dialog names what else would be lost first.
  await expect(dialog.getByText("confirm what cannot come back")).toBeVisible();
  await expect(dialog.getByRole("listitem")).toHaveText([/alias/, /Hero “Hello”/]);
  await dialog.getByRole("button", { name: "Restore" }).click();
  await expect(
    page.getByRole("status").filter({ hasText: "Restored About as an unpublished draft." }),
  ).toBeVisible();
  await expect(list.getByRole("listitem")).toHaveCount(1);

  await page.getByRole("button", { name: "Empty trash" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete permanently" }).click();
  await expect(page.getByText("The trash is empty.")).toBeVisible();
  const sent = { slug: "/about-us", descendants: true };
  expect(requests).toEqual([
    `POST /pages/about/restore ${JSON.stringify({ ...sent, left_out: leftOut.slice(0, 1) })}`,
    `POST /pages/about/restore ${JSON.stringify({ ...sent, left_out: leftOut })}`,
    "DELETE /items/mette ",
  ]);
});

test("the page tree is one Tab stop with arrow keys, and opens the sections that are used", async ({
  page,
}) => {
  const data = bootstrap();
  data.pages.push(
    ...["news", "culture"].flatMap((section) =>
      Array.from({ length: 60 }, (_, n) => ({
        ...data.pages[1],
        id: `${section}${n}`,
        title: `${section} ${n}`,
        slug: `/${section}/n${String(n).padStart(2, "0")}`,
      })),
    ),
  );
  await openWorkspace(page, data);
  // All pages has a tree of its own and hides this one.
  await page.getByRole("button", { name: "Work queue" }).click();
  const tree = page.getByRole("region", { name: "Site" });
  await expect(tree).toBeVisible();
  // A large site starts with its sections closed.
  await expect(tree.getByRole("button", { name: /^(news|culture) \d/ })).toHaveCount(0);
  await expect(tree.locator("button[tabindex='0']")).toHaveCount(1);
  await tree.getByRole("button", { name: "Home", exact: true }).focus();
  const press = async (...keys: string[]) => {
    for (const key of keys) await page.keyboard.press(key);
  };
  const news = tree.getByRole("button", { name: "news/", exact: true });
  await press("End");
  await expect(news).toBeFocused();
  await press("ArrowRight", "ArrowRight", "ArrowDown");
  await expect(tree.getByRole("button", { name: "news 1", exact: true })).toBeFocused();
  await expect(tree.locator("button[tabindex='0']")).toHaveCount(1);
  // One key press leaves the whole tree, and one comes back to the same row.
  await press("Tab");
  expect(await tree.evaluate((element) => element.contains(document.activeElement))).toBe(false);
  await press("Shift+Tab");
  await expect(tree.getByRole("button", { name: "news 1", exact: true })).toBeFocused();
  await press("ArrowLeft");
  await expect(news).toBeFocused();
  await press("ArrowLeft");
  await expect(news).toHaveAttribute("aria-expanded", "false");

  const skip = page.getByRole("link", { name: "Skip to content" });
  await skip.focus();
  await expect(skip).toBeInViewport();
  await press("Enter", "Tab");
  expect(await page.evaluate(() => document.activeElement?.closest("#canvas") !== null)).toBe(true);

  // Opening a page opens its section, also after a reload, and leaves the others closed.
  await page.getByRole("searchbox", { name: "Search pages and content" }).fill("culture 7");
  await page.getByRole("button", { name: /^Page culture 7/ }).click();
  await page.getByRole("searchbox", { name: "Search pages and content" }).fill("");
  await expect(tree.getByRole("button", { name: "culture 7", exact: true })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await page.reload();
  await expect(tree.getByRole("button", { name: "culture 7", exact: true })).toBeVisible();
  // Far down in a long section, both the open page and the row of its section are in view.
  await page.getByRole("searchbox", { name: "Search pages and content" }).fill("culture 55");
  await page.getByRole("button", { name: /^Page culture 55/ }).click();
  await page.getByRole("searchbox", { name: "Search pages and content" }).fill("");
  await expect(tree.getByRole("button", { name: "culture 55", exact: true })).toBeInViewport();
  await expect(tree.getByRole("button", { name: "culture/", exact: true })).toBeInViewport();
  await expect(tree.getByRole("button", { name: /^news \d/ })).toHaveCount(0);
});

test("pages and screens have addresses, and Back keeps unsaved changes when asked", async ({
  page,
}) => {
  await openWorkspace(page);
  await expect(page).toHaveURL(/\/admin\/pages$/);
  await page.getByRole("button", { name: /^Team/ }).first().click();
  await expect(page).toHaveURL(/\/admin\/pages\/team$/);
  await expect(page).toHaveTitle("Team · Baddiecore");
  await page.reload();
  const title = page.getByLabel("Page title");
  await expect(title).toHaveValue("Team");
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page).toHaveTitle("Home · Baddiecore");
  await page.goBack();
  await expect(title).toHaveValue("Team");

  // Keeping the changes leaves the page, its address and the way forward as they were.
  await title.fill("Our team");
  let answer = false;
  page.on("dialog", (dialog) => (answer ? dialog.accept() : dialog.dismiss()));
  await page.goBack();
  await expect(page).toHaveURL(/\/admin\/pages\/team$/);
  await expect(title).toHaveValue("Our team");
  await page.goForward();
  await expect(page).toHaveURL(/\/admin\/pages\/team$/);
  await expect(title).toHaveValue("Our team");
  answer = true;
  await page.goForward();
  await expect(page).toHaveURL(/\/admin\/pages\/home$/);
  await expect(title).toHaveValue("Home");
  await page.goBack();
  await expect(title).toHaveValue("Team");
  await page.goBack();
  await expect(page.getByRole("heading", { name: "Pages", exact: true })).toBeVisible();
});

test("a link to something without access says the same as one to nothing", async ({ page }) => {
  const data = bootstrap("editor");
  await openWorkspace(page, data);
  const texts: string[] = [];
  // An editor's workspace leaves out other sections, so the first two are the same to the admin.
  for (const path of ["pages/secret", "items/secret", "templates/landing", "organization"]) {
    await page.goto(`/admin/${path}`);
    await expect(page.getByRole("heading", { name: "Nothing to open here" })).toBeVisible();
    await expect(page).toHaveTitle("Not found · Baddiecore");
    texts.push(await page.locator("#canvas").innerText());
  }
  expect(new Set(texts).size).toBe(1);
  expect(texts[0]).not.toContain("secret");
  await page.getByRole("button", { name: "Go to Work queue" }).click();
  await expect(page).toHaveURL(/\/admin$/);
});

test("a page that cannot be opened can be tried again", async ({ page }) => {
  await openWorkspace(page);
  let fail = true;
  await page.route("**/api/admin/pages/team", (route) =>
    fail ? route.fulfill({ status: 503, json: { error: "database is busy" } }) : route.fallback(),
  );
  await page.getByRole("button", { name: /^All pages/ }).click();
  await page.getByRole("button", { name: /^Team/ }).first().click();
  await expect(page.getByRole("alert")).toHaveText("Could not open this page: database is busy");
  fail = false;
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByLabel("Page title")).toHaveValue("Team");
});

test("admins export page branches and install packages as drafts", async ({ page }) => {
  const state = await openWorkspace(page);
  const uploads: string[] = [];
  let bootstraps = 0;
  await page.route("**/api/admin/overview", (route) => {
    bootstraps++;
    return route.fulfill({ json: state.data });
  });
  await page.route("**/api/admin/package**", async (route) => {
    const req = route.request();
    if (req.method() === "GET") {
      expect(new URL(req.url()).searchParams.get("path")).toBe("/");
      return route.fulfill({
        body: "zip",
        headers: {
          "Content-Type": "application/zip",
          "Content-Disposition": 'attachment; filename="baddiecore-site.zip"',
        },
      });
    }
    uploads.push(req.headers()["content-type"]);
    if (uploads.length === 1)
      return route.fulfill({
        status: 409,
        json: { error: "a page or alias already uses this path" },
      });
    return route.fulfill({
      json: {
        created: ["/news", "/news/story"],
        updated: ["/about"],
        unchanged: [],
        component_types_added: 0,
        templates_added: 1,
      },
    });
  });
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Export /", exact: true }).click();
  expect((await download).suggestedFilename()).toBe("baddiecore-site.zip");

  await page.getByRole("button", { name: "Import package", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Import a content package" });
  const install = dialog.getByRole("button", { name: "Install package", exact: true });
  await expect(install).toBeDisabled();
  await dialog.getByLabel("Package (.zip)").setInputFiles({
    name: "baddiecore-news.zip",
    mimeType: "application/zip",
    buffer: Buffer.from("zip"),
  });
  await install.click();
  await expect(dialog.getByRole("alert")).toHaveText("a page or alias already uses this path");
  await install.click();
  await expect(dialog.getByRole("status")).toContainText("Created 2: /news, /news/story");
  await expect(dialog.getByRole("status")).toContainText("Updated 1: /about");
  await expect(dialog.getByRole("status")).toContainText("Added 1 templates and 0 component types");
  expect(uploads).toEqual(["application/zip", "application/zip"]);
  expect(bootstraps).toBe(1);
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await expect(dialog).toBeHidden();
});

test("deleting a template explains why it is still in use, then clears the editor", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  const deletes: string[] = [];
  await page.route("**/api/admin/templates/landing", (route) => {
    deletes.push(route.request().method());
    if (deletes.length === 1)
      return route.fulfill({
        status: 409,
        json: { error: "template landing is still used by page /" },
      });
    state.data.templates = [];
    return route.fulfill({ status: 204 });
  });
  page.on("dialog", (dialog) => void dialog.accept());
  await page.getByRole("button", { name: "Expand Templates", exact: true }).click();
  await page.getByRole("button", { name: "Landing page", exact: true }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("template landing is still used by page /");
  await expect(page.getByRole("heading", { name: "Landing page", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("heading", { name: "New template", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Delete", exact: true })).toHaveCount(0);
  expect(deletes).toEqual(["DELETE", "DELETE"]);
});

test("editors cannot export or import packages", async ({ page }) => {
  await openWorkspace(page, bootstrap("editor"));
  await expect(page.getByRole("button", { name: "Import package" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Export / })).toHaveCount(0);
});

test("editors cannot publish, decide reviews or edit schemas; submission saves the latest revision", async ({
  page,
}) => {
  const state = await openWorkspace(page, bootstrap("editor"));
  await expect(page.getByRole("region", { name: "System", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Organization", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Webhooks", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page.getByRole("button", { name: "Publish", exact: true })).toHaveCount(0);
  const title = page.getByRole("textbox", { name: "Title *", exact: true });
  await title.fill("Title");
  await page.getByRole("button", { name: "Submit for review", exact: true }).click();
  const dialog = page.getByRole("dialog");
  const placeholder = dialog.getByText("Placeholder text is still on the page");
  await expect(placeholder).toBeVisible();
  await expect(dialog.getByText("“Title” in Hero")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await title.fill("Ready for review");
  await page.getByRole("button", { name: "Submit for review", exact: true }).click();
  await expect(placeholder).toHaveCount(0);
  await dialog.getByLabel(/^Message to the reviewer/).fill("Check the new title");
  await dialog.getByRole("button", { name: "Save and submit" }).click();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  expect(state.writes[1]).toEqual({
    url: "/api/admin/pages/home/submit",
    body: { revision: 13, message: "Check the new title" },
  });
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  await expect(page.getByRole("complementary", { name: "Review decision" })).toContainText(
    "Check the new title",
  );
  await expect(page.getByRole("button", { name: "Approve and publish", exact: true })).toHaveCount(
    0,
  );
  await expect(page.getByRole("button", { name: "Request changes", exact: true })).toHaveCount(0);
  await expect(page.getByText("Waiting for a reviewer or administrator to decide.")).toBeVisible();
});

test("narrow editor keeps navigation, fields and publish confirmation usable without horizontal overflow", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openWorkspace(page);
  await page.getByRole("button", { name: "Navigation", exact: true }).click();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page.getByRole("navigation", { name: "Content navigation" })).toBeHidden();
  await expect(page.getByRole("textbox", { name: "Title *", exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await capture(page, "blue-narrow-editor");
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  const rect = await page.getByRole("dialog").boundingBox();
  expect(rect!.width).toBeLessThanOrEqual(390);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).not.toBeVisible();
});

test("the Account appearance choice overrides the device and survives a reload", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await openWorkspace(page);
  const background = () =>
    page.locator("#desk").evaluate((desk) => getComputedStyle(desk).backgroundColor);
  const dark = await background();
  await page.emulateMedia({ colorScheme: "light" });
  const light = await background();
  expect(light).not.toBe(dark);

  await page.getByRole("button", { name: "Account", exact: true }).click();
  await page.getByRole("button", { name: "Dark", exact: true }).click();
  expect(await background()).toBe(dark);
  await page.emulateMedia({ colorScheme: "dark" });
  await page.getByRole("button", { name: "Light", exact: true }).click();
  await page.reload();
  await expect(page.locator("#desk")).toBeVisible();
  expect(await background()).toBe(light);

  await page.getByRole("button", { name: "Account", exact: true }).click();
  await expect(page.getByRole("button", { name: "Light", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await page.getByRole("button", { name: "Match device" }).click();
  expect(await background()).toBe(dark);
});

test("members change their own password and admins add members with passwords", async ({
  page,
}) => {
  const { writes } = await openWorkspace(page);
  await page.getByRole("button", { name: "Account", exact: true }).click();
  await page.getByLabel("Current password").fill("wrong-password");
  await page.getByLabel("New password", { exact: true }).fill("new-password");
  await page.getByLabel("Repeat new password").fill("other-password");
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByRole("alert")).toHaveText("The new passwords do not match.");
  await page.getByLabel("Repeat new password").fill("new-password");
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByRole("alert")).toHaveText("current password is incorrect");
  await page.getByLabel("Current password").fill("old-password");
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Password changed." })).toBeVisible();
  expect(writes.at(-1)).toEqual({
    url: "/api/account/password",
    body: { current_password: "old-password", password: "new-password" },
  });

  await page.getByRole("button", { name: "Organization", exact: true }).click();
  const search = page.getByRole("searchbox", { name: "Search members" });
  await search.fill("Casey");
  await expect(page.getByText("No matching members.")).toBeVisible();
  await search.fill("ADM");
  await page.locator("summary").filter({ hasText: "Admin" }).click();
  await expect(page.getByRole("button", { name: "Remove member" })).toBeVisible();
  const add = page.locator("form").filter({ hasText: "Add member" });
  await add.getByLabel("Username").fill("casey");
  await add.getByLabel("Display name").fill("Casey");
  await add.getByLabel("Password").fill("casey-password");
  await add.getByRole("button", { name: "Save member" }).click();
  await expect.poll(() => writes.at(-1)?.url).toBe("/api/admin/members/casey/password");
  expect(writes.at(-2)?.body.members.map((m: { id: string }) => m.id)).toEqual(["admin", "casey"]);
  expect(writes.at(-1)?.body).toEqual({ password: "casey-password" });
});

test("rich text preserves legacy copy, formatting, links, icons and undo across saves and selection", async ({
  page,
}) => {
  const data = bootstrap();
  data.component_types[0].fields[2].kind = "richtext";
  data.component_types[0].fields[2].richtext = {
    icons: [{ id: "star", label: "Site star", src: "/assets/star.svg" }],
  };
  await page.route("**/assets/star.svg", (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#2563eb" d="m12 1 3 7 8 1-6 5 2 8-7-4-7 4 2-8-6-5 8-1z"/></svg>',
    }),
  );
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  const preview = page.getByRole("main");
  await expect(body).toHaveText("Build, edit and publish with a CMS you own.");
  await body.fill("A CMS you own");
  await body.pressSequentially(".");
  await expect(body).toBeFocused();
  await body.press("Control+a");
  await page.getByRole("button", { name: "Bold", exact: true }).click();
  await expect(body.locator("strong")).toHaveText("A CMS you own.");
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect(body.locator("strong")).toHaveCount(0);
  await page.getByRole("button", { name: "Redo", exact: true }).click();
  await expect(body.locator("strong")).toHaveText("A CMS you own.");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await page.getByRole("radio", { name: "External link", exact: true }).check();
  await page.getByRole("textbox", { name: "Link URL", exact: true }).fill("javascript:alert(1)");
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("Enter a full http:// or https:// URL");
  if (process.env.UI_SCREENSHOTS_DIR)
    await page
      .getByRole("group", { name: "Body formatting" })
      .locator("..")
      .screenshot({ path: `${process.env.UI_SCREENSHOTS_DIR}/richtext-link-error.png` });
  await page.getByRole("textbox", { name: "Link URL", exact: true }).fill("mette@example.com");
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(body.getByRole("link", { name: "A CMS you own." })).toHaveAttribute(
    "href",
    "mailto:mette@example.com",
  );
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await page.getByRole("radio", { name: "Site link", exact: true }).check();
  await page.getByRole("button", { name: "Type a path", exact: true }).click();
  await page.getByRole("textbox", { name: "Link URL", exact: true }).fill("/about");
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(body.getByRole("link", { name: "A CMS you own." })).toHaveAttribute(
    "href",
    "/about",
  );
  await page.getByRole("combobox", { name: "Text style" }).selectOption("3");
  await expect(body.getByRole("heading", { name: "A CMS you own.", level: 3 })).toBeVisible();
  await page.getByRole("combobox", { name: "Text style" }).selectOption("paragraph");
  await expect(body.getByRole("heading", { name: "A CMS you own.", level: 3 })).toHaveCount(0);
  await expect(body).toBeFocused();
  await body.locator("strong").click();
  await body.press("End");
  await expect
    .poll(() =>
      body.evaluate((element) => {
        const selection = window.getSelection();
        const text = element.querySelector("strong")?.firstChild;
        return (
          selection?.isCollapsed &&
          selection.anchorNode === text &&
          selection.anchorOffset === text?.textContent?.length
        );
      }),
    )
    .toBe(true);
  const iconPicker = page.getByRole("combobox", { name: "Insert site icon" });
  await iconPicker.focus();
  await iconPicker.selectOption("star");
  await expect(body).toBeFocused();
  await page.getByRole("button", { name: "Bullet list", exact: true }).click();
  await showPreview(page);
  await expect(preview.getByRole("img", { name: "Site star" })).toBeVisible();
  await expect(preview.locator("ul li")).toContainText("A CMS you own.");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  const doc = JSON.parse(state.writes[0].body.components[0].fields.body);
  expect(doc.content[0].type).toBe("bulletList");
  expect(doc.content[0].content[0].content[0].content).toContainEqual({
    type: "icon",
    attrs: { id: "star" },
  });
  await capture(page, "richtext-editor");
  await preview.getByRole("heading", { name: "Built around your content." }).click();
  await showPreview(page);
  await preview.getByRole("heading", { name: "A home for your next idea." }).click();
  await expect(body.locator("strong")).toHaveText("A CMS you own.");
  await expect(body.getByRole("img", { name: "Site star" })).toBeVisible();
  await page.reload();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(body.locator("strong")).toHaveText("A CMS you own.");
});

/** Replaces the text in `body` with pasted HTML. */
async function paste(body: Locator, html: string) {
  await body.press("ControlOrMeta+a");
  await pasteAtCursor(body, html);
}
const pasteAtCursor = (body: Locator, html: string) =>
  body.evaluate((element, html) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/html", html);
    element.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true }));
  }, html);

/** The rows of the tables in `body`, with # before the text of a header cell. */
const tableRows = (body: Locator) =>
  body
    .locator("tr")
    .evaluateAll((rows) =>
      (rows as HTMLTableRowElement[]).map((row) =>
        [...row.cells]
          .map((cell) => (cell.tagName === "TH" ? "#" : "") + cell.textContent)
          .join(" | "),
      ),
    );

test("a pasted table stays a table, and the editor reads what became simpler", async ({ page }) => {
  const data = bootstrap();
  data.component_types[0].fields[2].kind = "richtext";
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  const notice = page.getByRole("status").filter({ hasText: /table|cells/ });
  // Excel puts text in the cells, Word a paragraph.
  await paste(
    body,
    `<p>Before</p><table><caption>Meetings</caption>
    <tr><th>Week</th><th>Held</th><th>Note</th></tr>
    <tr><td>Uge 1</td><td><p><b>31</b> møder</p></td></tr><tr><td></td></tr></table><p>After</p>`,
  );
  await expect
    .poll(() => tableRows(body))
    .toEqual(["#Week | #Held | #Note", "Uge 1 | 31 møder | "]);
  await expect(body.locator("strong")).toHaveText("31");
  await expect(body.locator(":scope > p")).toHaveText(["Before", "Meetings", "After"]);
  await expect(notice).toHaveCount(0);
  // Google Docs and Word mark a header row only by its bold text.
  await paste(
    body,
    `<table><tr><td colspan="2"><p><span style="font-weight:700">Pay</span></p></td></tr>
    <tr style="background:#ffc"><td rowspan="2"><h3>2026</h3></td><td>A</td></tr><tr><td>B</td></tr></table>`,
  );
  await expect.poll(() => tableRows(body)).toEqual(["#Pay | #", "2026 | A", " | B"]);
  await expect(notice).toContainText(
    "Merged cells were split. Their text is in the first of the cells. Colors in the table were left out.",
  );
  await notice.getByRole("button", { name: "Dismiss" }).click();
  await expect(notice).toHaveCount(0);
  await paste(
    body,
    `<table><tr><td>1</td><td>2</td></tr>
    <tr><td>3</td><td><table><tr><td>x</td><td>y</td></tr></table></td></tr></table>`,
  );
  await expect.poll(() => tableRows(body)).toEqual(["1 | 2", "3 | x | y"]);
  await expect(notice).toContainText("A table inside a table became lines of text.");
  // In a table, cells go in its cells, and a table with other text becomes lines.
  await body.locator("td").last().click();
  await pasteAtCursor(body, `<table><tr><td>a</td><td>b</td></tr></table>`);
  await expect.poll(() => tableRows(body)).toEqual(["1 | 2 | ", "3 | a | b"]);
  await body.locator("td").first().click();
  // The editor hears of the click a moment later. Until then, the cells pasted above are selected.
  await expect(body.locator(".selectedCell")).toHaveCount(0);
  await pasteAtCursor(body, `<p>c</p><table><tr><td>d</td><td>e</td></tr></table>`);
  await expect(body.locator("table")).toHaveCount(1);
  await expect(body.locator("td").first()).toContainText(/c.*d \| e/);
  // A table around whole articles, as in a newsletter, leaves them as they are.
  await paste(
    body,
    `<table><tr><td><h2>News</h2><p>One</p><table><tr><td>1</td><td>2</td></tr></table></td>
    <td><ul><li>Two</li></ul></td></tr></table><p>End</p>`,
  );
  await expect(body.locator("h2")).toHaveText("News");
  await expect.poll(() => tableRows(body)).toEqual(["1 | 2"]);
  await expect(body.locator("li")).toHaveText("Two");
  // Merged cells that together would fill the memory.
  await paste(body, `<table>${"<tr><td colspan=1000 rowspan=0>a".repeat(200)}</table>`);
  await expect(body.locator(":scope > p")).toHaveCount(200);
  await expect(notice).toContainText("A table was too large");
  // Uneven rows that would, from a page that says it is an editor like this one.
  const uneven = `<tr>${"<td>a".repeat(1000)}${"<tr><td>b".repeat(299)}`;
  await paste(body, `<TABLE data-pm-slice="1 1 []">${uneven}</TABLE>`);
  await expect(body.locator(":scope > p")).toHaveCount(300);
  await expect(notice).toContainText("A table was too large");
  // A table at the start of the text gets a line above it when someone goes there.
  await paste(body, "<table><tr><td>1</td><td>2</td></tr></table>");
  await body.locator("td").first().click();
  await body.press("ArrowUp");
  await body.pressSequentially("Above");
  await expect(body.locator(":scope > p").first()).toHaveText("Above");
  await expect.poll(() => tableRows(body)).toEqual(["1 | 2"]);
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect.poll(() => state.writes.length).toBe(1);

  // A text without tables gets lines.
  data.component_types[0].fields[2].richtext = { features: ["bold"], icons: [] };
  data.pages[0].components[0].fields.body = "";
  await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await paste(body, `<table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>`);
  await expect(body.locator("p")).toHaveText(["1 | 2", "3 | 4"]);
  await expect(notice).toContainText("This text cannot hold tables");
});

test("a table is made and changed by keyboard", async ({ page }) => {
  const data = bootstrap();
  data.component_types[0].fields[2].kind = "richtext";
  data.pages[0].components[0].fields.body = "Before";
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  const tools = page.getByRole("group", { name: "Table", exact: true });
  const type = (text: string) => page.keyboard.type(text);
  const press = (key: string) => page.keyboard.press(key);
  await body.click();
  await expect(tools).toHaveCount(0);
  await press("Alt+F10");
  await expect(page.getByRole("button", { name: "Bold", exact: true })).toBeFocused();
  await page.getByRole("button", { name: "Table", exact: true }).press("Enter");
  await expect(body).toBeFocused();
  for (const text of ["A", "B", "C", "1", "2", "3", "4", "5", "6"]) {
    await type(text);
    if (text !== "6") await press("Tab");
  }
  await expect.poll(() => tableRows(body)).toEqual(["#A | #B | #C", "1 | 2 | 3", "4 | 5 | 6"]);
  await press("Tab");
  await type("7");
  await press("Shift+Tab");
  await type("six");
  await expect.poll(() => tableRows(body)).toContain("4 | 5 | six");
  await press("ControlOrMeta+Enter");
  await type("x");
  await expect
    .poll(() => tableRows(body))
    .toEqual(["#A | #B | #C", "1 | 2 | 3", "4 | 5 | six", " |  | x", "7 |  | "]);
  await press("ControlOrMeta+Shift+Backspace");
  await press("ControlOrMeta+Shift+Enter");
  await type("y");
  await expect
    .poll(() => tableRows(body))
    .toEqual(["#A | #B | #C | #", "1 | 2 | 3 | ", "4 | 5 | six | ", "7 |  |  | y"]);
  await press("Alt+F10");
  const headerRow = tools.getByRole("button", { name: "Header row" });
  await expect(headerRow).toBeFocused();
  await expect(headerRow).toHaveAttribute("aria-pressed", "true");
  await press("Tab");
  await press("Enter");
  await expect(body).toBeFocused();
  await expect.poll(() => tableRows(body)).toContain("#7 |  |  | y");
  await press("Alt+F10");
  await press("Escape");
  await expect(body).toBeFocused();
  // The arrows leave the table, and Shift with them selects cells.
  await press("ArrowDown");
  await type("After");
  await expect(tools).toHaveCount(0);
  await expect(body.locator(":scope > p")).toHaveText(["Before", "After"]);
  await press("ArrowUp");
  await expect(tools).toBeVisible();
  await tools.getByRole("button", { name: "Striped rows" }).press("Enter");
  await expect(body).toBeFocused();
  await expect(tools.getByRole("button", { name: "Striped rows" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  const shaded = (table: Locator) =>
    table
      .locator("tr")
      .evaluateAll((rows) =>
        rows.map((row) => getComputedStyle(row).backgroundColor !== "rgba(0, 0, 0, 0)"),
      );
  await expect.poll(() => shaded(body)).toEqual([false, false, true, false]);
  await tools.getByRole("button", { name: "Delete column" }).click();
  await tools.getByRole("button", { name: "Delete table" }).click();
  await expect(body.locator(":scope > *")).toHaveText(["Before", "After"]);
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect.poll(() => state.writes.length).toBe(1);
  const saved = JSON.parse(state.writes[0].body.components[0].fields.body).content[1];
  expect(saved.type).toBe("table");
  expect(saved.attrs.striped).toBe(true);
  expect(new Set(saved.content.map((row: { content: [] }) => row.content.length))).toEqual(
    new Set([4]),
  );
  // Readers' tables name their headers.
  await showPreview(page);
  const table = page.getByRole("main").getByRole("table");
  await expect(table.locator("thead th").first()).toHaveAttribute("scope", "col");
  await expect(table.locator("tbody th").first()).toHaveAttribute("scope", "row");
  await expect(table.getByRole("columnheader")).toHaveCount(4);
  await expect.poll(() => shaded(table)).toEqual([false, false, true, false]);
});

test("a site with a kit from before tables cannot empty a text that has one", async ({ page }) => {
  const data = bootstrap();
  data.component_types[0].fields[2].kind = "richtext";
  const cell = { type: "tableCell", content: [{ type: "paragraph" }] };
  const table = { type: "table", content: [{ type: "tableRow", content: [cell] }] };
  data.pages[0].components[0].fields.body = JSON.stringify({ type: "doc", content: [table] });
  const state = await openWorkspace(page, { ...data, app_preview: true });
  await page.route("**/api/admin/pages/home/preview**", (route) =>
    route.fulfill({ json: { token: "a", expires_at: 1, url: "https://app.example/preview" } }),
  );
  let knowsTables = false;
  await page.route("https://app.example/**", (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><p></p><script>
        addEventListener("message", ({ data }) => {
          if (data.type !== "page") return;
          const [{ id, fields }] = data.components;
          document.querySelector("p").textContent = Object.keys(fields).join();
          const edit = { source: "baddiecore", type: "edit", component: id };
          if (!fields.body) parent.postMessage({ ...edit, field: "body", value: "" }, "*");
        });
        parent.postMessage({ source: "baddiecore", type: "ready", items: [], tables: ${knowsTables} }, "*");
      </script>`,
    }),
  );
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const fields = page.frameLocator("iframe").locator("p");
  const notice = page.getByText("Your site leaves out the table on this page.");
  await expect(notice).toBeVisible();
  await expect(fields).toContainText("title");
  await expect(fields).not.toContainText("body");
  await page.waitForTimeout(800); // An edit on the page would be saved after half a second.
  expect(state.writes.filter((write) => !write.url.includes("/preview"))).toEqual([]);
  knowsTables = true;
  await page.reload();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(fields).toContainText("body");
  await expect(notice).toHaveCount(0);
});

test("text from Word and Google Docs keeps its headings and lists", async ({ page }) => {
  const data = bootstrap();
  data.component_types[0].fields[2].kind = "richtext";
  await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  const paste = async (html: string) => {
    await body.press("ControlOrMeta+a");
    await body.evaluate((element, html) => {
      const clipboardData = new DataTransfer();
      clipboardData.setData("text/html", html);
      element.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true }));
    }, html);
  };
  const shape = () =>
    body.evaluate((element) =>
      element.innerHTML.replace(/<(\w+)([^>]*)>/g, (_, tag, rest) => {
        const start = / start="\d+"/.exec(rest)?.[0] ?? "";
        return `<${tag}${start}>`;
      }),
    );
  const item = (marker: string, text: string, level = 1, list = 0) =>
    `<p class=MsoListParagraph style='text-indent:-18.0pt;mso-list:l${list} level${level} lfo1'><![if !supportLists]><span><span style='mso-list:Ignore'>${marker}<span>&nbsp;&nbsp; </span></span></span><![endif]>${text}<o:p></o:p></p>\n`;
  await paste(
    `<html><head><style>p {margin:0}</style></head><body><h1>Top</h1><p class=MsoNormal><o:p>&nbsp;</o:p></p><h2>Under</h2>` +
      item("1.", "One") +
      item("o", "Inner", 2) +
      item("2.", "Two") +
      `<p>Between</p>` +
      item("3.", "Three") +
      item("·", "Dot", 1, 1) +
      `<p>End</p></body></html>`,
  );
  await expect
    .poll(shape)
    .toBe(
      "<h2>Top</h2><h3>Under</h3><ol><li><p>One</p><ul><li><p>Inner</p></li></ul></li><li><p>Two</p></li></ol>" +
        '<p>Between</p><ol start="3"><li><p>Three</p></li></ol><ul><li><p>Dot</p></li></ul><p>End</p>',
    );
  // Google Docs puts a line break between blocks for an empty line. One inside a text stays.
  await paste(
    `<meta charset='utf-8'><b style="font-weight:normal"><h2>Kept</h2><br><p>A<br>B</p><br><p>C</p></b>`,
  );
  await expect.poll(shape).toBe("<h2>Kept</h2><p>A<br>B</p><p>C</p>");
  // An editor who left a line empty here, and copies it, gets it back.
  await paste(`<p data-pm-slice="1 1 []">D</p><p></p><p>E</p>`);
  await expect(body.locator("p")).toHaveText(["D", "", "E"]);
});

test("a text can be split in two components, and what is added next lands in between", async ({
  page,
}) => {
  const data = bootstrap();
  data.component_types[0].fields[2].kind = "richtext";
  data.pages[0].components[0].fields.body = "Before the picture.\nAfter it.";
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  const split = page.getByRole("button", { name: "Split", exact: true });
  await body.press("ControlOrMeta+End");
  await expect(split).toBeDisabled();
  await body.getByText("After it.").click();
  await body.press("Home");
  await split.click();
  await expect(body.locator("p")).toHaveText(["Before the picture."]);
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect.poll(() => state.writes.length).toBe(1);
  const [before, after, ...rest] = state.writes[0].body.components as Component[];
  expect(before.id).toBe("intro");
  expect(before.fields.title).toBe("A home for your next idea.");
  expect([after.type_id, after.region]).toEqual([before.type_id, before.region]);
  expect(after.fields.eyebrow).toBe("");
  const texts = [before, after].map(({ fields }) => JSON.parse(fields.body as string).content);
  expect(texts.map((nodes) => nodes.map((n: any) => n.content[0].text))).toEqual([
    ["Before the picture."],
    ["After it."],
  ]);
  expect(rest.map(({ id }) => id)).toEqual(["copy", "note"]);
});

test("editors can pick a site page, add an external link, and edit or remove links without changing other text", async ({
  page,
}) => {
  const data = bootstrap("editor");
  data.component_types[0].fields[2].kind = "richtext";
  data.pages[0].components[0].fields.body = "Meet our team. Read the guide.";
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  await expect(body).toHaveText("Meet our team. Read the guide.");
  // Shortly after it gets focus, the editor can put its old selection back. Wait past that,
  // and select again until the selection holds.
  const selectText = async (text: string) => {
    const select = async () => {
      await body.focus();
      return body.evaluate(async (element, text) => {
        const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
        while (walker.nextNode()) {
          const node = walker.currentNode;
          const start = node.textContent!.indexOf(text);
          if (start < 0) continue;
          window.getSelection()!.setBaseAndExtent(node, start, node, start + text.length);
          for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame);
          return window.getSelection()!.toString();
        }
      }, text);
    };
    await expect.poll(select).toBe(text);
  };
  await selectText("our team");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await page.getByRole("button", { name: "Choose page", exact: true }).click();
  const search = page.getByRole("combobox", { name: "Search titles and paths" });
  await search.press("Escape");
  await expect(search).toBeHidden();
  await page.getByRole("button", { name: "Choose page", exact: true }).click();
  await search.fill("/about/team");
  await search.press("Enter");
  await expect(page.getByText("Publish this page before readers can visit it.")).toBeVisible();
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(body.getByRole("link", { name: "our team", exact: true })).toHaveAttribute(
    "href",
    "/about/team",
  );
  await selectText("the guide");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await page.getByRole("radio", { name: "External link", exact: true }).check();
  await page
    .getByRole("textbox", { name: "Link URL", exact: true })
    .fill(" https://example.org/guide?topic=cms#editing ");
  await page.getByRole("checkbox", { name: "Open in a new tab" }).check();
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(body.getByRole("link", { name: "the guide", exact: true })).toHaveAttribute(
    "href",
    "https://example.org/guide?topic=cms#editing",
  );
  await showPreview(page);
  const preview = page.getByRole("main");
  await expect(preview.getByRole("link", { name: "the guide" })).toHaveAttribute(
    "target",
    "_blank",
  );
  await expect(preview.getByRole("link", { name: "our team" })).not.toHaveAttribute("target");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  await page.reload();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(body.getByRole("link", { name: "our team", exact: true })).toHaveAttribute(
    "href",
    "/about/team",
  );
  await expect(body.getByRole("link", { name: "the guide", exact: true })).toHaveAttribute(
    "href",
    "https://example.org/guide?topic=cms#editing",
  );
  // The link names the page, so it still leads there after the page moves.
  expect(state.writes[0].body.components[0].fields.body).toContain('"page":"team"');
  data.pages.find((page) => page.slug === "/about/team")!.slug = "/people";
  await page.reload();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await body.getByRole("link", { name: "our team", exact: true }).click();
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await expect(page.getByRole("group", { name: "Site page" })).toContainText("/people");
  await page.getByRole("button", { name: "Change page", exact: true }).click();
  await search.fill("home");
  await search.press("Enter");
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(body.getByRole("link", { name: "our team", exact: true })).toHaveAttribute(
    "href",
    "/",
  );
  await body.getByRole("link", { name: "the guide", exact: true }).click();
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await expect(page.getByRole("radio", { name: "External link", exact: true })).toBeChecked();
  await expect(page.getByRole("checkbox", { name: "Open in a new tab" })).toBeChecked();
  await expect(page.getByRole("textbox", { name: "Link URL", exact: true })).toHaveValue(
    "https://example.org/guide?topic=cms#editing",
  );
  await page
    .getByRole("textbox", { name: "Link URL", exact: true })
    .fill("https://example.org/changed");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("group", { name: "Edit link" })).toHaveCount(0);
  await expect(body).toBeFocused();
  await expect(body.getByRole("link", { name: "the guide", exact: true })).toHaveAttribute(
    "href",
    "https://example.org/guide?topic=cms#editing",
  );
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole("button", { name: "Link", exact: true }).click();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.getByRole("button", { name: "Remove link", exact: true }).click();
  await expect(body.getByRole("link", { name: "the guide", exact: true })).toHaveCount(0);
  await expect(body.getByRole("link", { name: "our team", exact: true })).toHaveAttribute(
    "href",
    "/",
  );
  await expect(body).toHaveText("Meet our team. Read the guide.");
});

test("rich text configuration saves disabled controls and site icons without losing field identity", async ({
  page,
}) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Expand Component types" }).click();
  await page.getByRole("button", { name: "Hero", exact: true }).click();
  await page.getByRole("combobox", { name: "Type", exact: true }).nth(2).selectOption("richtext");
  const options = page.getByRole("group", { name: "Body rich text options" });
  await options.locator("summary").click();
  await options.getByRole("button", { name: "Headings", exact: true }).click();
  await options.getByRole("button", { name: "Strikethrough", exact: true }).click();
  await options.getByRole("button", { name: "Add site icon" }).click();
  await options.getByRole("textbox", { name: "Icon ID" }).fill("brand-star");
  await options.getByRole("textbox", { name: "Icon label" }).fill("Brand star");
  await options.getByRole("textbox", { name: "Icon image URL" }).fill("/assets/icons/star.svg");
  if (process.env.UI_SCREENSHOTS_DIR)
    await options
      .locator("..")
      .screenshot({ path: `${process.env.UI_SCREENSHOTS_DIR}/richtext-settings.png` });
  await page.getByRole("button", { name: "Save component type", exact: true }).first().click();
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  expect(state.writes[0].body.fields[2]).toEqual({
    name: "body",
    label: "Body",
    kind: "richtext",
    required: false,
    richtext: {
      features: [
        "bold",
        "italic",
        "underline",
        "bullet_list",
        "ordered_list",
        "blockquote",
        "link",
        "table",
      ],
      icons: [{ id: "brand-star", label: "Brand star", src: "/assets/icons/star.svg" }],
    },
  });
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page.getByRole("combobox", { name: "Text style", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Strikethrough", exact: true })).toHaveCount(0);
  await expect(
    page.getByRole("combobox", { name: "Insert site icon" }).locator("option"),
  ).toHaveText(["Site icon", "Brand star"]);
});

test("restricted rich text removes disabled paste formatting and shortcuts and fits narrow screens", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const data = bootstrap();
  data.component_types[0].fields[2] = {
    ...data.component_types[0].fields[2],
    kind: "richtext",
    richtext: { features: ["italic"], icons: [] },
  };
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Navigation", exact: true }).click();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const body = page.getByRole("textbox", { name: "Body", exact: true });
  await expect(page.getByRole("button", { name: "Bold", exact: true })).toHaveCount(0);
  await body.fill("Plain copy");
  await body.press("Control+a");
  await body.press("Control+b");
  await expect(body.locator("strong")).toHaveCount(0);
  await body.evaluate((element) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData(
      "text/html",
      '<p><strong>Pasted bold</strong> <em>and italic</em> <a href="javascript:alert(1)">unsafe link</a><img src="/unregistered.svg"></p>',
    );
    element.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }),
    );
  });
  await expect(body).toHaveText("Pasted bold and italic unsafe link");
  await expect(body.locator("em")).toHaveText("and italic");
  await expect(body.locator("strong, a, img")).toHaveCount(0);
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  expect(JSON.parse(state.writes[0].body.components[0].fields.body).content[0].content).toEqual([
    { type: "text", text: "Pasted bold " },
    { type: "text", text: "and italic", marks: [{ type: "italic" }] },
    { type: "text", text: " unsafe link" },
  ]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await body.focus();
  await body.evaluate((element) => element.scrollIntoView({ block: "center" }));
  await expect(body).toBeFocused();
  if (process.env.UI_SCREENSHOTS_DIR)
    await page.screenshot({ path: `${process.env.UI_SCREENSHOTS_DIR}/richtext-narrow.png` });
});

test("published rich text renders semantic content and escapes literal HTML", async ({ page }) => {
  const data = bootstrap();
  const field = data.component_types[0].fields[2];
  field.kind = "richtext";
  field.richtext = { icons: [{ id: "star", label: "Site star", src: "/assets/star.svg" }] };
  data.pages[0].components[0].fields.body = JSON.stringify({
    type: "doc",
    content: [
      {
        type: "heading",
        attrs: { level: 3 },
        content: [{ type: "text", text: "Made for your site" }],
      },
      {
        type: "paragraph",
        content: [
          {
            type: "text",
            text: "Own your content",
            marks: [
              { type: "bold" },
              { type: "italic" },
              { type: "link", attrs: { href: "/about" } },
            ],
          },
          { type: "text", text: " " },
          { type: "icon", attrs: { id: "star" } },
        ],
      },
      {
        type: "orderedList",
        attrs: { start: 4, type: "a" },
        content: [
          {
            type: "listItem",
            content: [
              { type: "paragraph", content: [{ type: "text", text: "Choose your formatting" }] },
            ],
          },
        ],
      },
      {
        type: "blockquote",
        content: [
          {
            type: "paragraph",
            content: [{ type: "text", text: '<script>alert("literal")</script>' }],
          },
        ],
      },
    ],
  });
  await page.route("**/api/content?**", (route) =>
    route.fulfill({
      json: {
        page: data.pages[0],
        template: data.templates[0],
        component_types: data.component_types,
      },
    }),
  );
  await page.route("**/assets/star.svg", (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#2563eb" d="m12 1 3 7 8 1-6 5 2 8-7-4-7 4 2-8-6-5 8-1z"/></svg>',
    }),
  );
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Made for your site", level: 3 })).toBeVisible();
  await expect(page.locator("a em strong")).toHaveText("Own your content");
  await expect(page.locator("ol")).toHaveAttribute("start", "4");
  await expect(page.locator("ol")).toHaveAttribute("type", "a");
  await expect(page.locator("blockquote")).toHaveText('<script>alert("literal")</script>');
  await expect(page.locator("main script")).toHaveCount(0);
  await expect(page.getByRole("img", { name: "Site star" })).toBeVisible();
  await capture(page, "richtext-public");
});

test("admins schedule a saved revision for later and can cancel it", async ({ page }) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog
    .getByRole("group", { name: "When should it go live?" })
    .getByRole("radio", { name: "At a specific date and time" })
    .check();
  const when = dialog.getByLabel("Publish at");
  await when.fill("2020-01-01T09:00");
  await dialog.getByRole("button", { name: "Schedule publication" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Choose a future date and time.");
  await when.fill("2099-03-10T09:30");
  await capture(page, "schedule-dialog");
  await dialog.getByRole("button", { name: "Schedule publication" }).click();
  await expect(dialog).not.toBeVisible();
  const expected = Math.floor(new Date("2099-03-10T09:30").getTime() / 1000);
  expect(state.writes.at(-1)).toEqual({
    url: "/api/admin/pages/home/schedule",
    body: { revision: 12, publish_at: expected },
  });
  await expect(page.getByText("Scheduled to publish", { exact: true })).toBeVisible();
  await capture(page, "schedule-notice");
  const strip = page.getByRole("status").filter({ hasText: "Scheduled to publish" });
  await expect(strip).toContainText("Changes from now on are not included.");
  await page.getByLabel("Page title").fill("Later title");
  await expect(strip).toContainText("Later changes are not included until you schedule again.");
  // The set time is what the dialog starts at, so one click too few does not publish early.
  await strip.getByRole("button", { name: "Change time" }).click();
  await expect(when).toHaveValue("2099-03-10T09:30");
  await expect(dialog).toContainText("Now set to go live");
  await expect(dialog.getByRole("button", { name: "Save and schedule" })).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page.getByLabel("Page title").fill("Home");
  await page.getByRole("button", { name: "Save draft" }).click();
  await page.getByRole("button", { name: /^All pages/ }).click();
  await expect(page.getByRole("list", { name: "Page tree" })).toContainText(
    `Scheduled ${new Date(expected * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}`,
  );
  await capture(page, "schedule-tree");
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Cancel schedule", exact: true }).click();
  await expect(page.getByText("Scheduled to publish", { exact: true })).toHaveCount(0);
});

test("editors request a publish time when submitting for review", async ({ page }) => {
  const state = await openWorkspace(page, bootstrap("editor"));
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Submit for review", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog
    .getByRole("group", { name: "When should it go live?" })
    .getByRole("radio", { name: "At a specific date and time" })
    .check();
  await dialog.getByLabel("Publish at").fill("2099-03-10T09:30");
  await dialog.getByRole("button", { name: "Submit page" }).click();
  await expect(dialog).not.toBeVisible();
  expect(state.writes.at(-1)).toEqual({
    url: "/api/admin/pages/home/submit",
    body: {
      revision: 12,
      message: "",
      publish_at: Math.floor(new Date("2099-03-10T09:30").getTime() / 1000),
    },
  });
  await expect(page.getByRole("button", { name: "Cancel schedule" })).toHaveCount(0);
});

/** Ticks "At a specific date and time" under one of a dialog's questions and fills in the time. */
async function chooseTime(page: BrowserPage, question: string, value: string) {
  const group = page.getByRole("dialog").getByRole("group", { name: question });
  await group.getByRole("radio", { name: "At a specific date and time" }).check();
  await group.locator("input[type=datetime-local]").fill(value);
}

test("admins publish a page with an expiry, move it and remove it", async ({ page }) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await chooseTime(page, "When should it go live?", "2099-03-10T09:30");
  await chooseTime(page, "When should it expire?", "2099-03-10T09:30");
  await dialog.getByRole("button", { name: "Schedule publication" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Choose an expiry after the publish time.");
  await dialog.getByRole("radio", { name: "Now" }).check();
  await capture(page, "expiry-publish-dialog");
  await dialog.getByRole("button", { name: "Publish page" }).click();
  await expect(dialog).not.toBeVisible();
  const seconds = (value: string) => new Date(value).getTime() / 1000;
  const shown = (value: string) =>
    new Date(value).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  expect(state.writes.at(-1)).toEqual({
    url: "/api/admin/pages/home/publish",
    body: { revision: 12, unpublish_at: seconds("2099-03-10T09:30") },
  });
  await expect(page.getByText(`Expires ${shown("2099-03-10T09:30")}`)).toBeVisible();

  // Publishing again offers to keep the expiry, and sends no time for it.
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  await expect(
    dialog.getByRole("radio", { name: `Keep ${shown("2099-03-10T09:30")}` }),
  ).toBeChecked();
  await dialog.getByRole("button", { name: "Publish page" }).click();
  await expect(dialog).not.toBeVisible();
  expect(state.writes.at(-1)!.body).toEqual({ revision: 12 });

  await page.getByRole("button", { name: "Change expiry" }).click();
  await expect(dialog.getByLabel("Unpublish at")).toHaveValue("2099-03-10T09:30");
  // Typed one key at a time, as people do; "0" alone is no month yet.
  await dialog.getByLabel("Unpublish at").focus();
  for (const key of ["0", "4", "0", "1", "2", "0", "9", "9", "ArrowRight", "1", "2", "0", "0", "p"])
    await page.keyboard.press(key);
  await capture(page, "expiry-change-dialog");
  await dialog.getByRole("button", { name: "Set expiry" }).click();
  await expect(dialog).not.toBeVisible();
  expect(state.writes.at(-1)).toEqual({
    url: "/api/admin/pages/home/expiry",
    body: { unpublish_at: seconds("2099-04-01T12:00") },
  });
  await capture(page, "expiry-strip");
  await page.getByRole("button", { name: /^All pages/ }).click();
  await expect(page.getByRole("list", { name: "Page tree" })).toContainText(
    `Expires ${shown("2099-04-01T12:00")}`,
  );
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Remove expiry" }).click();
  await expect(page.getByText(/^Expires/)).toHaveCount(0);
});

test("editors can bring an expiry forward but not remove it", async ({ page }) => {
  const data = bootstrap("editor");
  data.expiries = [{ page_id: "home", unpublish_at: 4_078_000_000, set_by: "admin" }];
  await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page.getByRole("button", { name: "Remove expiry" })).toHaveCount(0);
  await page.getByRole("button", { name: "Change expiry" }).click();
  await expect(page.getByRole("dialog")).toContainText(
    "Only administrators and reviewers can postpone or remove it.",
  );
});

test.describe("in a daylight-saving time zone", () => {
  test.use({ timezoneId: "Europe/Copenhagen" });
  test("scheduling rejects a time skipped by the clock change", async ({ page }) => {
    const state = await openWorkspace(page);
    await page.getByRole("button", { name: "Home", exact: true }).click();
    await page.getByRole("button", { name: "Publish", exact: true }).click();
    const dialog = page.getByRole("dialog");
    await dialog
      .getByRole("group", { name: "When should it go live?" })
      .getByRole("radio", { name: "At a specific date and time" })
      .check();
    await dialog.getByLabel("Publish at").fill("2099-03-29T02:30");
    await dialog.getByRole("button", { name: "Schedule publication" }).click();
    await expect(dialog.getByRole("alert")).toContainText("does not exist in your time zone");
    expect(state.writes).toEqual([]);
  });
});

test("the library and picker show nested folders, and files move between them by keyboard and drag", async ({
  page,
}) => {
  const data = bootstrap();
  data.component_types[0].fields.push({
    name: "image",
    label: "Image",
    kind: "media",
    required: false,
  });
  data.media = Array.from(
    { length: 150 },
    (_, i) =>
      ({
        id: `image-${i}`,
        filename: `studio-${i}.jpg`,
        content_type: "image/jpeg",
        size: 1024,
        uploaded_by: "admin",
        created_at: i,
        folder:
          i < 3
            ? "News / 2026/"
            : i < 5
              ? "News/2025"
              : i === 5
                ? "People"
                : i >= 10 && i < 18
                  ? `Topic ${i}`
                  : undefined,
        alt: i === 4 ? "Design team" : "Office",
      }) as Media,
  );
  await page.route("**/media/image-*", (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>',
    }),
  );
  await openWorkspace(page, data);
  const moves: unknown[] = [];
  await page.route("**/api/admin/media/move", (route) => {
    const body = route.request().postDataJSON();
    moves.push(body);
    // A page that this member cannot edit uses the first image.
    const kept = body.media.filter((id: string) => id === "image-0");
    return route.fulfill({
      json: { moved: body.media.filter((id: string) => id !== "image-0"), kept },
    });
  });
  await page.getByRole("button", { name: "Media 150" }).click();
  const folders = page.getByRole("region", { name: "Folders" });
  const files = page.getByRole("list", { name: "Media library" }).locator("[data-file]");
  const search = page.getByLabel("Search files");
  const bar = page.getByRole("group", { name: "Selected files" });
  const here = page.getByRole("heading", { level: 2 }).and(page.locator("[aria-current]"));

  await folders.getByRole("button", { name: "News 5", exact: true }).click();
  await expect(files).toHaveCount(0);
  await folders.getByRole("button", { name: "2026 3", exact: true }).click();
  await expect(here).toHaveText("2026");
  await expect(page).toHaveURL(/folder=News\/2026$/);
  await expect(files).toHaveCount(3);

  await search.press("ArrowDown");
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await page.keyboard.type("spring");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("studio-0.jpg");
  expect(moves).toEqual([{ media: ["image-0", "image-1"], folder: "News/2026/spring" }]);
  await expect(files).toHaveText([/studio-0/, /studio-2/]);
  await expect(bar).toContainText("1 selected");

  await files
    .filter({ hasText: "studio-2" })
    .dragTo(folders.getByRole("button", { name: "People 1", exact: true }));
  await expect(bar).toContainText("Moved 1 file to People.");
  await bar.getByRole("button", { name: "Undo" }).click();
  await expect(files).toHaveCount(2);
  expect(moves.slice(1)).toEqual([
    { media: ["image-2"], folder: "People" },
    { media: ["image-2"], folder: "News/2026" },
  ]);

  await page.goBack();
  await expect(here).toHaveText("News");
  await search.fill("TEAM design");
  await expect(files).toHaveText([/studio-4/]);
  await files.click();
  await bar.getByRole("button", { name: "Show in folder" }).click();
  await expect(here).toHaveText("2025");
  await expect(files.filter({ hasText: "studio-4" })).toHaveAttribute("aria-pressed", "true");
  await folders.getByRole("button", { name: /^All files/ }).click();
  const tiles = page.getByRole("list", { name: "Folders in this folder" }).getByRole("button");
  await expect(tiles).toHaveCount(6);
  await page.getByRole("button", { name: "Show all 10 folders" }).click();
  await expect(tiles).toHaveCount(10);
  await expect(tiles.nth(6)).toBeFocused();
  await expect(files).toHaveCount(120);
  await files.first().press("End");
  await expect(files).toHaveCount(150);
  await files.first().click();
  for (const key of ["ArrowRight", "ArrowRight", "Shift+ArrowRight"])
    await page.keyboard.press(key);
  await expect(bar).toContainText("3 selected");

  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Choose media" }).click();
  const picker = page.getByRole("dialog", { name: "Choose image" });
  await picker
    .getByRole("button", { name: /^People/ })
    .first()
    .click();
  await picker.locator("[data-file]").press("Enter");
  await expect(page.getByRole("group", { name: "Image" })).toContainText("studio-5.jpg");
  await page.getByRole("button", { name: "Choose media" }).click();
  await expect(picker.getByRole("heading", { name: "People" })).toBeVisible();
});

test("a PDF is offered only where one fits, and rich text links to it by filename", async ({
  page,
}) => {
  const data = bootstrap("editor");
  data.component_types[0].fields.push(
    { name: "image", label: "Image", kind: "media", required: false },
    { name: "report", label: "Report", kind: "file", required: false },
    { name: "intro", label: "Intro", kind: "richtext", required: false },
  );
  data.pages.find((p) => p.id === "home")!.components[0].fields.intro = "Prices";
  const item = (id: string, filename: string, content_type: string) =>
    ({
      id,
      filename,
      content_type,
      size: 2048,
      alt: "",
      uploaded_by: "admin",
      created_at: 1,
    }) as Media;
  const pdf = item("8f0c2b7e-1d1a-4c55-9a3e-2f8b9c0d1e2f", "price list.pdf", "application/pdf");
  data.media = [pdf, item("0f0c2b7e-1d1a-4c55-9a3e-2f8b9c0d1e2f", "team.png", "image/png")];
  await page.route("**/media/0f0c2b7e*", (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg"/>',
    }),
  );
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Media 2" }).click();
  const library = page.getByRole("list", { name: "Media library" });
  await expect(library.getByRole("listitem")).toHaveCount(2);
  await page.getByLabel("Filter by type").selectOption("PDFs");
  await library.getByRole("button", { name: pdf.filename }).click();
  await expect(library.getByRole("listitem")).toHaveCount(1);
  await expect(page.getByRole("link", { name: `Open ${pdf.filename}` })).toHaveAttribute(
    "href",
    `/media/${pdf.id}/price%20list.pdf`,
  );
  await expect(page.getByLabel("Alt text")).toHaveCount(0);

  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Choose media" }).click();
  await expect(page.getByRole("dialog", { name: "Choose image" })).not.toContainText(pdf.filename);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Choose file" }).click();
  const picker = page.getByRole("dialog", { name: "Choose report" });
  await expect(
    picker.getByRole("list", { name: "Media library" }).getByRole("listitem"),
  ).toHaveCount(1);
  await picker.getByRole("button", { name: pdf.filename }).click();
  await expect(page.getByRole("group", { name: "Report" })).toContainText(pdf.filename);

  await page.getByRole("textbox", { name: "Intro" }).click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.getByRole("group", { name: "Intro formatting" }).getByLabel("Link").click();
  const form = page.getByRole("group", { name: "Edit link" });
  await form.getByRole("radio", { name: "PDF" }).check();
  await form.getByRole("button", { name: "Choose file" }).click();
  await page
    .getByRole("dialog", { name: "Choose file" })
    .getByRole("button", { name: pdf.filename })
    .click();
  await expect(form).toContainText(pdf.filename);
  await form.getByRole("button", { name: "Apply link" }).click();
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect
    .poll(
      () => state.writes.find((w) => w.url === "/api/admin/pages/home")?.body.components[0].fields,
    )
    .toMatchObject({
      report: pdf.id,
      intro: expect.stringContaining(`"href":"/media/${pdf.id}/price%20list.pdf"`),
    });
});

test("a typed path that no page has gets a notice, and can still be saved", async ({ page }) => {
  const data = bootstrap("admin");
  data.templates[0].fields = [{ name: "more", label: "Read more", kind: "url", required: false }];
  data.component_types[0].fields[2].kind = "richtext";
  data.pages.find((page) => page.slug === "/about/team")!.aliases = ["/crew"];
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const field = page.getByLabel("Read more");
  const words = "No page you can see has this address";
  const notice = page.locator("[data-field-path='page/more']").getByText(words);
  for (const [typed, notices] of [
    ["/about/taem", 1],
    ["/about/team", 0],
    ["/about/t%65am", 1],
    ["/about/team/?from=home#top", 0],
    ["/crew", 0],
    ["/", 0],
    ["/media/8f0c2b7e-1d1a-4c55-9a3e-2f8b9c0d1e2f", 0],
    ["https://example.com/nowhere", 0],
    ["/log-in", 1],
  ] as const) {
    await field.fill(typed);
    await expect(notice, typed).toHaveCount(notices);
  }
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect.poll(() => state.writes.at(-1)?.body).toMatchObject({ fields: { more: "/log-in" } });

  await page.getByRole("textbox", { name: "Body", exact: true }).press("Control+a");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await page.getByRole("button", { name: "Type a path", exact: true }).click();
  const address = page.getByRole("textbox", { name: "Link URL", exact: true });
  const inForm = page.locator("[data-field-path$='/body']").getByText(words);
  await address.fill("/about/team");
  await expect(inForm).toHaveCount(0);
  await address.fill("/about/t%65am");
  await expect(inForm).toBeVisible();
  await page.getByRole("button", { name: "Apply link", exact: true }).click();
  await expect(address).toHaveCount(0);
});

test("a PDF can be closed to all but some members, and an image cannot", async ({ page }) => {
  const data = bootstrap("editor");
  data.member_groups = {
    revision: 1,
    groups: [
      { id: "students", name: "Students" },
      { id: "retired", name: "Retired" },
    ],
  };
  const item = (id: string, filename: string, content_type: string) =>
    ({
      id,
      filename,
      content_type,
      size: 2048,
      alt: "A team",
      uploaded_by: "admin",
      created_at: 1,
    }) as Media;
  const pdf = item("8f0c2b7e-1d1a-4c55-9a3e-2f8b9c0d1e2f", "pay.pdf", "application/pdf");
  data.media = [pdf, item("0f0c2b7e-1d1a-4c55-9a3e-2f8b9c0d1e2f", "team.png", "image/png")];
  await page.route("**/media/0f0c2b7e*", (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg"/>',
    }),
  );
  await openWorkspace(page, data);
  const saved: unknown[] = [];
  let refuse = true;
  await page.route(`**/api/admin/media/${pdf.id}`, (route) => {
    if (refuse) return route.fulfill({ status: 403, json: { error: "ask a reviewer" } });
    const change = route.request().postDataJSON();
    saved.push(change);
    return route.fulfill({ json: { ...pdf, ...change } });
  });
  await page.getByRole("button", { name: "Media 2" }).click();
  const library = page.getByRole("list", { name: "Media library" });
  const open = page.getByRole("button", { name: "Who can open…" });
  await library.getByRole("button", { name: "team.png" }).click();
  await expect(open).toHaveCount(0);
  await library.getByRole("button", { name: pdf.filename }).click();
  await open.click();
  const dialog = page.getByRole("dialog", { name: "Who can open this file" });
  await dialog.getByRole("combobox").selectOption("Certain member groups");
  const save = dialog.getByRole("button", { name: "Save" });
  await expect(save).toBeDisabled();
  await dialog.getByLabel("Students").check();
  await save.click();
  await expect(dialog).toContainText("ask a reviewer");
  refuse = false;
  await save.click();
  await expect(dialog).toBeHidden();
  expect(saved).toEqual([{ audience: { groups: ["students"] } }]);
  await expect(library.getByRole("button", { name: pdf.filename })).toContainText(
    "Certain members only",
  );
  await expect(page.getByRole("link", { name: "Open pay.pdf" })).toHaveAttribute(
    "href",
    `/api/admin/media/${pdf.id}/file`,
  );
  await open.click();
  await expect(dialog.getByLabel("Students")).toBeChecked();
  // An editor cannot open it to more people.
  await expect(dialog.getByLabel("Retired")).toBeDisabled();
  await expect(dialog.getByRole("option", { name: "Everyone" })).toHaveAttribute("disabled");
  await expect(dialog.getByRole("option", { name: "Members only" })).toHaveAttribute("disabled");
  await expect(dialog).toContainText("Only reviewers and administrators");
});

test("a new version of a component lands where its visitors get it, and one that nobody gets says so", async ({
  page,
}) => {
  const data = bootstrap("editor");
  const groups = [
    { id: "students", name: "Students" },
    { id: "retired", name: "Retired" },
  ];
  data.member_groups = { revision: 1, groups };
  const home = data.pages.find((p) => p.id === "home")!;
  const base = { ...home.components[0], id: "base" };
  home.components = [
    { ...base, id: "students", shown_to: { groups: ["students"] }, version_of: "base" },
    { ...base, id: "members", shown_to: "members", version_of: "base" },
    base,
  ];
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const row = (id: string) => page.locator(`[data-component-id="${id}"]`);
  await row("base").getByRole("button", { name: "Everyone else" }).click();
  await page.getByRole("button", { name: "Add a version for other visitors" }).click();
  // Until it is for a group, the new one takes all members from the version below it.
  await expect(row("members")).toContainText("nobody gets it");
  await page.getByLabel("Who sees this version").selectOption("Certain member groups");
  await page.getByLabel("Retired", { exact: true }).check();
  await expect(page.getByText("nobody gets it")).toHaveCount(0);
  await page.getByRole("button", { name: "Save draft" }).click();
  const saved = () => state.writes.find((w) => w.url === "/api/admin/pages/home")?.body.components;
  await expect.poll(() => saved()?.length).toBe(4);
  expect(saved().map((c: { shown_to?: unknown }) => c.shown_to ?? null)).toEqual([
    { groups: ["students"] },
    { groups: ["retired"] },
    "members",
    null,
  ]);

  await row(saved()[1].id)
    .getByRole("button", { name: /^Move .* down$/ })
    .click();
  await expect(row(saved()[1].id)).toContainText("Retired · nobody gets it");
  await expect(page.getByText("Nobody gets this version")).toBeVisible();
});

/** Home with a version of its hero for students, submitted for review, on a site of its own. */
function withVersions(role: "admin" | "reviewer") {
  const data = bootstrap(role);
  const groups = [
    { id: "students", name: "Students" },
    { id: "retired", name: "Retired" },
  ];
  data.member_groups = { revision: 1, groups };
  for (const page of [data.pages[0], data.reviews[0].content.page]) {
    const hero = page.components[0];
    page.components.unshift({
      ...structuredClone(hero),
      id: "for-students",
      shown_to: { groups: ["students"] },
      version_of: hero.id,
    });
    page.components[0].fields.title = "Free for students";
  }
  data.personalized = ["home"];
  return data;
}

test("an editor sees the page as a chosen visitor, and links to it as that visitor", async ({
  page,
}) => {
  const data = withVersions("admin");
  await openWorkspace(page, data);
  const asked: string[] = [];
  page.on("request", (request) => {
    if (request.url().includes("/preview")) asked.push(new URL(request.url()).search);
  });
  await expect(page.getByText("Parts for certain visitors")).toBeVisible();
  await page.getByRole("button", { name: /^Home/ }).first().click();
  await page.getByRole("button", { name: "Preview", exact: true }).click();
  const canvas = page.getByRole("main", { name: "Live preview" });
  const students = canvas.getByText("Free for students");
  const others = canvas.getByText("A home for your next idea.");
  await expect(students).toBeVisible();
  await expect(others).toBeVisible();
  const choice = page.getByLabel("Preview as");
  await choice.selectOption("Not signed in");
  await expect(students).toHaveCount(0);
  await expect(others).toBeVisible();
  await choice.selectOption("Several groups…");
  const groups = page.getByRole("group", { name: "Groups of the visitor" });
  await groups.getByLabel("Retired").check();
  await expect(others).toBeVisible();
  await groups.getByLabel("Students").check();
  await expect(students).toBeVisible();
  await expect(others).toHaveCount(0);

  await page.getByRole("button", { name: "Preview in app" }).click();
  await expect(page.getByRole("link", { name: "Open preview ↗" })).toBeVisible();
  await expect(page.getByText("shows anyone who has it what is for members")).toBeVisible();
  expect(asked).toEqual(["?audience=members&groups=retired%2Cstudents"]);

  // While the link for someone else is on its way, or fails, the one before is gone.
  let answer = () => {};
  const waits = new Promise<void>((resolve) => (answer = resolve));
  await page.route("**/api/admin/pages/home/preview?audience=public", async (route) => {
    await waits;
    return route.fulfill({ status: 502, json: { error: "Bad gateway" } });
  });
  const notice = page.getByRole("status").filter({ has: page.getByLabel("Preview as") });
  const link = notice.getByRole("link", { name: "Open preview ↗" });
  await notice.getByLabel("Preview as").selectOption("Not signed in");
  await expect(notice).toContainText("Preparing the link…");
  await expect(link).toHaveCount(0);
  answer();
  await expect(notice).toContainText("The link could not be made.");
  await expect(link).toHaveCount(0);
  await page.unroute("**/api/admin/pages/home/preview?audience=public");
  await notice.getByRole("button", { name: "Try again" }).click();
  await expect(link).toBeVisible();
  await expect(notice).not.toContainText("what is for members");
  expect(asked.at(-1)).toBe("?audience=public");

  // Closing the page leaves nothing to show to someone who is not signed in.
  await page.getByRole("button", { name: "Content", exact: true }).click();
  await page.getByLabel("Who can read this page").selectOption("Members only");
  await page.getByRole("button", { name: "Preview", exact: true }).click();
  await choice.first().selectOption("Not signed in");
  await expect(canvas).toHaveText(/This page is not for visitors who are not signed in/);
});

test("a reviewer sees a change as a visitor who gets it", async ({ page }) => {
  const data = withVersions("reviewer");
  await openWorkspace(page, data);
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const shown = page.getByRole("region", { name: "Submitted preview" });
  const choice = shown.getByLabel("Preview as");
  await expect(choice).toHaveValue("guests");
  await expect(shown).not.toContainText("Free for students");
  await page
    .getByRole("region", { name: "Changes" })
    .getByRole("button", { name: /Hero.*Changed/ })
    .click();
  await expect(choice).toHaveValue("group:students");
  await expect(shown).toContainText("Free for students");
  await expect(shown).not.toContainText("A home for your next idea.");
});

test("a shared item is reviewed as a visitor who gets it on the page that shows it", async ({
  page,
}) => {
  const data = withTeachers(withVersions("reviewer"));
  data.app_preview = true;
  data.reviews = [];
  const [item] = data.items;
  const review = { id: item.id, submission_id: "submission-mette", status: "submitted" };
  data.item_reviews = [
    {
      ...review,
      submitted_by: "Editor 1",
      submitted_at: 1,
      reviewed_by: null,
      feedback: "",
      message: "",
      content: { item, item_type: data.item_types[0], media: [] },
    } as unknown as Workspace["item_reviews"][number],
  ];
  const live = structuredClone(data.pages[0]);
  live.audience = { groups: ["retired"] };
  live.components[0].fields.teacher = item.id;
  const teacher = { name: "teacher", label: "Teacher", kind: "item" as const, required: false };
  await openWorkspace(page, data);
  await serveItems(page, data);
  await page.route("**/api/admin/pages/home/live", (route) =>
    route.fulfill({
      json: {
        page: live,
        template: data.templates[0],
        component_types: data.component_types.map((t) => ({
          ...t,
          fields: [...t.fields, teacher],
        })),
        media: [],
        links: [],
        items: [],
      },
    }),
  );
  const asked: string[] = [];
  await page.route("**/api/admin/items/mette-1/live", (route) =>
    route.fulfill({ json: { item, item_type: data.item_types[0], media: [] } }),
  );
  await page.route("**/api/admin/items/mette-1/review/preview?*", (route) => {
    asked.push(new URL(route.request().url()).search);
    const url = "https://app.example/api/preview?token=item";
    return route.fulfill({ json: { token: "item", expires_at: 1_900_000_000, url } });
  });
  await page.route("https://app.example/**", (route) =>
    route.fulfill({ contentType: "text/html", body: "<p>Mette</p>" }),
  );
  await page.getByRole("button", { name: /Reviews .*pending/ }).click();
  const shown = page.getByRole("region", { name: "Submitted preview" });
  await expect(shown.locator("iframe")).toHaveCount(1);
  await expect(shown.getByRole("group", { name: "Groups of the visitor" })).toBeVisible();
  // The page is for the retired, and the version with the item for students.
  expect(asked).toEqual(["?audience=members&groups=retired%2Cstudents"]);
});

test("publishing for other members than now says who can read the page before and after", async ({
  page,
}) => {
  const data = withVersions("admin");
  data.pages[0].audience = { groups: ["students"] };
  data.live_for_members = ["home"];
  data.live_groups = { home: ["students"] };
  await openWorkspace(page, data);
  await page.getByRole("button", { name: /^Home/ }).first().click();
  const badge = page.locator("header [data-audience]");
  await expect(badge).toHaveText("Certain members only");
  const field = page.getByLabel("Who can read this page");
  await field.selectOption("Members only");
  await expect(badge).toHaveText("Certain members only until published");
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Publish Home?" })).toContainText(
    "Only members of Students can read the live page. Once this is published, all members can.",
  );
});

test("editors upload an image from the page editor's picker, see it previewed and save its ID", async ({
  page,
}) => {
  const data = bootstrap("editor");
  data.component_types[0].fields.push({
    name: "image",
    label: "Image",
    kind: "media",
    required: false,
  });
  const state = await openWorkspace(page, data);
  const uploaded = {
    id: "8f0c2b7e-1d1a-4c55-9a3e-2f8b9c0d1e2f",
    filename: "team.png",
    content_type: "image/png",
    size: 120,
    alt: "The team at work",
    uploaded_by: "test-user",
    created_at: 1,
  } as Media;
  await page.route("**/api/admin/media?*", (route) => {
    expect(new URL(route.request().url()).searchParams.get("filename")).toBe("team.png");
    data.media.unshift(uploaded);
    return route.fulfill({ status: 201, json: uploaded });
  });
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("button", { name: "Choose media" }).click();
  const picker = page.getByRole("dialog", { name: "Choose image" });
  await expect(picker).toContainText("No images yet");
  await picker.getByLabel("Image files").setInputFiles({
    name: "team.png",
    mimeType: "image/png",
    buffer: Buffer.from("\x89PNG\r\n\x1a\n"),
  });
  await expect(picker).toBeHidden();
  const field = page.getByRole("group", { name: "Image" });
  await expect(field).toContainText("team.png");
  await showPreview(page);
  await expect(
    page.getByRole("main").getByRole("img", { name: "The team at work" }),
  ).toHaveAttribute("src", `/media/${uploaded.id}?w=1600`);
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect
    .poll(
      () => state.writes.find((w) => w.url === "/api/admin/pages/home")?.body.components[0].fields,
    )
    .toMatchObject({ image: uploaded.id });
  await showContent(page);
  await field.getByRole("button", { name: "Remove" }).click();
  await expect(field).toContainText("No image selected");
});

test("editors add, fill, reorder and remove group entries with typed fields, and cards link to pages", async ({
  page,
}) => {
  const data = bootstrap("editor");
  data.component_types[3].fields = [
    { name: "title", label: "Title", kind: "text", required: true },
    { name: "featured", label: "Featured", kind: "boolean", required: false },
    { name: "columns", label: "Columns", kind: "number", required: false },
    {
      name: "cards",
      label: "Cards",
      kind: "group",
      required: false,
      fields: [
        { name: "title", label: "Title", kind: "text", required: true },
        { name: "date", label: "Date", kind: "date", required: false },
        {
          name: "tone",
          label: "Tone",
          kind: "select",
          required: false,
          options: [
            { value: "calm", label: "Calm" },
            { value: "warm", label: "Warm" },
          ],
        },
        { name: "link", label: "Link", kind: "page", required: false },
      ],
    },
  ];
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await addComponent(page.locator("body"), "main", "Cards");
  await expect(page.getByLabel("Title *").first()).toBeFocused();
  await page.getByLabel("Title *").first().fill("Vores tilbud");
  await page.getByLabel("Featured").check();
  await page.getByLabel("Columns").fill("3");
  const group = page.getByRole("group", { name: "Cards" });
  await expect(group).toContainText("No entries yet.");
  await group.getByRole("button", { name: "Add cards entry" }).click();
  await group.getByRole("button", { name: "Add cards entry" }).click();
  const first = group.getByRole("group", { name: "Entry 1" });
  const second = group.getByRole("group", { name: "Entry 2" });
  await first.getByLabel("Title *").fill("Rådgivning");
  await first.getByLabel("Tone").selectOption("warm");
  await first
    .getByRole("group", { name: "Link" })
    .getByRole("button", { name: "Choose page" })
    .click();
  await page.getByRole("dialog").getByRole("option", { name: /Team/ }).click();
  await second.getByLabel("Title *").fill("Workshops");
  await second.getByLabel("Date").fill("2027-01-15");
  await first.getByRole("button", { name: "Move entry 1 down" }).click();
  await expect(group.getByRole("group", { name: "Entry 1" }).getByLabel("Title *")).toHaveValue(
    "Workshops",
  );
  // The preview renders each entry as a card, linking by the page's current path.
  await showPreview(page);
  const preview = page.getByRole("main").getByRole("article");
  await expect(preview).toHaveCount(2);
  await expect(preview.nth(1).getByRole("link", { name: "Rådgivning" })).toHaveAttribute(
    "href",
    "/about/team",
  );
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect
    .poll(
      () =>
        state.writes.find((w) => w.url === "/api/admin/pages/home")?.body.components.at(-1).fields,
    )
    .toEqual({
      title: "Vores tilbud",
      featured: true,
      columns: 3,
      cards: [
        { title: "Workshops", date: "2027-01-15", tone: "", link: "" },
        { title: "Rådgivning", date: "", tone: "warm", link: "team" },
      ],
    });
  await showContent(page);
  await group.getByRole("button", { name: "Remove entry 1" }).click();
  await expect(group.getByRole("group", { name: "Entry 1" }).getByLabel("Title *")).toHaveValue(
    "Rådgivning",
  );
});

test("pages are searched, picked and ordered with the keyboard, newest first", async ({ page }) => {
  const data = bootstrap("editor");
  const article = { ...data.templates[0], id: "article", name: "Article" };
  article.fields = [{ name: "date", label: "Date", kind: "date", required: false }];
  data.templates.push(article);
  data.templates[0].fields = [
    { name: "lead", label: "Lead", kind: "page", required: false, templates: ["article"] },
    { name: "teasers", label: "Teasers", kind: "pages", required: false, templates: ["article"] },
  ];
  // More than the picker draws at first, one a day, so the last is the newest.
  data.pages.push(
    ...Array.from({ length: 200 }, (_, index) => ({
      ...data.pages[1],
      id: `a${index}`,
      title: `Article ${index}`,
      slug: `/about/news/a-${index}`,
      template_id: "article",
      fields: { date: new Date(Date.UTC(2026, 0, 1 + index)).toISOString().slice(0, 10) },
    })),
  );
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const press = async (...keys: string[]) => {
    for (const key of keys) await page.keyboard.press(key);
  };

  const teasers = page.getByRole("group", { name: "Teasers" });
  await teasers.getByRole("button", { name: "Choose pages" }).focus();
  await press("Enter");
  const picker = page.getByRole("dialog", { name: "Choose teasers" });
  // Only articles, not the pages of the other template.
  await expect(picker.getByRole("status")).toHaveText("200 found");
  await expect(picker.getByRole("option").first()).toContainText("Article 199");
  // The two newest, then one found by its title, moved first.
  await press("Enter", "ArrowDown", "Enter");
  await page.keyboard.type("news/a-42");
  await expect(picker.getByRole("status")).toHaveText("1 found");
  await press("Enter", "Alt+ArrowUp", "Alt+ArrowUp");
  await expect(picker.getByRole("region", { name: "Chosen" }).getByRole("listitem")).toHaveText([
    /1\. Article 42/,
    /2\. Article 199/,
    /3\. Article 198/,
  ]);
  await press("ControlOrMeta+Enter");
  await expect(picker).toBeHidden();
  await expect(teasers.getByRole("listitem")).toHaveCount(3);
  // Focus is back on the button, which now changes the choice.
  await expect(teasers.getByRole("button", { name: "Change", exact: true })).toBeFocused();

  const lead = page.getByRole("group", { name: "Lead" });
  await lead.getByRole("button", { name: "Choose page" }).focus();
  await press("Enter", ...Array<string>(8).fill("PageDown"), "Enter");
  await expect(lead.getByRole("listitem")).toContainText("Article 119");
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect
    .poll(() => state.writes.at(-1)?.body.fields)
    .toEqual({ lead: "a119", teasers: ["a42", "a199", "a198"] });
});

test("an error copies diagnostics without passwords or file names", async ({ page }) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await openWorkspace(page);
  await page.route("**/api/admin/media?*", (route) =>
    route.fulfill({
      status: 413,
      json: { error: "file is too large" },
      headers: { "X-Request-Id": "req-413", "X-Baddiecore-Version": "9.9.9" },
    }),
  );
  await page.getByRole("button", { name: /^Media/ }).click();
  await page.getByLabel("Files", { exact: true }).setInputFiles({
    name: "casey-passport.png",
    mimeType: "image/png",
    buffer: Buffer.from("\x89PNG\r\n\x1a\n"),
  });
  await expect(page.getByRole("alert")).toContainText("file is too large");

  await page.getByRole("button", { name: "Account", exact: true }).click();
  await page.getByLabel("Current password").fill("wrong-password");
  await page.getByLabel("New password", { exact: true }).fill("new-password");
  await page.getByLabel("Repeat new password").fill("new-password");
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByRole("alert")).toHaveText("current password is incorrect");
  await capture(page, "error-diagnostics");
  await page.getByRole("button", { name: "Copy diagnostics" }).click();
  await expect(page.getByRole("button", { name: "Copied" })).toBeVisible();

  const report = await page.evaluate(() => navigator.clipboard.readText());
  expect(report).toContain("Error: current password is incorrect");
  expect(report).toContain("Screen: Account: change password");
  expect(report).toContain("Role: admin\nSection: account\nUnsaved changes: no");
  expect(report).toMatch(/Admin version: 0\.1\.0 \(\w+ build\)/);
  expect(report).toContain("Server version: 9.9.9");
  expect(report).toMatch(
    /POST \/api\/admin\/media\?filename=…&folder=… -> 413 \(\d+ ms\) \[request req-413\]: file is too large/,
  );
  expect(report).toMatch(
    /POST \/api\/account\/password -> 403 \(\d+ ms\): current password is incorrect\n?$/,
  );
  for (const secret of ["wrong-password", "new-password", "casey-passport", "test-user"])
    expect(report).not.toContain(secret);
});

test("diagnostics name the failed export and the page being edited", async ({ page }) => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const state = await openWorkspace(page);
  await page.route("**/api/admin/package?*", (route) =>
    route.fulfill({ status: 500, json: { error: "export failed" } }),
  );
  await page.getByRole("button", { name: "Export /about/team" }).click();
  const dialog = page.getByRole("dialog", { name: "Export failed" });
  await expect(dialog.getByRole("alert")).toHaveText("export failed");
  await capture(page, "export-failed");
  await dialog.getByRole("button", { name: "Copy diagnostics" }).click();
  let report = await page.evaluate(() => navigator.clipboard.readText());
  expect(report).toContain("Screen: Pages: export package /about/team");
  expect(report).toContain("GET /api/admin/package?path=… -> 500");
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(dialog).toBeHidden();

  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("textbox", { name: "Title *", exact: true }).fill("Changed");
  state.failures.save = true;
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await page.getByRole("button", { name: "Copy diagnostics" }).click();
  report = await page.evaluate(() => navigator.clipboard.readText());
  expect(report).toContain(
    "Role: admin\nSection: pages\nPage ID: home\nPage path: /\nPage revision: 12\nUnsaved changes: yes",
  );
  expect(report).toContain("PUT /api/admin/pages/home -> 409");
  expect(report).not.toContain("Changed");
});

test("preview saves pending edits, then links to the app's preview route", async ({ page }) => {
  const state = await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.getByRole("textbox", { name: "Page title" }).fill("Draft for preview");
  await page.getByRole("button", { name: "Preview in app", exact: true }).click();
  const link = page.getByRole("link", { name: "Open preview ↗" });
  await expect(link).toHaveAttribute(
    "href",
    "https://app.example/api/preview?token=preview-token&slug=%2F",
  );
  expect(state.writes.map((w) => w.url)).toEqual(["/api/admin/pages/home"]);
  expect(state.writes[0].body.title).toBe("Draft for preview");
  await expect(page.getByText("Saved draft · Revision 13", { exact: true })).toBeVisible();
  await capture(page, "preview-link");
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();
  await expect(link).toHaveCount(0);
});

test("editors change the app's own page by working on it, and each change saves itself", async ({
  page,
}) => {
  const data = { ...bootstrap(), app_preview: true, site_url: "https://app.example" };
  data.pages[0].published_revision = data.pages[0].revision;
  data.templates[0].fields = [
    { name: "summary", label: "Summary", kind: "textarea", required: false },
  ];
  const state = await openWorkspace(page, data);
  await expect(page.getByRole("link", { name: "View site" })).toHaveAttribute(
    "href",
    "https://app.example",
  );
  let tokens = 0;
  await page.route("**/api/admin/pages/home/preview?edit=true", (route) =>
    route.fulfill({
      json: {
        token: `token-${++tokens}`,
        expires_at: 1_900_000_000,
        url: `https://app.example/api/preview?token=token-${tokens}&slug=%2F`,
      },
    }),
  );
  // A small app that renders the saved draft, as a real one would.
  await page.route("https://app.example/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.startsWith("/kit/"))
      return route.fulfill({ path: `..${url.pathname}`, contentType: "text/javascript" });
    const components = data.pages[0].components.map(
      ({ id, fields }) =>
        `<section data-baddie-component="${id}"><h2><a href="/services" data-baddie-field="title">${fields.title}</a></h2></section>`,
    );
    return route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><title>App</title>
        <h1 data-baddie-field="title" data-baddie-page>${data.pages[0].title}</h1>
        <p data-baddie-field="summary" data-baddie-page>${data.pages[0].fields?.summary ?? ""}</p>
        ${components.join("")}
        <section data-baddie-component="unknown"><h2>Not on this page</h2></section>
        <button onclick="this.textContent = 'Bought'">Buy</button>
        <div data-baddie-interactive><button onclick="this.textContent = 'Dark'">Light</button></div>
        <script type="module">
          import { startBridge } from "/kit/bridge.js";
          startBridge({ cmsOrigin: "http://127.0.0.1:5173/admin" });
        </script>`,
    });
  });
  const saved = () => state.writes.at(-1)?.body.components as Component[];
  const app = page.frameLocator('iframe[title="Your app\'s preview of this draft"]');
  const tools = app.getByRole("toolbar", { name: "Component" });

  await page.getByRole("button", { name: "Home", exact: true }).click();

  // The app's own buttons do nothing while editing, except those it marks.
  await app.getByRole("button", { name: "Buy" }).click();
  await app.getByRole("button", { name: "Light" }).click();
  await expect(app.getByRole("button", { name: "Dark" })).toBeVisible();
  await expect(app.getByRole("button", { name: "Buy" })).toBeVisible();

  // The page opens on the app. A link's text is edited instead of followed.
  await app.getByRole("link", { name: "A home for your next idea." }).click();
  const canvas = await page.locator("iframe").boundingBox();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Typed on the page");
  await page.keyboard.press("Enter");
  await expect.poll(() => saved()?.[0].fields.title).toBe("Typed on the page");
  await expect(page.getByText("Draft saved")).toBeVisible();
  await expect.poll(() => tokens).toBe(2);
  await expect(app.getByRole("link", { name: "Typed on the page" })).toBeVisible();
  // The bar above now says more, but the page the editor types on has not moved.
  await expect(page.getByText("Published · Newer draft")).toBeVisible();
  expect(await page.locator("iframe").boundingBox()).toEqual(canvas);
  await capture(page, "edit-on-page");

  // The page's own headline and summary are edited in the same way.
  await app.locator("h1").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Front page");
  await expect(page.getByLabel("Page title")).toHaveValue("Front page");
  await app.locator("p").click();
  await page.keyboard.type("What we do");
  await page.keyboard.press("Escape");
  await expect
    .poll(() => state.writes.at(-1)?.body)
    .toMatchObject({ title: "Front page", fields: { summary: "What we do" } });
  await expect(tools.getByRole("button")).toHaveText(["Settings"]);
  await tools.getByRole("button", { name: "Page settings" }).click();
  await expect(page.getByRole("textbox", { name: "Summary" })).toHaveValue("What we do");
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await expect(app.locator("p")).toHaveText("What we do");
  await app.getByRole("link", { name: "Typed on the page" }).click();
  await page.keyboard.press("Escape");

  // Components move within their region, and undo puts them back.
  await tools.getByRole("button", { name: "Move Hero down" }).click();
  await expect.poll(() => saved().map((b) => b.id)).toEqual(["copy", "intro", "note"]);
  await expect(app.locator("[data-baddie-component]").first()).toHaveAttribute(
    "data-baddie-component",
    "copy",
  );
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(() => saved().map((b) => b.id)).toEqual(["intro", "copy", "note"]);
  await expect(page.getByText("Draft saved")).toBeVisible();

  // A component dragged by its name lands beside the component it is dropped on.
  const drag = async (name: string, target: string) => {
    await tools.getByText(name).hover();
    await page.mouse.down();
    const box = (await app.locator(`[data-baddie-component="${target}"]`).boundingBox())!;
    await page.mouse.move(box.x + 20, box.y + box.height - 2, { steps: 4 });
  };
  await expect(app.locator("[data-baddie-component]").first()).toHaveAttribute(
    "data-baddie-component",
    "intro",
  );
  await drag("Hero", "copy");
  await capture(page, "drag-on-page");
  await page.mouse.up();
  await expect.poll(() => saved().map((b) => b.id)).toEqual(["copy", "intro", "note"]);
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(() => saved().map((b) => b.id)).toEqual(["intro", "copy", "note"]);
  await expect(page.getByText("Draft saved")).toBeVisible();

  // An empty required field is not saved, and the editor names it.
  const writes = state.writes.length;
  await app.getByRole("link", { name: "Typed on the page" }).click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await expect(page.getByRole("button", { name: /Not saved.*Title/ })).toBeVisible();
  await page.keyboard.type("Back again");
  await page.keyboard.press("Enter");
  await expect.poll(() => saved()[0].fields.title).toBe("Back again");
  expect(state.writes.slice(writes).map((w) => w.body.components[0].fields.title)).not.toContain(
    "",
  );

  // The same by keyboard: Tab goes from component to component, and Enter edits the text. The
  // page keeps the keyboard when it shows again after a save.
  const component = (id: string) => app.locator(`[data-baddie-component="${id}"]`);
  await expect(page.getByText("Draft saved")).toBeVisible();
  await expect(page.locator("iframe")).toHaveCount(1);
  await expect(component("intro")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(component("copy")).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.type(" by keyboard");
  await page.keyboard.press("Escape");
  await expect.poll(() => saved()[1].fields.title).toMatch(/ by keyboard$/);
  await expect(page.locator("iframe")).toHaveCount(1);
  await expect(component("copy")).toBeFocused();
  await page.keyboard.press("Alt+ArrowUp");
  await expect.poll(() => saved().map((b) => b.id)).toEqual(["copy", "intro", "note"]);
  await expect(component("copy")).toBeFocused();
  await page.keyboard.press("Alt+F10");
  await expect(tools.getByRole("button", { name: "Move Text down" })).toBeFocused();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Delete");
  await expect.poll(() => saved().map((b) => b.id)).toEqual(["intro", "note"]);
  await expect(component("intro")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => saved().length).toBe(3);
  // The dialog starts in its search, with the first component chosen, and the page has the keyboard again after it.
  await expect(page.getByText("Draft saved")).toBeVisible();
  await expect(page.locator("iframe")).toHaveCount(1);
  const addList = page.getByRole("dialog", { name: "Add a component" });
  await page.keyboard.press("+");
  await expect(addList.getByRole("combobox")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(component("intro")).toBeFocused();
  await page.keyboard.press("+");
  await expect(addList.getByRole("combobox")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect.poll(() => saved().length).toBe(4);
  await expect(component(saved()[2].id)).toBeFocused();
  // Typing replaces the label that a new component has as its text.
  await page.keyboard.press("Enter");
  await page.keyboard.type("New here");
  await page.keyboard.press("Escape");
  await expect.poll(() => Object.values(saved()[2].fields)).toContain("New here");
  await page.keyboard.press("ControlOrMeta+z");
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => saved().length).toBe(3);

  // Fields the page does not have, unknown components and other windows change nothing.
  await expect(page.getByText("Draft saved")).toBeVisible();
  const settled = state.writes.length;
  const edit = {
    source: "baddiecore",
    type: "edit",
    component: "copy",
    field: "title",
    value: "x",
  };
  await page.evaluate((message) => window.postMessage(message, "*"), edit);
  await app.locator("body").evaluate((_, message) => {
    window.parent.postMessage({ ...message, field: "constructor" }, "*");
    window.parent.postMessage({ ...message, component: "unknown" }, "*");
  }, edit);
  await page.waitForTimeout(800); // longer than the autosave delay
  expect(state.writes.length).toBe(settled);

  // Once someone saved a newer version, edits stay here instead of failing to save one by one.
  const { revision } = data.pages[0];
  state.activity.draft = { revision: revision + 1, edited_at: 1_800_000_000, edited_by: anna };
  await lookAgain(page);
  await expect(page.getByText(/^Anna saved a newer version/)).toBeVisible();
  await component("intro").click();
  await page.keyboard.press("Alt+ArrowDown");
  await expect(page.getByText("Unsaved changes", { exact: true })).toBeVisible();
  await page.waitForTimeout(800);
  expect(state.writes.length).toBe(settled);
});

test("a component added on the page opens at the first field it cannot do without", async ({
  page,
}) => {
  const data = { ...bootstrap(), app_preview: true };
  data.component_types.push({
    id: "correction",
    name: "Correction",
    description: "",
    renderer: "external",
    fields: [
      { name: "text", label: "Text", kind: "text", required: true },
      { name: "day", label: "Corrected on", kind: "date", required: true },
    ],
  });
  data.templates[0].regions[0].allowed_component_types.push("correction");
  const state = await openWorkspace(page, data);
  await page.route("**/api/admin/pages/home/preview?edit=true", (route) =>
    route.fulfill({ json: { token: "t", expires_at: 1, url: "https://app.example/" } }),
  );
  await page.route("https://app.example/**", (route) =>
    route.fulfill({ contentType: "text/html", body: "<!doctype html><title>App</title>" }),
  );
  const add = async (name: RegExp) => {
    await page.getByRole("button", { name: "+ Add component" }).click();
    await page
      .getByRole("dialog", { name: "Add a component" })
      .getByRole("option", { name })
      .first()
      .click();
  };
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await add(/^Correction/);
  const day = page.getByRole("textbox", { name: "Corrected on *" });
  await expect(day).toBeFocused();
  await expect(page.getByRole("button", { name: /Not saved.*Corrected on/ })).toBeVisible();
  await capture(page, "added-needs-date");
  await day.fill("2026-12-24");
  await expect
    .poll(() => (state.writes.at(-1)?.body.components as Component[] | undefined)?.at(-1)?.fields)
    .toEqual({ text: "Text", day: "2026-12-24" });
  await page.getByRole("button", { name: "Close", exact: true }).click();
  // One that has all it needs leaves the page as it is.
  await add(/^Hero/);
  await expect.poll(() => state.writes.at(-1)?.body.components.length).toBe(5);
  await expect(page.getByRole("button", { name: "Close", exact: true })).toHaveCount(0);
});

test("a site that does not load says why, and loads again when it is fixed", async ({ page }) => {
  const state = await openWorkspace(page, { ...bootstrap(), app_preview: true });
  let broken = true;
  await page.route("**/api/admin/pages/home/preview/check", (route) =>
    route.fulfill({
      json: {
        status: 404,
        error: null,
        redirect: null,
        x_frame_options: null,
        content_security_policy: null,
      },
    }),
  );
  await page.route("**/api/admin/pages/home/preview?edit=true", (route) =>
    route.fulfill({
      json: { token: "t", expires_at: 1_900_000_000, url: "https://app.example/preview?token=t" },
    }),
  );
  await page.route("https://app.example/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.startsWith("/kit/"))
      return route.fulfill({ path: `..${url.pathname}`, contentType: "text/javascript" });
    if (broken) return route.fulfill({ status: 404, contentType: "text/html", body: "No page" });
    return route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><h2 data-baddie-component="copy"><b data-baddie-field="title">Copy</b></h2>
        <script type="module">
          import { startBridge } from "/kit/bridge.js";
          startBridge({ cmsOrigin: "http://127.0.0.1:5173/admin" });
        </script>`,
    });
  });
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const problem = page.getByRole("region", { name: "Preview problem" });
  const app = page.frameLocator('iframe[title="Your app\'s preview of this draft"]');
  await expect(problem.getByRole("alert")).toHaveText(/no preview for this page \(404\)/);
  await expect(problem).toContainText("https://app.example/preview is the site's preview route");
  await expect(page.locator("iframe")).toHaveCount(0);
  await capture(page, "preview-problem");

  broken = false;
  await problem.getByRole("button", { name: "Try again" }).click();
  await app.getByText("Copy").click();
  await expect(problem).toHaveCount(0);

  // A page that breaks later leaves the last working one in place, and the edit is saved.
  broken = true;
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Typed before it broke");
  await page.keyboard.press("Enter");
  await expect(problem).toContainText("the page from before your last change, which is saved");
  await expect(app.getByText("Typed before it broke")).toBeVisible();
  const saved = state.writes.at(-1)!.body.components as Component[];
  expect(saved.find((c) => c.id === "copy")!.fields.title).toBe("Typed before it broke");
});

/** An accordion with two closed, empty sections after the hero, and nothing in the aside. */
function withAccordion(data: Workspace = bootstrap()): Workspace {
  const title = { name: "title", label: "Title", kind: "text" as const, required: true };
  const type = { description: "", renderer: "external" as const, fields: [title] };
  const region = (name: string, ...allowed_component_types: string[]) => [
    { name, allowed_component_types, max_components: 2 },
  ];
  data.component_types.push(
    { ...type, id: "accordion", name: "Accordion", regions: region("sections", "section") },
    { ...type, id: "section", name: "Section", regions: region("content", "text", "callout") },
  );
  data.templates[0].regions[0].allowed_component_types.push("accordion");
  const home = data.pages[0];
  const section = { type_id: "section", region: "sections", parent: "acc" };
  home.components = [
    ...home.components.slice(0, 2),
    { id: "acc", type_id: "accordion", region: "main", fields: { title: "Questions" } },
    { ...section, id: "one", fields: { title: "Prices" } },
    { ...section, id: "two", fields: { title: "Opening hours" } },
  ];
  return data;
}

test("components go into, between and out of the regions of other components on the page", async ({
  page,
}) => {
  const data = { ...withAccordion(), app_preview: true };
  const state = await openWorkspace(page, data);
  let tokens = 0;
  await page.route("**/api/admin/pages/home/preview?edit=true", (route) =>
    route.fulfill({
      json: {
        token: "t",
        expires_at: 1_900_000_000,
        url: `https://app.example/api/preview?token=${++tokens}`,
      },
    }),
  );
  await page.route("https://app.example/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.startsWith("/kit/"))
      return route.fulfill({ path: `..${url.pathname}`, contentType: "text/javascript" });
    const region = (name: string, parent?: string): string =>
      `<div data-baddie-region="${name}">${data.pages[0].components
        .filter((c) => c.region === name && c.parent === parent)
        .map(({ id, type_id, fields }) => {
          const title = `<b data-baddie-field="title">${fields.title}</b>`;
          const inside =
            type_id === "accordion"
              ? title + region("sections", id)
              : type_id === "section"
                ? `<details name="acc"><summary>${title}</summary>${region("content", id)}</details>`
                : `<p style="margin: 16px 0">${title}</p>`;
          return `<section data-baddie-component="${id}">${inside}</section>`;
        })
        .join("")}</div>`;
    return route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><title>App</title>${region("main")}<hr>${region("aside")}
        <script type="module">
          import { startBridge } from "/kit/bridge.js";
          startBridge({ cmsOrigin: "http://127.0.0.1:5173/admin" });
        </script>`,
    });
  });
  const app = page.frameLocator('iframe[title="Your app\'s preview of this draft"]');
  const tools = app.getByRole("toolbar", { name: "Component" });
  const box = (region: string) => app.locator(`[data-baddie-empty$=" ${region}"]`);
  const at = (id: string) => {
    const saved = state.writes.at(-1)?.body.components as Component[] | undefined;
    const component = saved?.find((c) => c.id === id);
    return component && [component.parent, component.region];
  };
  const settled = async () => {
    await expect(page.getByText("Draft saved")).toBeVisible();
    await expect(page.locator("iframe")).toHaveCount(1);
  };
  const undo = async () => {
    await page.getByRole("button", { name: "Undo", exact: true }).click();
    await settled();
  };
  await page.getByRole("button", { name: "Home", exact: true }).click();

  // An empty region of the page takes a component that is dropped on it.
  const drag = async (id: string, name: string) => {
    await app.locator(`[data-baddie-component="${id}"] [data-baddie-field]`).first().click();
    await tools.getByText(`⠿ ${name}`).hover();
    await page.mouse.down();
  };
  const over = async (target: ReturnType<typeof box>) => {
    const { x, y, width, height } = (await target.boundingBox())!;
    await page.mouse.move(x + width / 2, y + height / 2, { steps: 5 });
  };
  await drag("copy", "Text");
  await over(box("aside"));
  await page.mouse.up();
  await expect.poll(() => at("copy")).toEqual([undefined, "aside"]);
  await settled();
  await undo();
  await expect(box("aside")).toBeVisible();

  // Selecting a closed section opens it, and its empty region offers what it allows.
  await app.getByText("Prices").click();
  await box("Section · content").first().click();
  const dialog = page.getByRole("dialog", { name: "Add a component" });
  await expect(dialog.getByRole("option")).toHaveText([/^Text/, /^Callout/]);
  await dialog.getByRole("option", { name: /^Text/ }).click();
  const added = () =>
    (state.writes.at(-1)?.body.components as Component[] | undefined)?.find(
      (c) => c.parent === "one",
    )?.id;
  await expect.poll(added).toBeTruthy();
  const inner = added()!;
  expect(at(inner)).toEqual(["one", "content"]);
  await settled();
  // The page loads with every section closed, so this one was opened to show the new component.
  await expect(app.locator(`[data-baddie-component="${inner}"]`)).toBeVisible();

  // Resting on a closed section while dragging opens it.
  await drag("copy", "Text");
  await over(app.getByText("Opening hours"));
  await expect(box("Section · content")).toBeVisible();
  // Its title counts as inside it too.
  await expect(app.locator(".line.into")).toBeVisible();
  await over(box("Section · content"));
  await capture(page, "drag-into-section");
  await page.mouse.up();
  await expect.poll(() => at("copy")).toEqual(["two", "content"]);
  await settled();

  // Out again, beside the accordion that it fills: that is what the accordion's edge is for.
  await drag("copy", "Text");
  const accordion = (await app.locator('[data-baddie-component="acc"]').boundingBox())!;
  await page.mouse.move(accordion.x + 200, accordion.y + 3, { steps: 5 });
  await page.mouse.up();
  await expect.poll(() => at("copy")).toEqual([undefined, "main"]);
  const order = (state.writes.at(-1)!.body.components as Component[]).filter((c) => !c.parent);
  expect(order.map((c) => c.id)).toEqual(["intro", "copy", "acc"]);
  await settled();

  // The path below the page names what the selection is inside, and selects it.
  await app.getByText("Prices").click();
  const path = page.getByRole("navigation", { name: "Selected component" });
  await expect(path.getByRole("button")).toHaveText(["Accordion", "Section"]);
  await path.getByRole("button", { name: "Accordion" }).click();
  await expect(tools.getByText("⠿ Accordion")).toBeVisible();
  await expect(path).toBeHidden();

  // Removing the accordion, reached from inside it, takes everything in it along.
  await app.getByText("Prices").click();
  await tools.getByRole("button", { name: "Select Accordion, which this is in" }).click();
  await tools.getByRole("button", { name: "Remove Accordion" }).click();
  await expect
    .poll(() => (state.writes.at(-1)!.body.components as Component[]).map((c) => c.id))
    .toEqual(["intro", "copy"]);
  await settled();
  await undo();
  await expect.poll(() => at(inner)).toEqual(["one", "content"]);
});

test("the form shows components inside their parents, and a definition can gain regions", async ({
  page,
}) => {
  // Tall enough to drag across the whole structure without scrolling.
  await page.setViewportSize({ width: 1440, height: 1800 });
  const state = await openWorkspace(page, withAccordion());
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const region = (name: string) => page.getByRole("group", { name, exact: true });
  const sections = region("Accordion · sections");
  await expect(sections.getByText("2/2")).toBeVisible();
  const contents = sections.getByRole("group", { name: "Section · content" });
  await addComponent(contents.nth(1), "Section · content", "Text");
  await contents.nth(1).getByLabel("Title").fill("Open all week");
  await expect(contents.nth(0).getByText("0/2")).toBeVisible();
  // A region that is empty takes a drop, and one that does not allow the component says so.
  await contents.nth(1).getByRole("button", { name: "⠿Text" }).dragTo(contents.nth(0));
  await expect(contents.nth(0).getByText("1/2")).toBeVisible();
  await region("main").getByRole("button", { name: "⠿Hero" }).dragTo(contents.nth(1));
  await expect(page.getByRole("alert")).toContainText("not allowed in Section · content");
  await page.getByRole("button", { name: "Preview", exact: true }).click();
  const preview = page.getByRole("main", { name: "Live preview" });
  await capture(page, "nested-preview");
  await preview.getByRole("heading", { name: "Open all week" }).click();
  await expect(contents.nth(0).getByLabel("Title")).toHaveValue("Open all week");
  await capture(page, "nested-form");
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect.poll(() => state.writes.length).toBe(1);
  const saved = state.writes[0].body.components as Component[];
  expect(saved.at(-1)).toMatchObject({ parent: "one", region: "content", type_id: "text" });

  await page.getByRole("button", { name: "Expand Component types" }).click();
  await page.getByRole("button", { name: "Hero", exact: true }).click();
  await page.getByRole("button", { name: "Add region" }).click();
  await page.getByLabel("Region name").fill("extra");
  await page.getByLabel("Callout", { exact: true }).check();
  await capture(page, "component-type-regions");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect
    .poll(() => state.writes.at(-1)?.body.regions)
    .toEqual([{ name: "extra", allowed_component_types: ["callout"], max_components: 10 }]);
});

/** One teacher that is live with a newer draft, one that never was, and a field for them on pages. */
function withTeachers(data: Workspace = bootstrap()): Workspace {
  data.item_types = [
    {
      id: "teacher",
      name: "Teacher",
      description: "",
      fields: [{ name: "job", label: "Job title", kind: "text", required: true }],
    },
  ];
  const teacher = { type_id: "teacher", fields: { job: "Adviser" } };
  data.items = [
    { ...teacher, id: "mette-1", name: "Mette Holm", revision: 3, published_revision: 2 },
    { ...teacher, id: "jonas-1", name: "Jonas Friis", revision: 1, published_revision: null },
  ];
  data.templates[0].fields = [
    {
      name: "teachers",
      label: "Teachers",
      kind: "items",
      required: false,
      item_types: ["teacher"],
    },
  ];
  return data;
}
/** Answers item requests like the server and records what was sent. */
async function serveItems(page: BrowserPage, data: Workspace) {
  const sent: { path: string; method: string; body?: Record<string, any> }[] = [];
  await page.route("**/api/admin/items**", async (route) => {
    const request = route.request();
    const [, id = "", action] =
      /\/items(?:\/([^/]+))?(?:\/(.+))?$/.exec(new URL(request.url()).pathname) ?? [];
    const body = request.postData() ? request.postDataJSON() : undefined;
    if (request.method() !== "GET")
      sent.push({ path: `${id}/${action ?? ""}`, method: request.method(), body });
    const item = data.items.find((i) => i.id === id)!;
    const save = (value: Item) => {
      data.items = data.items.map((i) => (i.id === value.id ? value : i));
      return route.fulfill({ json: value });
    };
    if (!id) {
      const created = { ...body, id: "new-1", revision: 1, published_revision: null } as Item;
      data.items = [...data.items, created];
      return route.fulfill({ status: 201, json: created });
    }
    if (action === "uses")
      return route.fulfill({
        json: {
          pages: [{ id: "home", title: "Home", slug: "/" }],
          hidden: 1,
          planned: {
            pages: [
              { id: "team", title: "Team", slug: "/about/team", publish_at: 1_900_000_000 },
              { id: "jobs", title: "Jobs", slug: "/about/jobs", publish_at: null },
            ],
            hidden: 0,
          },
        },
      });
    if (action === "history") return route.fulfill({ json: [] });
    if (action === "publish") return save({ ...item, published_revision: item.revision });
    if (action === "unpublish") return save({ ...item, published_revision: null });
    if (body!.revision !== item.revision)
      return route.fulfill({ status: 409, json: { error: "stale revision" } });
    return save({ ...(body as Item), revision: item.revision + 1 });
  });
  return sent;
}

test("publishing a shared item first shows the live pages it changes, and saves pending edits", async ({
  page,
}) => {
  const data = withTeachers();
  await openWorkspace(page, data);
  const sent = await serveItems(page, data);
  await page.getByRole("button", { name: /^Shared content/ }).click();
  await page.getByRole("searchbox", { name: "Search shared items" }).fill("mette");
  await expect(page.getByRole("list", { name: "Shared items" }).getByRole("listitem")).toHaveCount(
    1,
  );
  await page.getByRole("button", { name: /Mette Holm/ }).click();
  const planned = page.getByRole("list", { name: "Planned pages" }).getByRole("listitem");
  await expect(planned).toHaveText([/^Team.*Goes live .*2030/, /^Jobs.*Draft, no date/]);
  await page.getByLabel("Job title").fill("Head of law");
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Publish Mette Holm?" });
  await expect(dialog).toContainText("It changes 2 live pages at once.");
  await expect(dialog).toContainText("1 page you don't have access to");
  expect(sent).toEqual([]);
  await dialog.getByRole("button", { name: "Publish shared item" }).click();
  await expect(dialog).toBeHidden();
  expect(sent.map((s) => s.path)).toEqual(["mette-1/", "mette-1/publish"]);
  expect(sent[0].body?.fields.job).toBe("Head of law");
  expect(sent[1].body?.revision).toBe(4);
  await expect(page.locator('header [data-status="published"]')).toHaveText("Live");
});

test("editors choose, order and create shared items on a page, and learn which are not live", async ({
  page,
}) => {
  const data = withTeachers(bootstrap("editor"));
  const state = await openWorkspace(page, data);
  await serveItems(page, data);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  const field = page.getByRole("group", { name: "Teachers" });
  await field.getByRole("button", { name: "Choose existing" }).click();
  const picker = page.getByRole("dialog", { name: "Choose teachers" });
  for (const name of [/Mette Holm/, /Jonas Friis/])
    await picker.getByRole("option", { name }).click();
  await picker.getByRole("button", { name: "Use 2 shared items" }).click();
  await field.getByRole("button", { name: "Create new" }).click();
  const dialog = page.getByRole("dialog", { name: "New teacher" });
  await dialog.getByLabel("Name").fill("Sara Lind");
  await dialog.getByLabel("Job title").fill("Lawyer");
  await dialog.getByRole("button", { name: "Create draft" }).click();
  await field.getByRole("button", { name: "Move Sara Lind up" }).click();
  await page.getByRole("button", { name: "Save draft" }).click();
  await expect
    .poll(() => state.writes.at(-1)?.body.fields?.teachers)
    .toEqual(["mette-1", "new-1", "jonas-1"]);
  await page.getByRole("button", { name: "Submit for review" }).click();
  const submit = page.getByRole("dialog", { name: /Submit Home/ });
  await expect(submit).toContainText("readers won't see: Jonas Friis, Sara Lind");
  await expect(submit).toContainText("not the newer draft, of: Mette Holm");
});

test("shared text edited on a page saves to the item, not the page, and can be undone", async ({
  page,
}) => {
  const data = { ...withTeachers(), app_preview: true };
  const state = await openWorkspace(page, data);
  const sent = await serveItems(page, data);
  await page.route("https://app.example/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.startsWith("/kit/"))
      return route.fulfill({ path: `..${url.pathname}`, contentType: "text/javascript" });
    const mette = data.items[0];
    return route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><title>App</title>
        <section data-baddie-component="intro"><h2 data-baddie-field="title">${data.pages[0].components[0].fields.title}</h2>
          <div data-baddie-item="${mette.id}"><h3 data-baddie-field="name">${mette.name}</h3><p data-baddie-field="job">${mette.fields.job}</p></div>
        </section>
        <script type="module">
          import { startBridge } from "/kit/bridge.js";
          startBridge({ cmsOrigin: "http://127.0.0.1:5173/admin" });
        </script>`,
    });
  });
  const app = page.frameLocator('iframe[title="Your app\'s preview of this draft"]');
  const preview = page.waitForRequest("**/api/admin/pages/home/preview?edit=true");
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await preview;
  await app.getByText("Adviser").click();
  await expect(app.getByRole("toolbar", { name: "Shared content" })).toContainText(
    "changes show on every page that uses it",
  );
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("Head of law");
  await page.keyboard.press("Enter");
  await expect.poll(() => sent.at(-1)?.body?.fields.job).toBe("Head of law");
  await expect(page.getByText("Draft saved")).toBeVisible();
  await expect(app.getByText("Head of law")).toBeVisible();
  // The page loaded again, and the item is still selected.
  await expect(app.getByRole("button", { name: "Open Mette Holm" })).toBeVisible();

  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(() => data.items[0].fields.job).toBe("Adviser");
  await expect(app.getByText("Adviser")).toBeVisible();
  // The page itself never changed.
  expect(state.writes.filter((w) => w.url.endsWith("/pages/home"))).toEqual([]);
});

test("after publishing, the editor says whether the connected site has heard about it", async ({
  page,
}) => {
  const state = await openWorkspace(page, { ...bootstrap(), site_url: "https://app.example" });
  let delivery = {
    attempts: 0,
    next_attempt_at: 1 as number | null,
    delivered_at: null as number | null,
    error: null as string | null,
  };
  await page.route("**/api/admin/pages/home/delivery", (route) =>
    route.fulfill({
      json: { enabled: true, delivery: { payload: { page_id: "home" }, ...delivery } },
    }),
  );
  // An answered webhook from before is no news.
  delivery = { attempts: 1, next_attempt_at: null, delivered_at: 1_800_000_000, error: null };
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Page title" })).toBeVisible();
  const site = page.getByText(/your site/i);
  await expect(site).toHaveCount(0);

  const publish = async () => {
    await page.getByRole("button", { name: "Publish", exact: true }).click();
    await page.getByRole("button", { name: "Publish page" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  };
  delivery = { attempts: 0, next_attempt_at: 1, delivered_at: null, error: null };
  await publish();
  await expect(site).toHaveText("On its way: telling your site…");
  // The CMS cannot see the site rebuild, so it never says that the change is live there.
  delivery = { attempts: 1, next_attempt_at: null, delivered_at: 1_800_000_000, error: null };
  await expect(site).toHaveText(/your site was told at .* may still be rebuilding/);

  delivery = { attempts: 10, next_attempt_at: null, delivered_at: null, error: "HTTP 503" };
  await publish();
  const problem = page.getByRole("status").filter({ hasText: "does not know about" });
  await expect(problem).toContainText("The webhook failed: HTTP 503. The CMS has stopped trying.");
  await capture(page, "site-not-told");
  await problem.getByRole("button", { name: "Open webhooks" }).click();
  await expect(page.getByRole("heading", { name: "Webhooks" })).toBeVisible();
  expect(state.writes.filter((w) => w.url.endsWith("/publish"))).toHaveLength(2);
});

test("admins see recent webhook deliveries and which ones are failing", async ({ page }) => {
  await openWorkspace(page);
  await page.getByRole("button", { name: "Webhooks", exact: true }).click();
  await expect(page.getByText("https://app.example/api/revalidate")).toBeVisible();
  const rows = page.getByRole("list", { name: "Recent deliveries" }).getByRole("listitem");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText("page.unpublished");
  await expect(rows.nth(0)).toContainText("/news, /old-news");
  await expect(rows.nth(0)).toContainText("HTTP 503 after 3 attempts. Retrying");
  await expect(rows.nth(1)).toContainText("Delivered");
  await capture(page, "webhook-log");
  await page.getByLabel("Outcome").selectOption("Retrying");
  await expect(rows).toHaveCount(1);
  await page.getByLabel("Event type").selectOption("page.published");
  await expect(rows).toHaveText(["No matching deliveries."]);
});

test("a new page takes its address from the title, and its template and values from its section", async ({
  page,
}) => {
  await page.clock.setFixedTime("2026-12-24T23:30:00");
  const data = bootstrap("editor");
  data.templates.push({
    ...data.templates[0],
    id: "article",
    name: "Article",
    fields: [
      { name: "date", label: "Date", kind: "date", required: true, default: "today" },
      { name: "genre", label: "Genre", kind: "text", required: false, default: "News" },
      { name: "teaser", label: "Teaser", kind: "textarea", required: false },
    ],
  });
  data.access.paths = ["/about"];
  const team = data.pages.find((p) => p.slug === "/about/team")!;
  const article = { ...team, template_id: "article" };
  data.pages.push(
    { ...article, id: "a1", title: "One", slug: "/about/team/one" },
    { ...article, id: "a2", title: "Two", slug: "/about/team/loen" },
  );
  const state = await openWorkspace(page, data);
  await page.getByRole("button", { name: "New page", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "New page" });
  const segment = dialog.getByRole("textbox", { name: "URL segment" });
  await dialog.getByRole("textbox", { name: "Title" }).fill("Løn");
  await expect(segment).toHaveValue("loen");
  await dialog.getByLabel("Parent").selectOption("/about/team");
  await expect(dialog.getByLabel("Parent")).toHaveValue("/about/team");
  // The section has a page there already, and holds articles.
  await expect(segment).toHaveValue("loen-2");
  await expect(dialog.getByLabel("Template")).toHaveValue("article");
  await expect(dialog.getByLabel("Date *")).toHaveValue("2026-12-24");
  // A typed address stays when the title changes, until it is emptied.
  await segment.fill("pay");
  await dialog.getByRole("textbox", { name: "Title" }).fill("Løn på vej");
  await expect(segment).toHaveValue("pay");
  await segment.fill("");
  await segment.blur();
  await expect(segment).toHaveValue("loen-paa-vej");
  await dialog.getByRole("button", { name: "Create page", exact: true }).click();
  await expect(dialog).toBeHidden();
  expect(state.writes.find((w) => w.url === "/api/admin/pages")?.body).toEqual({
    title: "Løn på vej",
    slug: "/about/team/loen-paa-vej",
    template_id: "article",
    fields: { date: "2026-12-24", genre: "News" },
  });
  // The next page starts in the same section.
  await page.getByRole("button", { name: "Work queue" }).click();
  await page.getByRole("button", { name: "New page", exact: true }).click();
  await expect(dialog.getByLabel("Parent")).toHaveValue("/about/team");
});

test("templates define page fields that editors fill in and save with the draft", async ({
  page,
}) => {
  const data = bootstrap();
  data.templates[0].fields = [
    { name: "date", label: "Date", kind: "date", required: true },
    { name: "teaser", label: "Teaser", kind: "textarea", required: false },
    { name: "sort_order", label: "Sort order", kind: "number", required: false },
  ];
  const state = await openWorkspace(page, data);
  // A new page asks only for the template's required page fields.
  await page.getByRole("button", { name: "New page", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox", { name: "Title", exact: true }).fill("Nyheder");
  await dialog.getByRole("textbox", { name: "URL segment", exact: true }).fill("news");
  await expect(dialog.getByRole("textbox", { name: "Teaser" })).toHaveCount(0);
  await dialog.getByLabel("Date *").fill("2026-12-19");
  await capture(page, "new-page-required-fields");
  await dialog.getByRole("button", { name: "Create page", exact: true }).click();
  await expect(dialog).toBeHidden();
  expect(state.writes.find((w) => w.url === "/api/admin/pages")?.body).toEqual({
    title: "Nyheder",
    slug: "/news",
    template_id: "landing",
    fields: { date: "2026-12-19" },
  });

  await page.getByRole("button", { name: "Team", exact: true }).click();
  await page.getByRole("textbox", { name: "Teaser", exact: true }).fill("Mød holdet bag sitet");
  await page.getByRole("spinbutton", { name: "Sort order", exact: true }).fill("3");
  await capture(page, "page-fields");
  await page.getByRole("button", { name: "Save draft", exact: true }).click();
  await expect(page.getByText("Saved draft · Revision 5", { exact: true })).toBeVisible();
  expect(state.writes.find((w) => w.url === "/api/admin/pages/team")?.body.fields).toEqual({
    teaser: "Mød holdet bag sitet",
    sort_order: 3,
  });

  await page.getByRole("button", { name: "Templates", exact: true }).click();
  await page.getByRole("textbox", { name: "Name", exact: true }).fill("Article");
  const pageFields = page.getByRole("group", { name: "Page fields", exact: true });
  await pageFields.getByRole("button", { name: "Add field", exact: true }).click();
  await pageFields.getByRole("textbox", { name: "Label", exact: true }).fill("Date");
  await expect(pageFields.getByText("Key: date")).toBeVisible();
  await pageFields.getByRole("combobox", { name: "Type", exact: true }).selectOption("date");
  await expect(page.getByRole("complementary", { name: "Structure preview" })).toContainText(
    "Date · date",
  );
  await pageFields.getByRole("button", { name: "Add field", exact: true }).click();
  await pageFields.getByRole("textbox", { name: "Label", exact: true }).last().fill("Picture");
  await pageFields
    .getByRole("combobox", { name: "Type", exact: true })
    .last()
    .selectOption("media");
  await pageFields.getByText("Display size: as large as it fits").click();
  const width = pageFields.getByRole("spinbutton", { name: "Width in pixels", exact: true });
  await width.fill("800");
  await pageFields.getByRole("spinbutton", { name: "Height in pixels", exact: true }).fill("450");
  // Emptying the width to type another keeps the height.
  await width.clear();
  await width.pressSequentially("1200");
  await expect(pageFields.getByText("Display size: 1200 × 450 px, cropped")).toBeVisible();
  await capture(page, "template-page-fields");
  await page.getByRole("button", { name: "Save template", exact: true }).first().click();
  const saved = state.writes.find((w) => w.url === "/api/admin/templates");
  expect(saved?.body.fields).toEqual([
    { name: "date", label: "Date", kind: "date", required: false },
    {
      name: "picture",
      label: "Picture",
      kind: "media",
      required: false,
      display_size: { width: 1200, height: 450 },
    },
  ]);
});

test("a save rejected while publishing closes the dialog and shows the fields to correct", async ({
  page,
}) => {
  await openWorkspace(page);
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await page.route("**/api/admin/pages/home", (route) =>
    route.fulfill({ status: 400, json: { error: "field title is required" } }),
  );
  await page.getByRole("textbox", { name: "Title *", exact: true }).clear();
  await showPreview(page);
  await page.getByRole("button", { name: "Publish", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Save and publish" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("group", { name: "Fields to correct" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Content", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

test("a member approves an agent, choosing what it may do and where the sign-in goes", async ({
  page,
}) => {
  const answers: Record<string, unknown>[] = [];
  await page.route("**/api/admin/agents/client?*", (route) =>
    route.fulfill({
      json: { name: "Claude", local: false, host: "claude.example", member: "casey" },
    }),
  );
  await page.route("**/api/admin/agents/approve", (route) => {
    answers.push(route.request().postDataJSON());
    return route.fulfill({ json: { redirect_url: "/admin/connect?returned=1#done" } });
  });
  const query = { client_id: "abc", redirect_uri: "https://claude.example/cb", state: "s" };
  await page.goto(`/admin/connect?${new URLSearchParams(query)}`);
  await expect(
    page.getByRole("heading", { name: "Let claude.example work as you?" }),
  ).toBeVisible();
  await expect(page.getByText("It calls itself Claude.")).toBeVisible();
  await expect(page.getByText("Signed in as casey.")).toBeVisible();
  await expect(page.getByText("The sign-in goes to claude.example.")).toBeVisible();
  await expect(page.getByRole("radio", { name: "Read only" })).toBeChecked();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("heading", { name: "Cancelled" })).toBeVisible();
  await expect(page).toHaveURL(/client_id=abc/);
  expect(answers).toEqual([]);

  await page.reload();
  await page.getByRole("button", { name: "Allow" }).click();
  await expect.poll(() => answers).toEqual([{ ...query, approve: true, write: false }]);
  await page.waitForURL("**/admin/connect?returned=1#done");
});

test("members see how to connect an agent, create a token once and disconnect", async ({
  page,
}) => {
  const agents = [
    {
      id: "a1",
      member_id: "admin",
      name: "Codex",
      kind: "sign_in",
      write: true,
      created_at: 1_790_000_000,
      expires_at: 1_792_592_000,
      last_used_at: null,
    },
  ];
  const { writes } = await openWorkspace(page);
  await page.route("**/api/admin/agents**", (route) => {
    const request = route.request();
    if (request.method() === "DELETE") {
      const id = new URL(request.url()).pathname.split("/").at(-1);
      agents.splice(
        agents.findIndex((agent) => agent.id === id),
        1,
      );
      return route.fulfill({ status: 204 });
    }
    if (request.method() === "POST") {
      writes.push({ url: "/api/admin/agents", body: request.postDataJSON() });
      agents.push({ ...agents[0], id: "t", name: "CI", kind: "token" });
      return route.fulfill({ status: 201, json: { id: "t", token: "secret", expires_at: 1 } });
    }
    return route.fulfill({ json: { url: "https://cms.example/mcp", agents } });
  });
  await page.getByRole("button", { name: "Account", exact: true }).click();
  // Opening the address in a browser shows nothing useful, so it is never a link.
  await expect(page.getByText("https://cms.example/mcp", { exact: true })).toBeVisible();
  await expect(page.locator('a[href="https://cms.example/mcp"]')).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Open Claude" })).toHaveAttribute(
    "href",
    /connectorUrl=https%3A%2F%2Fcms\.example%2Fmcp/,
  );
  await page.getByRole("button", { name: "Claude Code" }).click();
  await expect(
    page.getByText("claude mcp add --transport http baddiecore https://cms.example/mcp"),
  ).toBeVisible();

  await page.getByLabel("Token name").fill("CI");
  await page.getByRole("combobox", { name: "Access" }).selectOption("write");
  await page.getByRole("button", { name: "Create token" }).click();
  await expect(page.getByRole("status").filter({ hasText: "secret" })).toBeVisible();
  expect(writes.at(-1)?.body).toEqual({ name: "CI", write: true, days: 30 });

  page.on("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "Disconnect CI" }).click();
  await expect(page.getByText("secret")).toHaveCount(0);
  await page.getByRole("button", { name: "Disconnect Codex" }).click();
  await expect(page.getByText("None yet.")).toBeVisible();
});

/** Signed out, with a provider set up. Going to it ends at a blank page. */
async function signedOut(page: BrowserPage) {
  const departures: string[] = [];
  await page.route("**/api/**", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === "/api/auth/config")
      return route.fulfill({
        json: { method: "password", single_sign_on: "Sign in with Microsoft" },
      });
    if (url.pathname === "/api/login") {
      departures.push(url.pathname + url.search);
      return route.fulfill({ contentType: "text/html", body: "<title>Provider</title>" });
    }
    return route.fulfill({ status: 401, json: { error: "authentication required" } });
  });
  return departures;
}

test("single sign-on comes first, and a password stays within reach", async ({ page }) => {
  const departures = await signedOut(page);
  await page.goto("/admin");
  await expect(page.getByLabel("Password")).toHaveCount(0);
  await page.getByRole("button", { name: "Use a password" }).click();
  await expect(page.getByLabel("Username")).toBeVisible();
  await page.getByRole("button", { name: "Sign in with Microsoft instead" }).click();
  await page.getByRole("button", { name: "Sign in with Microsoft", exact: true }).click();
  await expect(page).toHaveTitle("Provider");
  expect(departures).toEqual(["/api/login"]);
});

test("a failed single sign-on says what to do next", async ({ page }) => {
  const departures = await signedOut(page);
  for (const [code, message] of [
    ["provider", /not working right now.*use a password/],
    ["attempt", /took too long or was already used/],
    ["access", /no access here/],
  ] as const) {
    await page.goto(`/admin?auth_error=${code}`);
    await expect(page.getByRole("alert")).toContainText(message);
  }
  // Trying the same account again would fail the same way.
  await page.getByRole("button", { name: "Sign in with Microsoft" }).click();
  await expect(page).toHaveTitle("Provider");
  expect(departures).toEqual(["/api/login?switch"]);
});

test("signing in from a link to a page returns to that page", async ({ page }) => {
  await signedOut(page);
  await page.goto("/admin/pages/team?component=intro");
  await page.getByRole("button", { name: "Sign in with Microsoft" }).click();
  await expect(page).toHaveTitle("Provider");
  await page.goto("/admin");
  await expect(page).toHaveURL(/\/admin\/pages\/team\?component=intro$/);
});

test("signing in for an agent returns to its approval page", async ({ page }) => {
  await signedOut(page);
  await page.goto("/admin/connect?client_id=abc&state=s%20t");
  await page.getByRole("button", { name: "Sign in with Microsoft" }).click();
  await expect(page).toHaveTitle("Provider");
  // The first attempt fails; the second one still knows where to go.
  await page.goto("/admin?auth_error=attempt");
  await page.getByRole("button", { name: "Sign in with Microsoft" }).click();
  await expect(page).toHaveTitle("Provider");
  await page.goto("/admin");
  await expect(page).toHaveURL(/\/admin\/connect\?client_id=abc&state=s%20t$/);
  // Only once: the next visit is a visit to the admin.
  await page.goto("/admin");
  await expect(page.getByRole("button", { name: "Sign in with Microsoft" })).toBeVisible();
  await expect(page).toHaveURL(/\/admin$/);

  // Someone who gives up on the agent and signs in to the admin later stays in the admin.
  await page.goto("/admin/connect?client_id=abc");
  await page.getByRole("button", { name: "Sign in with Microsoft" }).click();
  await expect(page).toHaveTitle("Provider");
  await page.evaluate(() => history.replaceState(null, "", "/admin?auth_error=attempt"));
  await page.reload();
  await page.evaluate(() => history.replaceState(null, "", "/admin"));
  await page.getByRole("button", { name: "Sign in with Microsoft" }).click();
  await expect(page).toHaveTitle("Provider");
  await page.goto("/admin");
  await expect(page.getByRole("button", { name: "Sign in with Microsoft" })).toBeVisible();
  await expect(page).toHaveURL(/\/admin$/);
});

test("the provider decides a signed-on member's role and its own groups", async ({ page }) => {
  await openWorkspace(page);
  await page.route("**/api/auth/config", (route) =>
    route.fulfill({ json: { method: "password", single_sign_on: "Sign in with Microsoft" } }),
  );
  const member = { name: "", role: "editor", paths: [], groups: [] };
  const company = {
    revision: 4,
    members: [
      ...organization.members,
      { ...member, id: "anna@company.example", name: "Anna Holm", groups: ["news"] },
      { ...member, id: "bo@company.example", name: "Bo Lund" },
    ],
    groups: [
      { id: "news", name: "News", paths: ["/news"], provider_group: "news-desk" },
      { id: "events", name: "Events", paths: ["/events"] },
    ],
    single_sign_on: [
      { id: "anna@company.example", confirmed_at: 1_798_000_000 },
      { id: "bo@company.example", confirmed_at: null },
    ],
  };
  const saved: Record<string, any>[] = [];
  await page.route("**/api/admin/organization", (route) => {
    if (route.request().method() === "PUT") saved.push(route.request().postDataJSON());
    return route.fulfill({ json: company });
  });
  await page.goto("/admin");
  await page.getByRole("button", { name: "Organization" }).click();
  await expect(
    page.getByText("bo@company.example · editor · single sign-on, no access"),
  ).toBeVisible();
  await page.getByText("anna@company.example · editor").click();
  const anna = page.locator("details[open] form");
  await expect(anna.getByLabel("Role")).toBeDisabled();
  await expect(anna.getByLabel("News")).toBeDisabled();
  await expect(anna.getByLabel(/password/i)).toHaveCount(0);
  await anna.getByLabel("Events").check();
  await anna.getByRole("button", { name: "Save member" }).click();
  await expect.poll(() => saved.length).toBe(1);
  // What the form shows but cannot change is still sent back unchanged.
  expect(saved[0].members.at(-1)).toEqual({ ...company.members[1], groups: ["events", "news"] });
});
