import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview, previewHeaders } from "@baddiecore/kit/server";
import { Shell } from "../components/Shell";
import { Page } from "../components/Components";
import { cmsKey, cmsUrl, loadExtras } from "../lib/cms";

export async function getServerSideProps({ query, res }) {
  const token = String(query.token ?? "");
  const content = await fetchPreview({ cmsUrl: process.env.CMS_INTERNAL_URL, key: cmsKey, token });
  if (!content) return { notFound: true };
  for (const [name, value] of Object.entries(previewHeaders(cmsUrl))) res.setHeader(name, value);
  return { props: { content, cmsUrl, preview: true, ...(await loadExtras(content, token)) } };
}

export default function Preview(props) {
  return (
    <Shell {...props}>
      <BaddieBridge cmsOrigin={props.cmsUrl} />
      <Page {...props} />
    </Shell>
  );
}
