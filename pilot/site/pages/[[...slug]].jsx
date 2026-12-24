import { Shell } from "../components/Shell";
import { Page } from "../components/Components";
import { cmsUrl, getContent, loadExtras, pageIndex } from "../lib/cms";

export async function getServerSideProps({ params }) {
  const slug = `/${(params.slug ?? []).join("/")}`;
  const content = await getContent(slug);
  if (content) return { props: { content, cmsUrl, ...(await loadExtras(content)) } };
  // The page list leaves out aliases, so a moved page's old address can only be found by
  // reading pages in full. See FINDINGS.md.
  await pageIndex();
  return { notFound: true };
}

export default function Published(props) {
  return (
    <Shell {...props}>
      <Page {...props} />
    </Shell>
  );
}
