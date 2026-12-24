import Link from "next/link";
import { Card } from "./Cards";
import { Shell } from "./Shell";

/** A paged list of articles, for topics, authors and search. */
export function Listing({ title, intro, cards, total, page, size, path, query = {}, cmsUrl, layout, children }) {
  const to = (n) => ({ pathname: path, query: { ...query, side: n } });
  return (
    <Shell layout={layout} cmsUrl={cmsUrl} title={title} description={intro}>
      <main className="page" id="indhold">
        <header className="section-head"><h1>{title}</h1>{intro && <p>{intro}</p>}</header>
        {children}
        <p className="muted">{total === 1 ? "1 artikel" : `${total} artikler`}</p>
        <div className="cards cards-liste">{cards.map((card) => <Card key={card.id} card={card} cmsUrl={cmsUrl} look="liste" />)}</div>
        {total > size && (
          <nav className="pager" aria-label="Sider">
            {page > 1 && <Link href={to(page - 1)}>Nyere</Link>}
            <span>Side {page} af {Math.ceil(total / size)}</span>
            {page * size < total && <Link href={to(page + 1)}>Ældre</Link>}
          </nav>
        )}
      </main>
    </Shell>
  );
}
