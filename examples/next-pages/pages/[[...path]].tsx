// The published page at this address. It is read from the CMS on each request, so a publish
// shows at once. See docs/headless.md#show-a-publish-on-your-site for the other way.
import type { GetServerSideProps, InferGetServerSidePropsType } from "next";
import Head from "next/head";
import { seo } from "@baddiecore/kit/fields";
import { fetchPage, type Content } from "@baddiecore/kit/server";
import { Page } from "../components/Components";
import { Layout } from "../components/Layout";
import { cms, fetchMenu, siteUrl, type Menu } from "../lib/cms";

type Props = { content: Content; cmsUrl: string; menu: Menu; head: ReturnType<typeof seo> };

export const getServerSideProps = (async ({ params, resolvedUrl }) => {
  const slug = `/${[params?.path ?? []].flat().join("/")}`;
  const [content, menu] = await Promise.all([fetchPage({ ...cms, slug }), fetchMenu()]);
  if (!content) return { notFound: true };
  if (content.page.slug !== slug) {
    // A route alias. Keep the query, which can hold campaign tags.
    const { search } = new URL(resolvedUrl, siteUrl);
    return { redirect: { destination: content.page.slug + search, permanent: true } };
  }
  const { cmsUrl } = cms;
  return { props: { content, cmsUrl, menu, head: seo(content, { cmsUrl, siteUrl }) } };
}) satisfies GetServerSideProps<Props>;

export default function Published({
  content,
  cmsUrl,
  menu,
  head,
}: InferGetServerSidePropsType<typeof getServerSideProps>) {
  return (
    <Layout menu={menu}>
      <Head>
        <title>{head.title}</title>
        <link rel="canonical" href={head.canonical} />
        <meta property="og:title" content={head.title} />
        <meta property="og:url" content={head.canonical} />
        {head.description && <meta name="description" content={head.description} />}
        {head.description && <meta property="og:description" content={head.description} />}
        {head.image && <meta property="og:image" content={head.image.src} />}
        {head.image && <meta property="og:image:alt" content={head.image.alt} />}
      </Head>
      <Page content={content} cmsUrl={cmsUrl} />
    </Layout>
  );
}
