// Set BADDIE_PREVIEW_URL on the CMS to https://<this app>/cms-preview.
import { createFileRoute, notFound } from "@tanstack/react-router";
import { createServerFn } from "@tanstack/react-start";
import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview, previewHeaders } from "@baddiecore/kit/server";
import { Components } from "../components/Components";

// Runs only on the server, so the content key never reaches the browser.
const loadPreview = createServerFn({ method: "GET" })
  .validator((token: string) => token)
  .handler(async ({ data: token }) => {
    const cmsUrl = process.env.CMS_URL!;
    const key = process.env.BADDIE_CONTENT_API_KEY!;
    const content = await fetchPreview({ cmsUrl, key, token });
    if (!content) throw notFound();
    return { content, cmsUrl };
  });

export const Route = createFileRoute("/cms-preview")({
  validateSearch: (search: Record<string, unknown>) => ({ token: String(search.token ?? "") }),
  loaderDeps: ({ search }) => ({ token: search.token }),
  loader: ({ deps }) => loadPreview({ data: deps.token }),
  headers: ({ loaderData }) => (loaderData ? previewHeaders(loaderData.cmsUrl) : {}),
  component: Preview,
});

function Preview() {
  const { content, cmsUrl } = Route.useLoaderData();
  return (
    <main>
      <BaddieBridge cmsOrigin={cmsUrl} />
      <Components content={content} cmsUrl={cmsUrl} />
    </main>
  );
}
