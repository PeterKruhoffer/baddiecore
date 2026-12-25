import { Shell } from "../components/Shell";
import { Page } from "../components/Components";
import { cmsUrl, getContent, loadExtras } from "../lib/cms";

export async function getServerSideProps({ params, res, resolvedUrl }) {
  const slug = `/${(params.slug ?? []).join("/")}`;
  const content = await getContent(slug);
  if (!content) return { notFound: true };
  if (content.page.slug !== slug) {
    // An old address. A page may move back, so browsers must ask again.
    res.setHeader("Cache-Control", "no-cache");
    const at = resolvedUrl.indexOf("?");
    return { redirect: { destination: content.page.slug + (at < 0 ? "" : resolvedUrl.slice(at)), permanent: true } };
  }
  return { props: { content, cmsUrl, ...(await loadExtras(content)) } };
}

export default function Published(props) {
  return (
    <Shell {...props}>
      <Page {...props} />
    </Shell>
  );
}
