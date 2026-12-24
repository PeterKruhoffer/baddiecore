import { Shell } from "../components/Shell";
import { Page } from "../components/Components";
import { cmsUrl, getContent, loadExtras } from "../lib/cms";

export async function getServerSideProps({ params }) {
  const slug = `/${(params.slug ?? []).join("/")}`;
  const content = await getContent(slug);
  if (content) return { props: { content, cmsUrl, ...(await loadExtras(content)) } };
  // An old address (alias) ends here too: the CMS has no lookup for it. See FINDINGS.md.
  return { notFound: true };
}

export default function Published(props) {
  return (
    <Shell {...props}>
      <Page {...props} />
    </Shell>
  );
}
