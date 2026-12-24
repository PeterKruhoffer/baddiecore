// One renderer per component type. Text, RichText, Image and File make a field editable on the page.
import Link from "next/link";
import { useEffect, useRef, useState } from "react";
import { componentAttributes, groupEntries, region, sharedItems } from "@baddiecore/kit/fields";
import { BaddieComponent, File, Image, Region, RichText, SharedItem, Text } from "@baddiecore/kit/react";
import { ArticleHead, Card, date, IssueHead, StandardHead } from "./Cards";

const Heading = ({ component, as = "h2" }) => (
  <Text as={as} className="block-title" source={component} field="overskrift" />
);
const Picture = ({ source, field = "billede", content, cmsUrl, media = content.media, ...props }) => (
  <Image source={source} field={field} media={media} cmsUrl={cmsUrl} loading="lazy" {...props} />
);
const Caption = ({ source }) => (
  <figcaption>
    <Text source={source} field="billedtekst" /> <Text className="credit" source={source} field="fotograf" />
  </figcaption>
);
/** Editors get a message where visitors see nothing. */
const Hint = ({ preview, children }) => (preview ? <p className="hint">{children}</p> : null);

const picked = (component, cards) =>
  groupEntries(component, "artikler").flatMap((entry) => {
    const card = cards[entry.fields.side];
    return card ? [{ ...card, title: entry.fields.anden_overskrift || card.title }] : [];
  });
const Picked = ({ component, cards, cmsUrl, preview, look }) => {
  const list = picked(component, cards);
  return list.length ? (
    <div className={`cards cards-${look}`}>
      {list.map((card) => <Card key={card.id} card={card} cmsUrl={cmsUrl} look={look} />)}
    </div>
  ) : (
    <Hint preview={preview}>Vælg udgivne artikler under Settings.</Hint>
  );
};

function Gallery({ component, ...page }) {
  const track = useRef(null);
  const turn = (by) => track.current.scrollBy({ left: by * track.current.clientWidth, behavior: "smooth" });
  return (
    <section className="gallery wide">
      <header>
        <Heading component={component} />
        <span data-baddie-interactive>
          <button type="button" onClick={() => turn(-1)} aria-label="Forrige billede">←</button>
          <button type="button" onClick={() => turn(1)} aria-label="Næste billede">→</button>
        </span>
      </header>
      <div className="track" ref={track}>
        {groupEntries(component, "billeder").map((entry) => (
          <figure key={entry.path}><Picture source={entry} {...page} /><Caption source={entry} /></figure>
        ))}
      </div>
    </section>
  );
}

function Tabs({ component, ...page }) {
  const { components, attributes } = region(page.content, "faner", component);
  const [open, setOpen] = useState(0);
  const root = useRef(null);
  useEffect(() => {
    const element = root.current;
    // The editor asks for a tab to show when something in it is selected.
    const reveal = (event) => {
      const index = components.findIndex(({ id }) => event.target.closest(`[data-baddie-component="${id}"]`));
      if (index >= 0) setOpen(index);
    };
    element.addEventListener("baddie-reveal", reveal);
    return () => element.removeEventListener("baddie-reveal", reveal);
  });
  return (
    <section className="tabs" ref={root}>
      <Heading component={component} />
      <div role="tablist" data-baddie-interactive>
        {components.map((tab, i) => (
          <button key={tab.id} id={`fane-${tab.id}`} type="button" role="tab" aria-selected={i === open} aria-controls={`panel-${tab.id}`} onClick={() => setOpen(i)}>
            {tab.fields.titel}
          </button>
        ))}
      </div>
      <div {...attributes}>
        {components.map((tab, i) => (
          <div key={tab.id} id={`panel-${tab.id}`} role="tabpanel" aria-labelledby={`fane-${tab.id}`} hidden={i !== open} {...componentAttributes(tab)}>
            {page.preview && <Text as="p" className="tab-name" source={tab} field="titel" />}
            <Components {...page} region="indhold" parent={tab} />
          </div>
        ))}
      </div>
    </section>
  );
}

