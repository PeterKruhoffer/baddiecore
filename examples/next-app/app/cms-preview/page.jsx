// Set BADDIE_PREVIEW_URL on the CMS to https://<this app>/cms-preview.
// next.config.mjs adds the preview headers. Blocks and their components stay
// server components; only BaddieBridge runs in the browser.
import { notFound } from "next/navigation";
import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview } from "@baddiecore/kit/server";
import { Blocks } from "../../components/Blocks";

export const dynamic = "force-dynamic";

export default async function Preview({ searchParams }) {
  const { token } = await searchParams;
  const content = await fetchPreview({
    cmsUrl: process.env.CMS_URL,
    key: process.env.BADDIE_CONTENT_API_KEY,
    token: String(token ?? ""),
  });
  if (!content) notFound();
  return (
    <main>
      <BaddieBridge cmsOrigin={process.env.CMS_URL} />
      <Blocks content={content} cmsUrl={process.env.CMS_URL} />
    </main>
  );
}
