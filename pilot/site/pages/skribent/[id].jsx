import { Listing } from "../../components/Listing";
import { cmsUrl, getItem, listArticles, loadLayout } from "../../lib/cms";

export async function getServerSideProps({ params, query }) {
  const item = await getItem("skribent", params.id);
  if (!item) return { notFound: true };
  const page = Math.max(1, parseInt(query.side, 10) || 1);
  const [list, layout] = await Promise.all([
    listArticles({ skribenter: params.id, limit: 20, offset: (page - 1) * 20 }),
    loadLayout(),
  ]);
  const intro = item.fields.titel ?? "";
  return { props: { ...list, title: item.name, intro, page, size: 20, path: `/skribent/${params.id}`, cmsUrl, layout } };
}

export default Listing;
