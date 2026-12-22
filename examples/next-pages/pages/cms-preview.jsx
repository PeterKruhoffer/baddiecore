// Set BADDIE_PREVIEW_URL on the CMS to https://<this app>/cms-preview.
import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview, previewHeaders } from "@baddiecore/kit/server";
import { Components } from "../components/Components";

export async function getServerSideProps({ query, res }) {
  const cmsUrl = process.env.CMS_URL;
  const content = await fetchPreview({
    cmsUrl,
    key: process.env.BADDIE_CONTENT_API_KEY,
    token: String(query.token ?? ""),
  });
  if (!content) return { notFound: true };
  for (const [name, value] of Object.entries(previewHeaders(cmsUrl))) res.setHeader(name, value);
  return { props: { content, cmsUrl } };
}

export default function Preview({ content, cmsUrl }) {
  return (
    <main>
      <BaddieBridge cmsOrigin={cmsUrl} />
      <Components content={content} cmsUrl={cmsUrl} />
    </main>
  );
}