const renderers = {
  broedtekst: ({ component, cmsUrl }) => <RichText className="prose" source={component} field="tekst" cmsUrl={cmsUrl} />,
  mellemrubrik: ({ component }) => <Text as="h2" className="subhead" source={component} field="tekst" />,
  billede: ({ component, ...page }) => (
    <figure className={{ bred: "wide", fuld: "full" }[component.fields.bredde]}>
      <Picture source={component} {...page} /><Caption source={component} />
    </figure>
  ),
  galleri: Gallery,
  citat: ({ component }) => (
    <blockquote className="quote">
      <Text as="p" source={component} field="citat" />
      <footer><Text source={component} field="navn" /> <Text className="muted" source={component} field="titel" /></footer>
    </blockquote>
  ),
  portraetcitat: ({ component, ...page }) => (
    <blockquote className="quote quote-portrait">
      <Picture source={component} field="foto" {...page} />
      <div>
        <Text as="p" source={component} field="citat" />
        <footer><Text source={component} field="navn" /> <Text className="muted" source={component} field="titel" /></footer>
      </div>
    </blockquote>
  ),
  fakta: ({ component, cmsUrl }) => (
    <aside className={`fact tone-${component.fields.farve || "papir"}`}>
      <Text as="h3" source={component} field="overskrift" />
      <RichText className="prose" source={component} field="tekst" cmsUrl={cmsUrl} />
    </aside>
  ),
  "delt-fakta": ({ component, content, cmsUrl, preview }) => {
    const [box] = sharedItems(component, "faktaboks", content.items);
    if (!box) return <Hint preview={preview}>Faktaboksen er ikke udgivet, eller ingen er valgt.</Hint>;
    return (
      <SharedItem item={box}>
        <aside className="fact tone-groen">
          <Text as="h3" source={box} field="name" />
          <RichText className="prose" source={box} field="tekst" cmsUrl={cmsUrl} />
          <p className="source">
            <Text source={box} field="kilde" /> {box.fields.opdateret && `Opdateret ${date(box.fields.opdateret)}`}
          </p>
        </aside>
      </SharedItem>
    );
  },
  noegletal: ({ component }) => (
    <section className="figures wide">
      <Heading component={component} />
      <dl>{groupEntries(component, "tal").map((entry) => (
        <div key={entry.path}><Text as="dt" source={entry} field="tal" /><Text as="dd" source={entry} field="forklaring" /></div>
      ))}</dl>
      <Text as="p" className="source" source={component} field="kilde" />
    </section>
  ),
  tabel: ({ component }) => {
    const [head, ...rows] = groupEntries(component, "raekker");
    const columns = ["a", "b", "c", "d"].filter((c) => [head, ...rows].some((row) => row?.fields[c]));
    return (
      <section className="table">
        <Heading component={component} />
        <div className="scroll"><table>
          {head && <thead><tr>{columns.map((c) => <th key={c} scope="col"><Text source={head} field={c} /></th>)}</tr></thead>}
          <tbody>{rows.map((row) => <tr key={row.path}>{columns.map((c) => <td key={c}><Text source={row} field={c} /></td>)}</tr>)}</tbody>
        </table></div>
        <Text as="p" className="source" source={component} field="kilde" />
      </section>
    );
  },
  tidslinje: ({ component }) => (
    <section className="timeline">
      <Heading component={component} />
      <ol>{groupEntries(component, "punkter").map((entry) => (
        <li key={entry.path}>
          <Text className="when" source={entry} field="tid" />
          <div><Text as="h3" source={entry} field="titel" /><Text as="p" source={entry} field="tekst" /></div>
        </li>
      ))}</ol>
    </section>
  ),
  raadliste: ({ component }) => (
    <section className="advice">
      <Heading component={component} />
      <ol>{groupEntries(component, "raad").map((entry) => (
        <li key={entry.path}><Text as="h3" source={entry} field="titel" /><Text as="p" source={entry} field="tekst" /></li>
      ))}</ol>
    </section>
  ),
  spoergsmaal: ({ component }) => (
    <section className="qa">
      <Heading component={component} />
      {groupEntries(component, "svar").map((entry) => (
        <div key={entry.path}><Text as="h3" source={entry} field="spoergsmaal" /><Text as="p" source={entry} field="svar" /></div>
      ))}
    </section>
  ),
  "laes-ogsaa": ({ component, cards, preview }) => {
    const card = cards[component.fields.side];
    if (!card) return <Hint preview={preview}>Artiklen er ikke udgivet endnu.</Hint>;
    return <p className="read-also"><span>{component.fields.etiket || "Læs også"}</span> <Link href={card.slug}>{card.title}</Link></p>;
  },
  relaterede: (props) => <section className="wide"><Heading component={props.component} /><Picked {...props} look="lille" /></section>,
  download: ({ component, content, cmsUrl }) => (
    <aside className="download">
      <div><Text as="h3" source={component} field="titel" /><Text as="p" source={component} field="tekst" /></div>
      <File className="button" source={component} field="fil" media={content.media} cmsUrl={cmsUrl}>Hent PDF</File>
    </aside>
  ),
  video: ({ component, ...page }) => (
    <figure className="wide video">
      <a href={component.fields.link}><Picture source={component} field="stillbillede" {...page} /><span className="button">Se videoen</span></a>
      <figcaption><Text source={component} field="billedtekst" /></figcaption>
    </figure>
  ),
  lyd: ({ component }) => (
    <aside className="audio">
      <a className="button" href={component.fields.link}>Lyt</a>
      <Text as="h3" source={component} field="titel" /><Text className="muted" source={component} field="varighed" />
    </aside>
  ),
  skribentboks: ({ component, content, cmsUrl }) => <People people={sharedItems(component, "skribenter", content.items)} cmsUrl={cmsUrl} bio />,
  rettelse: ({ component }) => (
    <aside className="correction"><strong>Rettelse {date(component.fields.dato)}</strong> <Text source={component} field="tekst" /></aside>
  ),
  harmonika: ({ component, ...page }) => (
    <section className="accordion"><Heading component={component} /><Components {...page} region="punkter" parent={component} /></section>
  ),
  "harmonika-punkt": ({ component, ...page }) => (
    <details>
      <summary><Text source={component} field="titel" /></summary>
      <Components {...page} region="indhold" parent={component} />
    </details>
  ),
  faner: Tabs,
  "to-spalter": ({ component, ...page }) => (
    <div className={`columns wide columns-${component.fields.fordeling || "lige"}`}>
      <Components {...page} region="venstre" parent={component} />
      <Components {...page} region="hoejre" parent={component} />
    </div>
  ),

  tophistorie: ({ component, cards, cmsUrl, preview }) => {
    const card = cards[component.fields.side];
    if (!card) return <Hint preview={preview}>Vælg en udgivet artikel under Settings.</Hint>;
    const { anden_overskrift, anden_manchet, farve } = component.fields;
    return (
      <div className={`lead-story tone-${farve || "blaek"}`}>
        <Card card={{ ...card, title: anden_overskrift || card.title, manchet: anden_manchet || card.manchet }} cmsUrl={cmsUrl} look="top" />
      </div>
    );
  },
  teaserraekke: (props) => <section><Heading component={props.component} /><Picked {...props} look={props.component.fields.stoerrelse || "stor"} /></section>,
  seneste: ({ component, lists, cmsUrl, preview }) => {
    const look = component.fields.visning || "kort";
    const list = lists[component.id] ?? [];
    return (
      <section>
        <Heading component={component} />
        {!list.length && <Hint preview={preview}>Ingen udgivne artikler passer til valgene.</Hint>}
        <div className={`cards cards-${look}`}>{list.map((card) => <Card key={card.id} card={card} cmsUrl={cmsUrl} look={look} />)}</div>
      </section>
    );
  },
  temabaand: (props) => (
    <section className={`band tone-${props.component.fields.farve || "gul"}`}>
      <header><Heading component={props.component} /><Text as="p" source={props.component} field="tekst" /></header>
      <Picked {...props} look="stor" />
    </section>
  ),
  debatliste: ({ component, lists, cmsUrl }) => (
    <section>
      <Heading component={component} />
      <div className="cards cards-debat">{(lists[component.id] ?? []).map((card) => <Card key={card.id} card={card} cmsUrl={cmsUrl} look="debat" />)}</div>
    </section>
  ),
  udgavevisning: ({ component, content, lists, cmsUrl, issueSlugs, preview }) => {
    const [issue] = sharedItems(component, "udgave", content.items);
    if (!issue) return <Hint preview={preview}>Udgaven er ikke udgivet, eller ingen er valgt.</Hint>;
    const slug = issueSlugs[issue.id];
    const onIssuePage = slug === content.page.slug;
    const list = (lists[component.id] ?? []).slice(0, onIssuePage ? undefined : 5);
    return (
      <section className="issue">
        <SharedItem item={issue}><Image source={issue} field="forside" media={issue.media} cmsUrl={cmsUrl} loading="lazy" /></SharedItem>
        <div>
          <SharedItem item={issue}><Text as="h2" className="block-title" source={issue} field="name" /><Text as="p" className="theme" source={issue} field="tema" /></SharedItem>
          <Text as="p" source={component} field="tekst" />
          <ul>{list.map((card) => <li key={card.id}><Link href={card.slug}>{card.title}</Link></li>)}</ul>
          {slug && !onIssuePage && <Link className="button" href={slug}>Se hele udgaven</Link>}
          <SharedItem item={issue}><File source={issue} field="pdf" media={issue.media} cmsUrl={cmsUrl}>Hent magasinet som PDF</File></SharedItem>
        </div>
      </section>
    );
  },
  udgavearkiv: ({ component, lists, cmsUrl, issueSlugs }) => (
    <section>
      <Heading component={component} />
      <ul className="archive">{(lists[component.id] ?? []).map((issue) => {
        const cover = issue.fields.forside && <img src={`${cmsUrl}/media/${issue.fields.forside}`} alt="" loading="lazy" />;
        const label = <><strong>{issue.name}</strong><span>{issue.fields.tema}</span></>;
        const slug = issueSlugs[issue.id];
        return <li key={issue.id}>{slug ? <Link href={slug}>{cover}{label}</Link> : <>{cover}{label}</>}</li>;
      })}</ul>
    </section>
  ),
  kampagneboks: ({ component, content, cmsUrl, preview }) => {
    const [ad] = sharedItems(component, "kampagne", content.items);
    if (!ad) return <Hint preview={preview}>Kampagnen er ikke udgivet, eller ingen er valgt.</Hint>;
    return (
      <SharedItem item={ad}>
        <aside className={`campaign tone-${ad.fields.farve || "gul"}`}>
          <Image source={ad} field="billede" media={ad.media} cmsUrl={cmsUrl} loading="lazy" />
          <div>
            <Text as="h2" source={ad} field="overskrift" /><Text as="p" source={ad} field="tekst" />
            <Text as="a" className="button" href={ad.fields.link || undefined} source={ad} field="knap" />
          </div>
        </aside>
      </SharedItem>
    );
  },
  emneliste: ({ component, content, lists }) => {
    const chosen = sharedItems(component, "emner", content.items).map(({ id, fields }) => ({ id, name: fields.name }));
    const list = chosen.length ? chosen : (lists[component.id] ?? []);
    return <section><Heading component={component} /><ul className="topics">{list.map(({ id, name }) => <li key={id}><Link href={`/emne/${id}`}>{name}</Link></li>)}</ul></section>;
  },
  skribentliste: ({ component, content, lists, cmsUrl }) => {
    const chosen = sharedItems(component, "skribenter", content.items);
    const all = (lists[component.id] ?? []).map((a) => ({ id: a.id, media: a.media, fields: { name: a.name, ...a.fields } }));
    return <section><Heading component={component} /><People people={chosen.length ? chosen : all} cmsUrl={cmsUrl} /></section>;
  },
  linkliste: ({ component, content }) => (
    <section>
      <Heading component={component} />
      <ul className="links">{groupEntries(component, "links").map((entry) => {
        const target = content.links.find(({ id }) => id === entry.fields.side)?.slug ?? entry.fields.link;
        return <li key={entry.path}><Text as={target ? "a" : "span"} href={target || undefined} source={entry} field="tekst" /></li>;
      })}</ul>
    </section>
  ),
  nyhedsbrev: ({ component }) => (
    <aside className="newsletter tone-groen">
      <div><Text as="h2" source={component} field="overskrift" /><Text as="p" source={component} field="tekst" /></div>
      <form onSubmit={(event) => event.preventDefault()}>
        <input type="email" aria-label="E-mail" placeholder="Din e-mail" /><Text as="button" className="button" source={component} field="knap" />
      </form>
    </aside>
  ),
  soegefelt: ({ component }) => (
    <section><Heading component={component} />
      <form className="search" action="/soeg"><input type="search" name="q" aria-label="Søg i artikler" placeholder={component.fields.pladsholder || "Søg i alle artikler"} /><button className="button">Søg</button></form>
    </section>
  ),
  sektionshoved: ({ component }) => (
    <header className="section-head"><Text as="h1" source={component} field="overskrift" /><Text as="p" source={component} field="tekst" /></header>
  ),
};

