/** Who each draft and submission in the Work queue is waiting for. */
import type { Bootstrap, Item, PageSummary } from "../types";
import { allReviews, type AnyReview, reviewKey, submitted } from "./reviews";

/** A draft of a page or shared item that readers do not have, with its latest review. */
export interface DraftTask {
  draft: PageSummary | Item;
  review?: AnyReview;
  /** Who saved the page last, when that is known. The server does not record it for shared items. */
  editedBy?: string | null;
}

export interface Queue {
  /** Submissions that this member can approve or send back. */
  review: AnyReview[];
  /** What this member submitted and has to change. */
  sentBack: DraftTask[];
  /** What this member worked on last. */
  drafts: DraftTask[];
  /** Submissions that somebody else has to decide on. */
  waiting: AnyReview[];
  /** What others work on, and this member may edit. */
  others: DraftTask[];
}

const isPage = (draft: PageSummary | Item): draft is PageSummary => "slug" in draft;
const draftKey = (draft: PageSummary | Item) => `${isPage(draft) ? "pages" : "items"}/${draft.id}`;

/** Whether the draft was saved after it was submitted, so that nobody can decide on it. */
export function outdated(data: Bootstrap, review: AnyReview) {
  const drafts: (PageSummary | Item)[] = "item" in review.content ? data.items : data.pages;
  const draft = drafts.find((draft) => draft.id === review.id);
  return !!draft && draft.revision !== submitted(review).revision;
}

export function workQueue(data: Bootstrap): Queue {
  const { id: me, role } = data.access;
  const drafts = [...data.pages, ...data.items];
  const revisions = new Map(drafts.map((draft) => [draftKey(draft), draft.revision]));
  const reviews = new Map(allReviews(data).map((review) => [reviewKey(review), review]));
  const edits = new Map(data.edits.map((edit) => [edit.page_id, edit.edited_by]));
  const planned = new Map(data.schedules.map((s) => [s.page_id, s.revision]));
  const pending = [...reviews.values()].filter(
    (r) => r.status === "submitted" && revisions.get(reviewKey(r)) === submitted(r).revision,
  );
  const inReview = new Set(pending.map(reviewKey));
  const queue: Queue = {
    review: role === "editor" ? [] : pending,
    sentBack: [],
    drafts: [],
    waiting: role === "editor" ? pending : [],
    others: [],
  };
  for (const draft of drafts) {
    const key = draftKey(draft);
    if (draft.revision === draft.published_revision || inReview.has(key)) continue;
    if (isPage(draft) && planned.get(draft.id) === draft.revision) continue;
    const review = reviews.get(key);
    const editedBy = isPage(draft) ? edits.get(draft.id) : undefined;
    const unfinished = review?.submitted_by === me && review.status !== "approved";
    const list =
      unfinished && review.status === "changes_requested"
        ? queue.sentBack
        : unfinished || editedBy === me
          ? queue.drafts
          : queue.others;
    list.push({ draft, review, editedBy });
  }
  return queue;
}

/** How many things wait for this member. The rest of the queue waits for somebody else. */
export const toDo = (queue: Queue) =>
  queue.review.length + queue.sentBack.length + queue.drafts.length;
