import { type Page as BrowserPage, type Route } from "@playwright/test";
import { bootstrap, expect, test } from "./admin-fixture";

/** Opens a public address where `answer` decides what the content API says about it. */
async function visit(page: BrowserPage, answer: (route: Route) => Promise<void>, own404 = false) {
  const { pages, templates, component_types } = bootstrap();
  await page.route("**/api/content?**", async (route) => {
    if (new URL(route.request().url()).searchParams.get("slug") !== "/404") return answer(route);
    if (!own404) return route.fulfill({ status: 404, json: { error: "not found" } });
    const component = {
      id: "lost",
      type_id: "hero",
      region: "main",
      fields: { title: "We lost it" },
    };
    await route.fulfill({
      json: {
        page: { ...pages[0], slug: "/404", components: [component] },
        template: templates[0],
        component_types,
        media: [],
        links: [],
        items: [],
      },
    });
  });
  await page.goto("/somewhere");
}

const status = (status: number) => (route: Route) =>
  route.fulfill({ status, json: { error: "internal detail" } });

test("a missing page shows the site's own 404 page, or else a plain one", async ({ page }) => {
  // 400 is the answer for an address that no page can have.
  for (const missing of [404, 400]) {
    await visit(page, status(missing), true);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("We lost it");
    await page.unrouteAll();
    await visit(page, status(missing));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Page not found");
    await page.unrouteAll();
  }
});

test("a failure is not called a missing page, and keeps the server's text private", async ({
  page,
}) => {
  const failures = [
    { answer: status(500), heading: "The page could not be shown" },
    { answer: status(403), heading: "The page could not be shown" },
    { answer: (route: Route) => route.abort(), heading: "The site could not be reached" },
  ];
  for (const { answer, heading } of failures) {
    await visit(page, answer, true);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(heading);
    await expect(page.getByRole("main")).not.toContainText(/404|internal detail/);
    await page.unrouteAll();
  }
});
