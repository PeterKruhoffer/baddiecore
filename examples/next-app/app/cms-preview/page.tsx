// The draft an editor works on. Set BADDIE_PREVIEW_URL on the CMS to https://<this app>/cms-preview.
// next.config.mjs adds the preview headers. What it renders stays
// server components; only BaddieBridge runs in the browser.
import { notFound } from "next/navigation";
import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview } from "@baddiecore/kit/server";
import { Page } from "../../components/Components";
import { cms } from "../../lib/cms";

export default async function Preview({ searchParams }: PageProps<"/cms-preview">) {
  const { token } = await searchParams;
  const content = await fetchPreview({ ...cms, token: String(token ?? "") });
  if (!content) notFound();
  return (
    <>
      <BaddieBridge cmsOrigin={cms.cmsUrl} />
      <Page content={content} cmsUrl={cms.cmsUrl} />
    </>
  );
}
