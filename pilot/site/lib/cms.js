// Reads from the CMS. Server code only: it holds the content key.
import { sharedItems } from "@baddiecore/kit/fields";
import { fetchPage } from "@baddiecore/kit/server";

const api = process.env.CMS_INTERNAL_URL;
/** The address visitors' browsers load images from, and the origin that may frame the preview. */
export const cmsUrl = process.env.CMS_URL;
export const cmsKey = process.env.BADDIE_CONTENT_API_KEY;

async function get(path, params = {}) {
  const url = new URL(`/api/headless/${path}`, api);
  for (const [name, value] of Object.entries(params))
    for (const one of [value].flat()) if (one !== undefined && one !== "") url.searchParams.append(name, one);
  const response = await fetch(url, { headers: { Authorization: `Bearer ${cmsKey}` } });
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`CMS answered ${response.status} for ${url.pathname}: ${await response.text()}`);
  return response.json();
}

/** The CMS answers 400 for addresses that no page can have, such as /favicon.ico. */
export const getContent = (slug) => (/^\/([\w-]+(\/[\w-]+)*)?$/.test(slug) ? fetchPage({ cmsUrl: api, key: cmsKey, slug }) : null);
export const queryPages = (params) => get("query", params);
export const queryItems = (params) => get("items", params);

// The CMS cannot list pages by ID, so handpicked teasers come from this index of every live page.
// The webhook drops it; the time limit covers a webhook that never arrives.
const store = (globalThis.pilotIndex ??= {});
export const dropIndex = () => delete store.index;
export function pageIndex() {
  if (!store.index || Date.now() - store.at > 60_000) {
    store.at = Date.now();
    store.index = get("pages").catch((error) => {
      dropIndex();
      throw error;
    });
  }
  return store.index;
}

const CARD = "genre,manchet,dato,billede,skribenter,emner,laesetid";

/** What a teaser shows. `items` holds the authors, when the CMS sent them. */
function card(page, items = [], media = []) {
  const { genre = "", manchet = "", dato = "", billede = "", laesetid = null } = page.fields;
  return {
    id: page.id,
    title: page.title,
    slug: page.slug,
    genre,
    manchet,
    dato,
    laesetid,
    billede,
    alt: media.find(({ id }) => id === billede)?.alt ?? "",
    skribenter: sharedItems(page, "skribenter", items).map((a) => ({
      id: a.id,
      navn: a.fields.name,
      titel: a.fields.titel ?? "",
      foto: a.fields.foto ?? "",
    })),
  };
}

export async function listArticles({ under, limit = 10, offset = 0, ...filters }) {
  const params = { template: "artikel", sort: "-field.dato,title", fields: CARD, limit, offset };
  if (under && under !== "/") params.under = under;
  for (const [name, value] of Object.entries(filters)) params[`field.${name}`] = value;
  const { pages, total, items, media } = await queryPages(params);
  return { total, cards: pages.map((page) => card(page, items, media)) };
}

/** Every page ID that a component names in a page field, also inside groups. */
function pageIds(value, types, component) {
  const fields = types.find(({ id }) => id === component.type_id)?.fields ?? [];
  const from = (fields, values) =>
    fields.flatMap(({ name, kind, fields: inner }) => {
      if (kind === "page" && values[name]) return [values[name]];
      return kind === "group" ? (values[name] ?? []).flatMap((entry) => from(inner, entry)) : [];
    });
  return from(fields, value);
}

/** Everything a page needs besides its own Content: teasers, automatic lists and the layout. */
export async function loadExtras(content, token) {
  const { page, component_types: types } = content;
  const index = await pageIndex();
  const byId = new Map(index.map((entry) => [entry.id, entry]));
  const cards = {};
  for (const component of page.components)
    for (const id of pageIds(component.fields, types, component)) if (byId.has(id)) cards[id] = card(byId.get(id));

  const lists = {};
  await Promise.all(
    page.components.map(async ({ id, type_id, fields }) => {
      const limit = Math.min(100, Math.max(1, fields.antal ?? 6));
      if (type_id === "seneste")
        // One more than asked for, so the page itself can be left out.
        lists[id] = (
          await listArticles({ under: byId.get(fields.sektion)?.slug, emner: fields.emne, serie: fields.serie, limit: Math.min(100, limit + 1) })
        ).cards.filter((c) => c.id !== page.id).slice(0, limit);
      if (type_id === "debatliste") lists[id] = (await listArticles({ genre: ["debat", "klumme"], limit })).cards;
      if (type_id === "udgavevisning" && fields.udgave)
        lists[id] = (await listArticles({ udgave: fields.udgave, limit: 100 })).cards;
      if (type_id === "udgavearkiv") lists[id] = (await queryItems({ type: "udgave", sort: "-field.dato", limit: 100 })).items;
      if (type_id === "skribentliste" && !fields.skribenter?.length)
        lists[id] = (await queryItems({ type: "skribent", sort: "name", limit: 100 })).items;
      if (type_id === "emneliste" && !fields.emner?.length)
        lists[id] = (await queryItems({ type: "emne", "field.fremhaevet": "true", sort: "name", limit: 100 })).items;
    }),
  );
  const slugs = Object.fromEntries(
    index.filter((p) => p.template_id === "udgave").map((p) => [p.fields.udgave, p.slug]),
  );
  return { cards, lists, issueSlugs: slugs, layout: await loadLayout(token) };
}

/** Menus and footer. With an editing token, their drafts, so editors see what they change. */
export async function loadLayout(token) {
  const [menus, footers] = await Promise.all([
    queryItems({ type: "menu", limit: 100, token }),
    queryItems({ type: "sidefod", limit: 1, token }),
  ]);
  const links = [...menus.links, ...footers.links];
  return { menus: menus.items, footer: footers.items[0] ?? null, links };
}

/** A live item of one type, or null. */
export async function getItem(type, id) {
  const found = await get(`items/${encodeURIComponent(id)}`);
  return found?.item.type_id === type ? found.item : null;
}

/** Finds articles with every word in the title or summary. The CMS has no search for visitors. */
export async function searchArticles(query, offset, limit) {
  const words = query.toLocaleLowerCase("da").split(/\s+/).filter(Boolean);
  if (!words.length) return { total: 0, cards: [] };
  const found = (await pageIndex())
    .filter((page) => page.template_id === "artikel")
    .filter((page) => {
      const text = `${page.title} ${page.fields.manchet ?? ""}`.toLocaleLowerCase("da");
      return words.every((word) => text.includes(word));
    })
    .sort((a, b) => (b.fields.dato ?? "").localeCompare(a.fields.dato ?? ""));
  return { total: found.length, cards: found.slice(offset, offset + limit).map((page) => card(page)) };
}
