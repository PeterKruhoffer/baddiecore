import type { DefinitionKind } from "./contentSearch";
import { folderPath } from "./mediaFolders.ts";

/** What the admin shows, and what its address names. */
export interface Place {
  section:
    | "queue"
    | "pages"
    | "media"
    | "items"
    | DefinitionKind
    | "reviews"
    | "organization"
    | "webhooks"
    | "trash"
    | "account";
  /** The page, shared item or definition that is open. In Reviews, the `reviewKey`. */
  id?: string;
  /** The component that is selected on the open page. */
  component?: string;
  /** The folder that is open in the media library. Empty for files that are in none. */
  folder?: string;
}

/** Each screen's name. The browser's title shows it. */
export const screenNames: Record<Place["section"], string> = {
  queue: "Work queue",
  pages: "Pages",
  media: "Media",
  items: "Shared content",
  templates: "Templates",
  "component-types": "Component types",
  "item-types": "Item types",
  reviews: "Reviews",
  organization: "Organization",
  webhooks: "Webhooks",
  trash: "Trash",
  account: "Account",
};

/** The sections whose address can name one thing in them. */
const opens: Place["section"][] = ["pages", "items", "templates", "component-types", "item-types"];

/** `/admin/pages/<id>`. IDs rather than paths, so that a link keeps working when the page moves. */
export function addressOf({ section, id, component, folder }: Place) {
  if (section === "queue") return "/admin";
  // A review is named by its kind and its page or item, as in `/admin/reviews/pages/<id>`.
  const parts = section === "reviews" ? id?.split("/") : id === undefined ? [] : [id];
  const address = ["/admin", section, ...(parts ?? []).map(encodeURIComponent)].join("/");
  if (folder !== undefined)
    return `${address}?folder=${encodeURIComponent(folder).replaceAll("%2F", "/")}`;
  return component === undefined
    ? address
    : `${address}?component=${encodeURIComponent(component)}`;
}

/** The place that an address names. One that names nothing gives the work queue. */
export function placeAt(address: Pick<Location, "pathname" | "search">): Place {
  const [, , section, ...named] = address.pathname.replace(/\/$/, "").split("/");
  const isReview = section === "reviews" && ["pages", "items"].includes(named[0]) && named[1];
  const [id, ...rest] = isReview ? [named.slice(0, 2).join("/"), ...named.slice(2)] : named;
  if (!section || rest.length || !Object.hasOwn(screenNames, section)) return { section: "queue" };
  const place: Place = { section: section as Place["section"] };
  if (id === undefined) {
    const folder = new URLSearchParams(address.search).get("folder");
    if (section === "media" && folder !== null) place.folder = folderPath(folder);
    return place;
  }
  if (!opens.includes(place.section) && !isReview) return { section: "queue" };
  try {
    place.id = decodeURIComponent(id);
  } catch {
    return { section: "queue" };
  }
  const component = new URLSearchParams(address.search).get("component");
  if (place.section === "pages" && component) place.component = component;
  return place;
}

/** The browser's history entries that the admin made, counted so that Back can be undone. */
const entry = () => (history.state as { entry?: number } | null)?.entry ?? 0;

/**
 * Keeps the browser's address right. Call `show` with each new place. When someone uses Back or
 * Forward, `onMove` gets the place to open and returns whether it did; if not, such as when they
 * keep their unsaved changes, the address goes back to what is on the screen.
 */
export function createAddress(onMove: (place: Place) => boolean) {
  let current = entry();
  let shown: string | undefined;
  let undoing = false;
  let section: Place["section"] | undefined;
  window.addEventListener("popstate", () => {
    if (undoing) {
      undoing = false;
      return;
    }
    const place = placeAt(location);
    // Only the part after # changed.
    if (addressOf(place) === shown) return;
    const from = shown;
    shown = addressOf(place);
    if (onMove(place)) {
      section = place.section;
      current = entry();
      return;
    }
    shown = from;
    const back = current - entry();
    if (!back) return;
    undoing = true;
    history.go(back);
  });
  return {
    show(place: Place) {
      const address = addressOf(place);
      if (address === shown) return;
      // Going through the submissions is one step, so Back leaves Reviews at once.
      const within = section === "reviews" && place.section === "reviews";
      section = place.section;
      if (shown === undefined || within) history.replaceState({ entry: current }, "", address);
      else history.pushState({ entry: ++current }, "", address);
      shown = address;
    },
  };
}
