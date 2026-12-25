// The published page at this address. It is read from the CMS on each request, so a publish
// shows at once. See docs/headless.md#show-a-publish-on-your-site for the other way.
import { createFileRoute, notFound, redirect } from "@tanstack/react-router";
import { createServerFn } from "@tanstack/react-start";
import { seo } from "@baddiecore/kit/fields";
import { fetchPage } from "@baddiecore/kit/server";
import { Page } from "../components/Components";
import { cms, siteUrl } from "../lib/cms.server";

// Runs only on the server, so the content key never reaches the browser.
const loadPage = createServerFn({ method: "GET" })
  .validator((slug: string) => slug)
  .handler(async ({ data: slug }) => {
    const { cmsUrl } = cms;
    const content = await fetchPage({ ...cms, slug });
    return content && { content, cmsUrl, head: seo(content, { cmsUrl, siteUrl }) };
  });

export const Route = createFileRoute("/$")({
  loader: async ({ params, location }) => {
    const slug = `/${params._splat ?? ""}`;
    const page = await loadPage({ data: slug });
    if (!page) throw notFound();
    // A route alias. Keep the query, which can hold campaign tags. Browsers would keep the
    // redirect for good, but an editor can move the page back.
    const live = page.content.page.slug;
    if (live !== slug)
      throw redirect({
        href: live + location.searchStr,
        statusCode: 301,
        headers: { "Cache-Control": "no-cache" },
      });
    return page;
  },
  head: ({ loaderData }) => {
    if (!loaderData) return { meta: [{ title: "Page not found" }] };
    const { title, description, canonical, image } = loaderData.head;
    return {
      links: [{ rel: "canonical", href: canonical }],
      meta: [
        { title },
        { property: "og:title", content: title },
        { property: "og:url", content: canonical },
        ...(description
          ? [
              { name: "description", content: description },
              { property: "og:description", content: description },
            ]
          : []),
        ...(image
          ? [
              { property: "og:image", content: image.src },
              { property: "og:image:alt", content: image.alt },
            ]
          : []),
      ],
    };
  },
  component: Published,
});

function Published() {
  const { content, cmsUrl } = Route.useLoaderData();
  return <Page content={content} cmsUrl={cmsUrl} />;
}
