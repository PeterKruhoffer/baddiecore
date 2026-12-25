// The draft an editor works on. Set BADDIE_PREVIEW_URL on the CMS to https://<this app>/cms-preview.
import type { GetServerSideProps, InferGetServerSidePropsType } from "next";
import { BaddieBridge } from "@baddiecore/kit/react";
import { fetchPreview, previewHeaders, type Content } from "@baddiecore/kit/server";
import { Page } from "../components/Components";
import { Layout } from "../components/Layout";
import { cms, fetchMenu, type Menu } from "../lib/cms";

type Props = { content: Content; cmsUrl: string; menu: Menu };

export const getServerSideProps = (async ({ query, res }) => {
  const [content, menu] = await Promise.all([
    fetchPreview({ ...cms, token: String(query.token ?? "") }),
    fetchMenu(),
  ]);
  if (!content) return { notFound: true };
  for (const [name, value] of Object.entries(previewHeaders(cms.cmsUrl))) res.setHeader(name, value);
  return { props: { content, cmsUrl: cms.cmsUrl, menu } };
}) satisfies GetServerSideProps<Props>;

export default function Preview({
  content,
  cmsUrl,
  menu,
}: InferGetServerSidePropsType<typeof getServerSideProps>) {
  return (
    <Layout menu={menu}>
      <BaddieBridge cmsOrigin={cmsUrl} />
      <Page content={content} cmsUrl={cmsUrl} />
    </Layout>
  );
}
