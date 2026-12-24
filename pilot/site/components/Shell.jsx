// The header and footer around every page. Menus and the footer are shared items.
import Head from "next/head";
import Link from "next/link";
import { groupEntries, sharedItemAttributes, sharedItems } from "@baddiecore/kit/fields";
import { RichText, SharedItem, Text } from "@baddiecore/kit/react";

const asSource = (item) => ({ id: item.id, media: item.media, fields: { name: item.name, ...item.fields } });

function Menu({ menu, links, title, label }) {
  if (!menu) return null;
  return (
    <nav aria-label={label ?? menu.fields.name} {...sharedItemAttributes(menu)}>
      {title && <Text as="h2" source={menu} field="name" />}
      <ul>
        {groupEntries(menu, "punkter").map((entry) => {
          const href = links.find(({ id }) => id === entry.fields.side)?.slug ?? entry.fields.link;
          // A page that is not live has no address, and a menu should not show a dead entry.
          if (!href) return null;
          return <li key={entry.path} className={entry.fields.fremhaev ? "strong" : undefined}><Text as={Link} href={href} source={entry} field="tekst" /></li>;
        })}
      </ul>
    </nav>
  );
}

export function Shell({ layout, content, title, description, cmsUrl, preview, children }) {
  const { menus, footer, links } = layout;
  const main = menus.find(({ name }) => name === "Hovedmenu");
  const foot = footer && asSource(footer);
  const page = content?.page;
  const seo = page?.seo ?? {};
  const name = title ?? (seo.title || page?.title);
  const about = description ?? (seo.description || page?.fields?.manchet);
  const image = seo.image || page?.fields?.billede;
  return (
    <>
      <Head>
        <title>{!name || page?.slug === "/" ? "Mellemregning" : `${name} | Mellemregning`}</title>
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        {about && <meta name="description" content={about} />}
        {name && <meta property="og:title" content={name} />}
        {image && <meta property="og:image" content={`${cmsUrl}/media/${image}`} />}
        {preview && <meta name="robots" content="noindex" />}
      </Head>
      <a className="skip" href="#indhold">Gå til indhold</a>
      <header className="masthead">
        <Link className="logo" href="/">Mellemregning</Link>
        <form action="/soeg" data-baddie-interactive><input type="search" name="q" aria-label="Søg" placeholder="Søg" /></form>
        <Menu menu={main && asSource(main)} links={links} label="Hovedmenu" />
      </header>
      {children}
      {foot && (
        <footer className="footer">
          <SharedItem item={foot}>
            <p className="logo">Mellemregning</p>
            <RichText source={foot} field="kolofon" cmsUrl={cmsUrl} />
            <p>Ansvarshavende redaktør: <Text source={foot} field="redaktoer" /></p>
            <Text as="p" source={foot} field="mail" />
          </SharedItem>
          {sharedItems(foot, "menuer", menus).map((menu) => <Menu key={menu.id} menu={menu} links={links} title />)}
        </footer>
      )}
    </>
  );
}
