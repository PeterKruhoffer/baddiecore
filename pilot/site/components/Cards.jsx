import Link from "next/link";
import { Fragment } from "react";
import { pageSource, sharedItems } from "@baddiecore/kit/fields";
import { Image, Text } from "@baddiecore/kit/react";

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

export function ArticleHead({ page, content, cmsUrl, preview }) {
  const { genre, dato, opdateret, billede, fotograf, laesetid } = page.fields;
  const source = pageSource(content);
  const authors = sharedItems(page, "skribenter", content.items);
  const topics = sharedItems(page, "emner", content.items);
  const [series] = sharedItems(page, "serie", content.items);
  return (
    <header className="article-head">
      <p className="kicker">{GENRES[genre]}{series && <> · Serie: {series.fields.name}</>}</p>
      <Text as="h1" source={source} field="title" />
      <Text as="p" className="standfirst" source={source} field="manchet" />
      <p className="byline">
        {authors.length > 0 && <span>Af {authors.map((a, i) => <Fragment key={a.id}>{i > 0 && " og "}<Link href={`/skribent/${a.id}`}>{a.fields.name}</Link></Fragment>)}</span>}
        <span><time dateTime={dato}>{date(dato)}</time>{opdateret && ` (opdateret ${date(opdateret)})`}</span>
        {laesetid && <span>{laesetid} min.</span>}
      </p>
      <figure hidden={!billede && !preview}><Image source={source} field="billede" media={content.media} cmsUrl={cmsUrl} />{fotograf && <Text as="figcaption" source={source} field="fotograf" />}</figure>
      {topics.length > 0 && <ul className="topics">{topics.map((t) => <li key={t.id}><Link href={`/emne/${t.id}`}>{t.fields.name}</Link></li>)}</ul>}
    </header>
  );
}

export const StandardHead = ({ content }) => (
  <header className="section-head"><Text as="h1" source={pageSource(content)} field="title" /><Text as="p" source={pageSource(content)} field="manchet" /></header>
);
export const IssueHead = ({ content }) => <header className="section-head"><Text as="h1" source={pageSource(content)} field="title" /></header>;
