// The published page at this address, read from the CMS on each request.
import { cache } from "react";
import { notFound } from "next/navigation";
import { Page } from "../../components/Components";

export const dynamic = "force-dynamic";

// The page and its metadata share one request.
const fetchPage = cache(async (slug) => {
  const url = new URL("/api/headless/content", process.env.CMS_URL);
  url.searchParams.set("slug", slug);
  const response = await fetch(url, {
    headers: { Authorization: `Bearer ${process.env.BADDIE_CONTENT_API_KEY}` },
  });
  // The CMS answers 400 for an address no page can have, such as /favicon.ico.
  if (response.status === 404 || response.status === 400) return null;
  if (!response.ok) throw new Error(`Baddiecore returned ${response.status} for ${slug}`);
  return response.json();
});

const slugOf = async (params) => `/${((await params).path ?? []).join("/")}`;

export async function generateMetadata({ params }) {
  const page = (await fetchPage(await slugOf(params)))?.page;
  return { title: page?.seo.title || page?.title, description: page?.seo.description || undefined };
}

export default async function Published({ params }) {
  const content = await fetchPage(await slugOf(params));
  if (!content) notFound();
  return (
    <main>
      <Page content={content} cmsUrl={process.env.CMS_URL} />
    </main>
  );
}
