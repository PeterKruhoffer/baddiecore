import type { Bootstrap, ItemReview, Review, ReviewSummary } from "../types";

export type AnyReview = ReviewSummary | ItemReview;
/** A review with all that was submitted, which lists leave out. */
export type FullReview = Review | ItemReview;
export const isItemReview = (review: AnyReview | FullReview): review is ItemReview =>
  "item" in review.content;
/** Names the reviewed page or shared item, whichever submission is the latest. */
export const reviewKey = (review: AnyReview) =>
  `${isItemReview(review) ? "items" : "pages"}/${review.id}`;
/** What a list shows of a submitted page or shared item. */
export const submitted = (review: AnyReview) =>
  isItemReview(review)
    ? {
        title: review.content.item.name,
        detail: `Shared ${review.content.item_type.name.toLowerCase()}`,
        revision: review.content.item.revision,
      }
    : {
        title: review.content.page.title,
        detail: review.content.page.slug,
        revision: review.content.page.revision,
      };
export const publishAt = (review: AnyReview) =>
  isItemReview(review) ? null : (review.publish_at ?? null);
/** Names of the statuses for a filter. `reviewLabel` names the status of one review. */
export const reviewStatuses: Record<Review["status"], string> = {
  submitted: "In review",
  changes_requested: "Changes requested",
  approved: "Approved",
};
export const reviewLabel = (review: AnyReview) =>
  review.status === "approved" && !publishAt(review)
    ? "Approved and published"
    : reviewStatuses[review.status];
export const unpublishAt = (review: AnyReview) =>
  isItemReview(review) ? null : (review.unpublish_at ?? null);
export const allReviews = (data: Bootstrap): AnyReview[] => [...data.reviews, ...data.item_reviews];

/** A submission or decision that someone else made, for the member it concerns. */
export interface ReviewNotice {
  submission_id: string;
  text: string;
  review: AnyReview;
}

const outcome = (review: AnyReview) => {
  const { title } = submitted(review);
  if (review.status === "changes_requested")
    return `${review.reviewed_by} asked for changes to “${title}”.`;
  return publishAt(review)
    ? `${review.reviewed_by} approved “${title}”.`
    : `${review.reviewed_by} published “${title}”.`;
};

/** What happened between two loads that this member did not do: submissions and decisions. */
export function reviewNotices(before: Bootstrap, after: Bootstrap): ReviewNotice[] {
  const { id: me, role } = after.access;
  const known = new Map(allReviews(before).map((r) => [r.submission_id, r.status]));
  return allReviews(after).flatMap((review) => {
    if (known.get(review.submission_id) === review.status) return [];
    const { submission_id } = review;
    if (review.status !== "submitted")
      return review.submitted_by === me && review.reviewed_by !== me
        ? [{ submission_id, review, text: outcome(review) }]
        : [];
    return role !== "editor" && review.submitted_by !== me
      ? [
          {
            submission_id,
            review,
            text: `${review.submitted_by} submitted “${submitted(review).title}” for review.`,
          },
        ]
      : [];
  });
}
