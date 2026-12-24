import { Listing } from "../components/Listing";
import { cmsUrl, loadLayout, searchArticles } from "../lib/cms";

export async function getServerSideProps({ query }) {
  const q = String(query.q ?? "").trim().slice(0, 200);
  const page = Math.max(1, parseInt(query.side, 10) || 1);
  const [list, layout] = await Promise.all([searchArticles(q, (page - 1) * 20, 20), loadLayout()]);
  return { props: { ...list, q, title: q ? `Søgning: ${q}` : "Søg", intro: "", page, size: 20, path: "/soeg", query: { q }, cmsUrl, layout } };
}

export default function Search({ q, ...props }) {
  return (
    <Listing {...props}>
      <form className="search" action="/soeg"><input type="search" name="q" defaultValue={q} aria-label="Søg i artikler" /><button className="button">Søg</button></form>
    </Listing>
  );
}
