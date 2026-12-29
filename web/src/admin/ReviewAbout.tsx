import { Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type { Bootstrap, Field } from "../types";
import { api } from "../lib/api";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { AudienceChange } from "./Audience";
import { ChangeList } from "./ChangeList";
import { Key } from "./Key";
import { type Comparison, isLive } from "./reviewComparison";
import { reviews } from "./reviews.stylex";
import { FieldList, Labelled } from "./FieldList";
import { Value } from "../components/Renderer";
import { audienceLabel, draftLinks, liveAudiences, pageItems, usedItems } from "../lib/fields";
import {
  type AnyReview,
  type FullReview,
  isItemReview,
  publishAt,
  reviewLabel,
  submitted,
  unpublishAt,
} from "../lib/reviews";
import { createRequest } from "../lib/resource";
import { NotLiveNotice } from "./ItemField";
import { PlaceholderNotice } from "./PlaceholderNotice";
import { countPages, UsesList } from "./SharedContent";

const styles = stylex.create({
  about: {
    flex: 1,
    overflow: { default: "auto", "@media (max-width: 1050px)": "visible" },
    padding: 18,
    minWidth: 0,
  },
  title: { fontSize: 18, fontWeight: 650, margin: "0 0 6px", outlineStyle: "none" },
  section: {
    marginTop: 18,
    paddingTop: 16,
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  sectionHeading: { fontSize: 14, fontWeight: 650, margin: "0 0 12px" },
  changesHeading: { display: "flex", alignItems: "baseline" },
  notice: { marginTop: 14 },
  message: {
    margin: "0 0 14px",
    padding: "2px 0 2px 12px",
    whiteSpace: "pre-line",
    lineHeight: 1.5,
    overflowWrap: "anywhere",
    borderLeftWidth: 3,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--ink)",
  },
  none: { margin: 0, color: "var(--muted)", lineHeight: 1.5 },
  consequence: { fontSize: 12, lineHeight: 1.5, color: "var(--muted)", margin: "0 0 10px" },
  uses: { borderWidth: 1, borderStyle: "solid", borderColor: "var(--line)" },
});

/** What was submitted, by whom, and the fields that the page itself may not show. */
export function About(p: {
  review: AnyReview;
  /** The same with its content, once that has loaded. */
  submission?: FullReview;
  data: Bootstrap;
  comparison?: Comparison;
  /** The change that the reviewer is at. */
  at?: number;
  onShow: (index: number) => void;
  headingRef: (element: HTMLHeadingElement) => void;
  children: JSX.Element;
}) {
  return (
    <div {...stylex.attrs(styles.about)}>
      <h2 ref={(element) => p.headingRef(element)} tabindex="-1" {...stylex.attrs(styles.title)}>
        {submitted(p.review).title}
      </h2>
      <p {...stylex.attrs(reviews.meta)}>{submitted(p.review).detail}</p>
      <p>
        <span
          {...stylex.attrs(common.badge, p.review.status === "approved" && common.live)}
          data-status={p.review.status}
        >
          {reviewLabel(p.review)}
        </span>
      </p>
      <p {...stylex.attrs(reviews.meta)}>
        Submitted by {p.review.submitted_by} · Revision {submitted(p.review).revision}
        {p.review.reviewed_by ? ` · Reviewed by ${p.review.reviewed_by}` : ""}
      </p>
      <Show when={publishAt(p.review)}>
        {(at) => <p {...stylex.attrs(reviews.meta)}>Requested publish time: {formatTime(at())}</p>}
      </Show>
      <Show when={unpublishAt(p.review)}>
        {(at) => <p {...stylex.attrs(reviews.meta)}>Requested expiry: {formatTime(at())}</p>}
      </Show>
      <Show when={p.review.message}>
        <blockquote {...stylex.attrs(styles.message)}>
          <span {...stylex.attrs(reviews.meta)}>Message from {p.review.submitted_by}</span>
          <br />
          {p.review.message}
        </blockquote>
      </Show>
      {p.children}
      <Show when={p.review.feedback}>
        <p {...stylex.attrs(common.notice, common.warning)}>
          <strong>Feedback</strong>
          <br />
          {p.review.feedback}
        </p>
      </Show>
      <Show when={p.submission}>
        {(submission) => (
          <AboutContent
            review={submission()}
            data={p.data}
            comparison={p.comparison}
            at={p.at}
            onShow={p.onShow}
          />
        )}
      </Show>
    </div>
  );
}

/** What the submission holds beside the page itself: warnings, changes and page fields. */
function AboutContent(p: {
  review: FullReview;
  data: Bootstrap;
  comparison?: Comparison;
  at?: number;
  onShow: (index: number) => void;
}) {
  const used = () =>
    isItemReview(p.review)
      ? usedItems(p.review.content.item_type.fields, p.review.content.item.fields)
      : pageItems(
          p.review.content.page,
          [p.review.content.template],
          p.review.content.component_types,
        );
  const seo = () => (isItemReview(p.review) ? undefined : p.review.content.page.seo);
  const hasFields = () => {
    if (isItemReview(p.review)) return true;
    const { page, template } = p.review.content;
    return (
      !!template.fields?.length ||
      !!(page.seo.title || page.seo.description || page.seo.image || page.aliases.length)
    );
  };
  return (
    <>
      <div {...stylex.attrs(styles.notice)}>
        <Show when={!isItemReview(p.review) && p.review}>
          {(review) => (
            <>
              <p {...stylex.attrs(reviews.meta)}>
                Who can read it:{" "}
                {audienceLabel(review().content.page.audience, p.data.member_groups.groups)}
              </p>
              <AudienceChange
                audience={review().content.page.audience}
                isLive={review().status === "submitted" && isLive(review(), p.data)}
                live={liveAudiences(p.data)[review().id]}
                groups={p.data.member_groups.groups}
              />
              <PlaceholderNotice
                components={review().content.page.components}
                componentTypes={review().content.component_types}
              />
            </>
          )}
        </Show>
        <NotLiveNotice ids={used()} items={p.data.items} />
      </div>
      <section {...stylex.attrs(styles.section)} aria-label="Changes">
        <Compared
          comparison={p.comparison}
          live={isLive(p.review, p.data)}
          at={p.at}
          onShow={p.onShow}
        />
      </section>
      <Show when={hasFields()}>
        <section
          {...stylex.attrs(styles.section)}
          aria-label={isItemReview(p.review) ? "Fields" : "Page fields"}
        >
          <h3 {...stylex.attrs(styles.sectionHeading)}>
            {isItemReview(p.review) ? "Fields" : "Page fields"}
          </h3>
          <FieldList
            fields={
              (isItemReview(p.review)
                ? p.review.content.item_type.fields
                : p.review.content.template.fields) ?? []
            }
            values={
              isItemReview(p.review) ? p.review.content.item.fields : p.review.content.page.fields
            }
            media={p.review.content.media}
            links={draftLinks(p.data.pages)}
            items={p.data.items}
          >
            <Show when={seo()?.title}>
              {(title) => <Labelled label="Title in search results">{title()}</Labelled>}
            </Show>
            <Show when={seo()?.description}>
              {(text) => <Labelled label="Description in search results">{text()}</Labelled>}
            </Show>
            <Show when={seo()?.image}>
              {(id) => (
                <Labelled label="Picture when shared">
                  <Value field={imageField} value={id()} media={p.review.content.media} />
                </Labelled>
              )}
            </Show>
            <Show when={!isItemReview(p.review) && p.review.content.page.aliases.join("\n")}>
              {(aliases) => <Labelled label="Route aliases">{aliases()}</Labelled>}
            </Show>
          </FieldList>
        </section>
      </Show>
    </>
  );
}
const imageField: Field = { name: "image", label: "Image", kind: "media", required: false };

/** What differs from the live version, or why there is nothing to compare. */
function Compared(p: {
  comparison?: Comparison;
  /** Whether readers see the page or item now, which approving can have changed since the comparison. */
  live: boolean;
  at?: number;
  onShow: (index: number) => void;
}) {
  const found = () => (p.comparison?.state === "compared" ? p.comparison : undefined);
  const message = () => {
    if (p.comparison?.state === "new")
      return p.live
        ? "Nothing of it was live before. Now it is."
        : "All of it is new. Readers see nothing of it today.";
    if (p.comparison?.state === "failed")
      return `Could not compare with the live version: ${p.comparison.message}`;
    return found() ? "The same as the live version." : "Comparing with the live version…";
  };
  return (
    <Show
      when={found()?.entries.length}
      fallback={<p {...stylex.attrs(styles.none)}>{message()}</p>}
    >
      {(count) => (
        <>
          <h3 {...stylex.attrs(styles.sectionHeading, styles.changesHeading)}>
            {count()} {count() === 1 ? "change" : "changes"}
            <span {...stylex.attrs(reviews.meta, reviews.end)}>
              <Key name="N" /> next
              <Key name="P" /> previous
            </span>
          </h3>
          <ChangeList
            entries={found()!.entries}
            names={found()!.names}
            current={p.at}
            onShow={p.onShow}
          />
        </>
      )}
    </Show>
  );
}

/** What approving does, next to the button that does it. */
export function Consequence(p: { review: AnyReview; data: Bootstrap }) {
  const text = () => {
    if (isItemReview(p.review)) return "";
    const at = publishAt(p.review) ?? 0;
    const start =
      at > Date.now() / 1000
        ? `Approving schedules this revision to publish ${formatTime(at)}.`
        : "Approving publishes this revision immediately.";
    const now = p.data.expiries.find((e) => e.page_id === p.review.id)?.unpublish_at;
    const next = unpublishAt(p.review);
    if (next)
      return `${start} The page then expires ${formatTime(next)}${now && now !== next ? ` instead of ${formatTime(now)}` : ""}.`;
    // An expiry before the publication is only about the version live until then.
    return now && now > at ? `${start} It still expires ${formatTime(now)}.` : start;
  };
  return (
    <Show
      when={isItemReview(p.review)}
      fallback={<p {...stylex.attrs(styles.consequence)}>{text()}</p>}
    >
      <AffectedPages id={p.review.id} />
    </Show>
  );
}

/** The live pages that approving a shared item changes. */
function AffectedPages(p: { id: string }) {
  const uses = createRequest(() => api.itemUses(untrack(() => p.id)));
  return (
    <Show
      when={uses.value()}
      fallback={
        <p {...stylex.attrs(styles.consequence)}>
          {uses.error() ? "Could not check which pages use it." : "Checking which pages use it…"}
        </p>
      }
    >
      {(found) => (
        <details {...stylex.attrs(styles.consequence, styles.uses)}>
          <summary>Approving changes {countPages(found())} at once.</summary>
          <UsesList uses={found()} />
        </details>
      )}
    </Show>
  );
}