function People({ people, cmsUrl, bio }) {
  return (
    <div className={bio ? "bios" : "people"}>
      {people.map((person) => (
        <SharedItem key={person.id} item={person}>
          <div className="person">
            <Image source={person} field="foto" media={person.media} cmsUrl={cmsUrl} loading="lazy" />
            <div>
              <h3><Link href={`/skribent/${person.id}`}><Text source={person} field="name" /></Link></h3>
              <Text as="p" className="muted" source={person} field="titel" />
              {bio && <RichText source={person} field="bio" cmsUrl={cmsUrl} />}
            </div>
          </div>
        </SharedItem>
      ))}
    </div>
  );
}

/** Renders the components in one region of the page, or of `parent`. */
export function Components({ region: name, parent, className, ...page }) {
  return (
    <Region content={page.content} name={name} parent={parent} className={className ?? "flow"}>
      {(component) => {
        const Renderer = renderers[component.type_id];
        return (
          <BaddieComponent component={component}>
            {Renderer ? <Renderer component={component} {...page} /> : <p>Mangler visning af {component.type_id}</p>}
          </BaddieComponent>
        );
      }}
    </Region>
  );
}

export function Page(props) {
  const { page, template } = props.content;
  const article = template.id === "artikel";
  const Head = { artikel: ArticleHead, side: StandardHead, udgave: IssueHead }[template.id];
  return (
    <main className={`page page-${template.id}`} id="indhold">
      {Head && <Head {...props} page={page} />}
      {template.regions.map(({ name }) => (
        <Components key={name} {...props} region={name} className={article && name === "indhold" ? "article-body" : "flow"} />
      ))}
    </main>
  );
}
