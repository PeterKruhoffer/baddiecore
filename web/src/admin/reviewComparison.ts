//! What a reviewer reads a submission against: the live version, and the live page that shows a shared item.
import type { Bootstrap, Content, ItemContent, ItemUses, Media } from "../types";
import { api } from "../lib/api";
import { itemChanges, type Names, pageChanges } from "../lib/changes";
import type { ChangeEntry } from "./ChangeList";
import { componentsWith, draftLinks } from "../lib/fields";
import { type FullReview, isItemReview } from "../lib/reviews";
import type { Marked } from "./SiteFrame";

export type Comparison =
  | { state: "loading" }
  /** Readers have never seen it, or it is offline. */
  | { state: "new" }
  | { state: "failed"; message: string }
  | { state: "compared"; entries: ChangeEntry[]; names: Names; live: Content | ItemContent };

/** What is known of a submission once someone opens it. */
export type Opened =
  | { state: "loading" }
  | { state: "failed"; message: string }
  | { state: "open"; review: FullReview; on?: ItemPage };

/** The live page that shows a submitted shared item, and the others that could. */
export type ItemPage = {
  pages: ItemUses["pages"];
  id: string;
  /** Missing when it did not load. The site can still show the page. */
  live?: Content;
  /** The components that show the item, or none when every reader of the page gets it. */
  components: string[];
};

export async function showOn(
  item: string,
  pages: ItemUses["pages"],
  id: string,
): Promise<ItemPage> {
  const live = await api.livePage(id).catch(() => undefined);
  return { pages, id, live, components: live ? componentsWith(item, live) : [] };
}

/** The first page that shows the item. Without one, the reviewer reads its fields. */
export async function firstPage(item: string) {
  const uses = await api.itemUses(item).catch(() => undefined);
  const first = uses?.pages[0];
  return first && showOn(item, uses.pages, first.id);
}

export const isLive = (review: FullReview, data: Bootstrap) =>
  (isItemReview(review) ? data.items : data.pages).find((draft) => draft.id === review.id)
    ?.published_revision !== null;

export async function compare(review: FullReview, data: Bootstrap): Promise<Comparison> {
  if (!isLive(review, data)) return { state: "new" };
  const links = draftLinks(data.pages);
  const media = (more: Media[]) => [...data.media, ...more];
  if (isItemReview(review)) {
    const live = await api.liveItem(review.id);
    const names = {
      media: media(live.media),
      links,
      items: data.items,
      groups: data.member_groups.groups,
    };
    const { fields } = itemChanges(live, review.content, names);
    const name = review.content.item_type.name;
    return {
      state: "compared",
      entries: fields.length ? [{ name, kind: "changed", fields }] : [],
      names,
      live,
    };
  }
  const live = await api.livePage(review.id);
  const names = {
    media: media(live.media),
    links: [...links, ...live.links],
    items: [...data.items, ...live.items],
    groups: data.member_groups.groups,
  };
  const { fields, components } = pageChanges(live, review.content, names);
  return {
    state: "compared",
    entries: [
      ...(fields.length ? [{ name: "Page fields", kind: "changed" as const, fields }] : []),
      ...components.map(({ id, ...change }) => ({ ...change, component: id })),
    ],
    names,
    live,
  };
}

export const marked = (comparison: Comparison | undefined): Marked[] =>
  comparison?.state === "compared"
    ? comparison.entries.flatMap(({ component }) => (component ? [{ component }] : []))
    : [];

export const liveContent = (comparison?: Comparison) =>
  comparison?.state === "compared" && "page" in comparison.live ? comparison.live : undefined;
