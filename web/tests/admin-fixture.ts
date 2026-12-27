import { test as base } from "@playwright/test";
import type { Bootstrap, Page, Role } from "../src/types";

export { expect } from "@playwright/test";

// Solid's dev build reports misuse such as [STRICT_READ_UNTRACKED] as a console warning
// and keeps running, so the bug only shows up later as stale UI. Fail the test instead.
// Error-severity diagnostics already arrive as console errors. Timing advisories such as
// HOT_SCOPE_TIME and SILENT_HOLD are left out because they depend on machine speed.
const solidWarnings =
  /^\[(STRICT_READ_UNTRACKED|UNTRACKED_READ_AFTER_AWAIT|FLUSH_IN_EFFECT_CALLBACK|PENDING_ASYNC_FORBIDDEN_SCOPE|RUN_WITH_DISPOSED_OWNER|UNSTABLE_LIST_IDENTITY)\]/;

export const test = base.extend<{ consoleProblems: void }>({
  consoleProblems: [
    async ({ page }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
      page.on("console", (message) => {
        const text = message.text();
        // Chrome logs every 4xx/5xx response; tests mock those on purpose.
        if (text.startsWith("Failed to load resource:")) return;
        if (message.type() === "error" || solidWarnings.test(text))
          problems.push(`console.${message.type()}: ${text}`);
      });
      await use();
      base.expect(problems, "console errors and Solid dev diagnostics").toEqual([]);
    },
    { auto: true },
  ],
});

// Browser tests intercept the API. No server credentials or database are used.
/** What the mocked server holds: the admin's data with every page in full. */
export type Workspace = Omit<Bootstrap, "pages"> & { pages: Page[] };
export function bootstrap(role: Role = "admin"): Workspace {
  const component_types: Bootstrap["component_types"] = [
    {
      id: "hero",
      name: "Hero",
      description: "Opening content",
      renderer: "hero",
      fields: [
        { name: "eyebrow", label: "Eyebrow", kind: "text", required: false },
        { name: "title", label: "Title", kind: "text", required: true },
        { name: "body", label: "Body", kind: "textarea", required: false },
        { name: "button_label", label: "Button label", kind: "text", required: false },
        { name: "button_url", label: "Button URL", kind: "url", required: false },
      ],
    },
    {
      id: "text",
      name: "Text",
      description: "Page copy",
      renderer: "text",
      fields: [
        { name: "title", label: "Title", kind: "text", required: false },
        { name: "body", label: "Body", kind: "textarea", required: false },
      ],
    },
    {
      id: "callout",
      name: "Callout",
      description: "Call to action",
      renderer: "callout",
      fields: [],
    },
    { id: "cards", name: "Cards", description: "One card per line", renderer: "cards", fields: [] },
  ];
  const templates = [
    {
      id: "landing",
      name: "Landing page",
      description: "Main and aside",
      regions: [
        { name: "main", allowed_component_types: ["hero", "text", "cards"], max_components: 8 },
        { name: "aside", allowed_component_types: ["text", "callout"], max_components: 2 },
      ],
    },
  ];
  const pages: Page[] = [
    {
      id: "home",
      title: "Home",
      slug: "/",
      aliases: [],
      seo: { title: "", description: "", image: null },
      fields: {},
      audience: "public",
      template_id: "landing",
      revision: 12,
      published_revision: 11,
      components: [
        {
          id: "intro",
          type_id: "hero",
          region: "main",
          fields: {
            eyebrow: "INDEPENDENT BY DESIGN",
            title: "A home for your next idea.",
            body: "Build, edit and publish with a CMS you own.",
            button_label: "Explore our work",
            button_url: "/services",
          },
        },
        {
          id: "copy",
          type_id: "text",
          region: "main",
          fields: { title: "Built around your content.", body: "Your pages, your server." },
        },
        {
          id: "note",
          type_id: "text",
          region: "aside",
          fields: { title: "A separate region", body: "Keep this component in aside." },
        },
      ],
    },
    {
      id: "team",
      title: "Team",
      slug: "/about/team",
      aliases: [],
      seo: { title: "", description: "", image: null },
      fields: {},
      audience: "public",
      template_id: "landing",
      revision: 4,
      published_revision: null,
      components: [
        {
          id: "team-copy",
          type_id: "text",
          region: "main",
          fields: { title: "Meet the team", body: "Small team, clear ideas." },
        },
      ],
    },
  ];
  return {
    pages,
    edits: [],
    templates,
    component_types,
    item_types: [],
    items: [],
    item_reviews: [],
    definition_revisions: { "templates/landing": "landing-1", "component-types/hero": "hero-1" },
    access: { id: "test-user", role, paths: ["/"] },
    schedules: [],
    expiries: [],
    media: [],
    app_preview: false,
    site_url: "/",
    has_password: true,
    previously_published: ["home"],
    live_for_members: [],
    live_groups: {},
    personalized: [],
    member_groups: { revision: 0, groups: [] },
    reviews: pages.map((page) => ({
      id: page.id,
      submission_id: `submission-${page.id}`,
      submitted_by: "Editor 1",
      status: "submitted",
      message: "",
      feedback: "",
      reviewed_by: null,
      content: {
        page: structuredClone(page),
        template: structuredClone(templates[0]),
        component_types: structuredClone(component_types),
        media: [],
        links: [],
        items: [],
      },
    })),
  };
}
