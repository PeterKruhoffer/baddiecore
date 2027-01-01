//! What the submissions that a reviewer opens hold, loaded one by one because lists have only their headings.
import { createSignal } from "solid-js";
import type { Bootstrap } from "../types";
import { api } from "../lib/api";
import { errorMessage } from "../lib/resource";
import { type AnyReview, type FullReview, isItemReview } from "../lib/reviews";
import { compare, type Comparison, firstPage, type ItemPage, showOn } from "./reviewComparison";

/** What is known of a submission once someone opens it. */
export type Opened =
  | { state: "loading" }
  | { state: "failed"; message: string }
  | { state: "open"; review: FullReview; on?: ItemPage };

/** Keeps each submission by its `submission_id`, so that going back to one shows it at once. */
export function createOpenedReviews(data: () => Bootstrap, all: () => AnyReview[]) {
  const [contents, setContents] = createSignal<Record<string, Opened>>({});
  const [compared, setCompared] = createSignal<Record<string, Comparison>>({});
  const state = (id: string): Opened | undefined => contents()[id];
  const comparison = (id: string): Comparison | undefined => compared()[id];
  async function load(review: AnyReview) {
    const id = review.submission_id;
    const open = (opened: Opened) => setContents((others) => ({ ...others, [id]: opened }));
    const settle = (comparison: Comparison) =>
      setCompared((others) => ({ ...others, [id]: comparison }));
    open({ state: "loading" });
    settle({ state: "loading" });
    let full: FullReview;
    try {
      full = isItemReview(review) ? review : await api.submission(review.id);
      if (full.submission_id !== id) throw new Error("someone submitted a newer version of this");
    } catch (e) {
      return open({ state: "failed", message: errorMessage(e) });
    }
    // The page decides whom to show it as, so it comes first.
    const on = isItemReview(full) && data().app_preview ? await firstPage(full.id) : undefined;
    open({ state: "open", review: full, on });
    try {
      settle(await compare(full, data()));
    } catch (e) {
      settle({ state: "failed", message: errorMessage(e) });
    }
  }
  /** Loads a submission, unless that is under way or done. */
  function prepare(id: string) {
    const review = all().find((r) => r.submission_id === id);
    const failed = [state(id), comparison(id)].some((known) => !known || known.state === "failed");
    if (review && failed) void load(review);
  }
  const content = (id: string) => {
    const opened = state(id);
    return opened?.state === "open" ? opened.review : undefined;
  };
  /** The page that a submitted shared item shows on, if there is one. */
  const itemPage = (id: string) => {
    const opened = state(id);
    return opened?.state === "open" ? opened.on : undefined;
  };
  let asked = "";
  /** Shows a submitted shared item on another page. */
  async function changePage(review: FullReview, page: string) {
    const { pages } = itemPage(review.submission_id)!;
    asked = page;
    const on = await showOn(review.id, pages, page);
    if (asked !== page) return;
    setContents((all) => ({ ...all, [review.submission_id]: { state: "open", review, on } }));
  }
  return { state, content, itemPage, comparison, load, prepare, changePage };
}
