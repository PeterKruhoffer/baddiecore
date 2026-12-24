import Link from "next/link";
import { Fragment } from "react";
import { sharedItems } from "@baddiecore/kit/fields";

const GENRES = { nyhed: "Nyhed", reportage: "Reportage", interview: "Interview", portraet: "Portræt", analyse: "Analyse", guide: "Guide", debat: "Debat", klumme: "Klumme", brevkasse: "Brevkasse" };
const format = new Intl.DateTimeFormat("da-DK", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
export const date = (value) => (value ? format.format(new Date(`${value}T00:00:00Z`)) : "");

/** A teaser. Its text belongs to another page, so editors change it there. */
export function Card({ card, cmsUrl, look }) {
  const [author] = card.skribenter;
  const picture = look === "debat" ? author?.foto : card.billede;
  const shown = picture && !["tekst", "overskrifter"].includes(look);
  return (
    <article className={`card card-${look}`}>
      {shown && <img src={`${cmsUrl}/media/${picture}`} alt={look === "debat" ? "" : card.alt} loading={look === "top" ? undefined : "lazy"} />}
      <div>
        <p className="kicker">{look === "debat" && author ? author.navn : GENRES[card.genre]}</p>
        <h3><Link href={card.slug}>{card.title}</Link></h3>
        {["top", "stor", "liste", "kort"].includes(look) && <p className="summary">{card.manchet}</p>}
        {look !== "overskrifter" && <p className="meta"><time dateTime={card.dato}>{date(card.dato)}</time></p>}
      </div>
    </article>
  );
}

// The headline, summary and picture are the page's own fields. The kit can mark only fields of
// components and shared items, so editors change these under Page fields instead of here.
export function ArticleHead({ page, content, cmsUrl }) {
  const { genre, manchet, dato, opdateret, billede, fotograf, laesetid } = page.fields;
  const picture = content.media.find(({ id }) => id === billede);
  const authors = sharedItems(page, "skribenter", content.items);
  const topics = sharedItems(page, "emner", content.items);
  const [series] = sharedItems(page, "serie", content.items);
  return (
    <header className="article-head">
      <p className="kicker">{GENRES[genre]}{series && <> · Serie: {series.fields.name}</>}</p>
      <h1>{page.title}</h1>
      <p className="standfirst">{manchet}</p>
      <p className="byline">
        {authors.length > 0 && <span>Af {authors.map((a, i) => <Fragment key={a.id}>{i > 0 && " og "}<Link href={`/skribent/${a.id}`}>{a.fields.name}</Link></Fragment>)}</span>}
        <span><time dateTime={dato}>{date(dato)}</time>{opdateret && ` (opdateret ${date(opdateret)})`}</span>
        {laesetid && <span>{laesetid} min.</span>}
      </p>
      {picture && <figure><img src={`${cmsUrl}/media/${billede}`} alt={picture.alt} />{fotograf && <figcaption>{fotograf}</figcaption>}</figure>}
      {topics.length > 0 && <ul className="topics">{topics.map((t) => <li key={t.id}><Link href={`/emne/${t.id}`}>{t.fields.name}</Link></li>)}</ul>}
    </header>
  );
}

export const StandardHead = ({ page }) => (
  <header className="section-head"><h1>{page.title}</h1>{page.fields.manchet && <p>{page.fields.manchet}</p>}</header>
);
export const IssueHead = ({ page }) => <header className="section-head"><h1>{page.title}</h1></header>;
