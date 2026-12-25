// The published page at this address. It is read from the CMS on each request, so a publish
// shows at once. See docs/headless.md#show-a-publish-on-your-site for the other way.
import { cache } from "react";
import type { Metadata } from "next";
import { notFound, permanentRedirect } from "next/navigation";
import { seo } from "@baddiecore/kit/fields";
import { fetchPage } from "@baddiecore/kit/server";
import { Page } from "../../components/Components";
import { cms, siteUrl } from "../../lib/cms";

type Props = PageProps<"/[[...path]]">;

// The page and its metadata share one request.
const load = cache((slug: string) => fetchPage({ ...cms, slug }));
const slugOf = async ({ params }: Props) => `/${((await params).path ?? []).join("/")}`;

export async function generateMetadata(props: Props): Promise<Metadata> {
  const content = await load(await slugOf(props));
  if (!content) return { title: "Page not found" };
  const { title, description, canonical, image } = seo(content, { cmsUrl: cms.cmsUrl, siteUrl });
  return {
    title,
    description,
    alternates: { canonical },
    openGraph: { title, description, url: canonical, images: image ? { url: image.src, alt: image.alt } : undefined },
  };
}

export default async function Published(props: Props) {
  const slug = await slugOf(props);
  const content = await load(slug);
  if (!content) notFound();
  // A route alias. Keep the query, which can hold campaign tags.
  if (content.page.slug !== slug) {
    const query = new URLSearchParams(
      Object.entries(await props.searchParams).flatMap(([name, values]) =>
        [values ?? []].flat().map((value) => [name, value]),
      ),
    );
    permanentRedirect(content.page.slug + (query.size ? `?${query}` : ""));
  }
  return <Page content={content} cmsUrl={cms.cmsUrl} />;
}
