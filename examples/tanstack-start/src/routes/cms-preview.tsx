// The draft an editor works on. Set BADDIE_PREVIEW_URL on the CMS to https://<this app>/cms-preview.
import { createFileRoute, notFound } from "@tanstack/react-router";
import { createServerFn } from "@tanstack/react-start";
import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview, previewHeaders } from "@baddiecore/kit/server";
import { Page } from "../components/Components";
import { cms } from "../lib/cms.server";

// Runs only on the server, so the content key never reaches the browser.
const loadPreview = createServerFn({ method: "GET" })
  .validator((token: string) => token)
  .handler(async ({ data: token }) => {
    const content = await fetchPreview({ ...cms, token });
    if (!content) throw notFound();
    return { content, cmsUrl: cms.cmsUrl, headers: previewHeaders(cms.cmsUrl) };
  });

export const Route = createFileRoute("/cms-preview")({
  validateSearch: (search: Record<string, unknown>) => ({ token: String(search.token ?? "") }),
  loaderDeps: ({ search }) => ({ token: search.token }),
  loader: ({ deps }) => loadPreview({ data: deps.token }),
  headers: ({ loaderData }) => loaderData?.headers ?? {},
  component: Preview,
});

function Preview() {
  const { content, cmsUrl } = Route.useLoaderData();
  return (
    <>
      <BaddieBridge cmsOrigin={cmsUrl} />
      <Page content={content} cmsUrl={cmsUrl} />
    </>
  );
}
