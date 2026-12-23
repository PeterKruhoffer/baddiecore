import { createSignal, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Expiry, Item, ItemReview, Page, Review, Role } from "../types";
import { api } from "../lib/api";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { ComponentRenderer, componentsInTemplateOrder, FieldValues } from "../components/Renderer";
import { draftLinks, pageItems, usedItems } from "../lib/fields";
import { createRequest } from "../lib/resource";
import { NotLiveNotice } from "./ItemField";
import { countPages, UsesList } from "./SharedContent";

export type AnyReview = Review | ItemReview;
const isItem = (review: AnyReview): review is ItemReview => "item" in review.content;
/** What a list shows of a submitted page or shared item. */
export const submitted = (review: AnyReview) =>
  isItem(review)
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
const publishAt = (review: AnyReview) => (isItem(review) ? null : review.publish_at);
const unpublishAt = (review: AnyReview) => (isItem(review) ? null : review.unpublish_at);

const styles = stylex.create({
  header: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 16,
    flexWrap: "wrap",
  },
  workspace: {
    display: "grid",
    gridTemplateColumns: { default: "260px minmax(0, 1fr)", "@media (max-width: 1050px)": "1fr" },
    gap: 16,
  },
  queue: { display: "grid", alignContent: "start", gap: 8 },
  item: { display: "grid", gap: 8, textAlign: "left", padding: 16 },
  detail: {
    display: "grid",
    gridTemplateColumns: { default: "minmax(0, 1fr) 280px", "@media (max-width: 1200px)": "1fr" },
    gap: 20,
  },
  decision: {
    borderTopWidth: 1,
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
    paddingTop: 20,
  },
  meta: { fontSize: 12, color: "var(--muted)", overflowWrap: "anywhere" },
  actions: { display: "flex", gap: 10, flexWrap: "wrap", marginTop: 14 },
  filters: { display: "flex", gap: 8, flexWrap: "wrap", marginBlock: 20 },
  heading: { fontSize: 26, fontWeight: 650, margin: "0 0 8px" },
  preview: {
    backgroundColor: "#fff",
    marginTop: 15,
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    overflow: "hidden",
  },
  data: { overflow: "auto", maxHeight: 400 },
});

export function ReviewOverview(p: {
  reviews: AnyReview[];
  single?: boolean;
  /** Resolves page fields in previews, since reviews are not published yet. */
  pages: Page[];
  items: Item[];
  expiries: Expiry[];
  role: Role;
  onRefresh: () => Promise<void>;
  onOpen: (id: string) => void;
  onOpenItem: (id: string) => void;
}) {
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [filter, setFilter] = createSignal<Review["status"] | "all">("submitted");
  const [selected, setSelected] = createSignal<string>();
  const filters = [
    { value: "submitted", label: "In review" },
    { value: "changes_requested", label: "Changes requested" },
    { value: "approved", label: "Approved" },
    { value: "all", label: "All" },
  ] as const;
  const visible = () => p.reviews.filter((r) => filter() === "all" || r.status === filter());
  const scheduled = (review: AnyReview) => (publishAt(review) ?? 0) > Date.now() / 1000;
  /** What approving does to the page's expiry. */
  const expiryNote = (review: AnyReview) => {
    if (isItem(review)) return "";
    const now = p.expiries.find((e) => e.page_id === review.id)?.unpublish_at;
    const next = review.unpublish_at;
    if (next)
      return ` The page then expires ${formatTime(next)}${now && now !== next ? ` instead of ${formatTime(now)}` : ""}.`;
    // An expiry before the publication is only about the version live until then.
    if (now && now > (review.publish_at ?? 0)) return ` It still expires ${formatTime(now)}.`;
    return "";
  };
  const current = () => visible().find((r) => r.submission_id === selected()) ?? visible()[0];
  async function decide(review: AnyReview, approve: boolean, feedback: string) {
    setBusy(true);
    setError("");
    try {
      if (isItem(review)) await api.reviewItem(review, approve, feedback);
      else await api.review(review, approve, feedback);
      await p.onRefresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Review failed");
    } finally {
      setBusy(false);
    }
  }
  const itemPreview = ({ content }: ItemReview) => (
    <FieldValues
      fields={content.item_type.fields}
      values={content.item.fields}
      media={content.media}
      links={draftLinks(p.pages)}
      items={p.items}
    />
  );
  const pagePreview = ({ content }: Review) => (
    <div
      {...stylex.attrs(styles.preview)}
      data-site=""
      onClick={(e) => {
        if ((e.target as HTMLElement).closest("a")) e.preventDefault();
      }}
    >
      <For each={componentsInTemplateOrder(content.page.components, content.template.regions)}>
        {(component) => (
          <Show when={content.component_types.find((c) => c.id === component.type_id)}>
            {(definition) => (
              <ComponentRenderer
                component={component}
                definition={definition()}
                media={content.media}
                links={draftLinks(p.pages)}
                items={p.items}
              />
            )}
          </Show>
        )}
      </For>
    </div>
  );
  return (
    <section {...stylex.attrs(common.screen)}>
      <Show when={!p.single}>
        <header {...stylex.attrs(styles.header)}>
          <div>
            <p {...stylex.attrs(common.eyebrow)}>Content</p>
            <h1 {...stylex.attrs(styles.heading)}>Reviews</h1>
            <p {...stylex.attrs(common.muted)}>
              Review the submitted snapshot. Approval publishes that exact revision, immediately or
              at the time the submitter requested.
            </p>
          </div>
          <button
            {...stylex.attrs(common.button)}
            disabled={busy()}
            onClick={() => void p.onRefresh()}
          >
            Refresh reviews
          </button>
        </header>
        <div {...stylex.attrs(styles.filters)} role="group" aria-label="Review status">
          <For each={filters}>
            {(item) => (
              <button
                {...stylex.attrs(common.button, filter() === item.value && common.primary)}
                aria-pressed={filter() === item.value ? "true" : "false"}
                disabled={busy()}
                onClick={() => {
                  setFilter(item.value);
                  setError("");
                }}
              >
                {item.label} (
                {p.reviews.filter((r) => item.value === "all" || r.status === item.value).length})
              </button>
            )}
          </For>
        </div>
      </Show>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Reviews" />
      </Show>
      <Show when={!visible().length}>
        <p role="status">
          {p.reviews.length
            ? "No submissions in this status. Choose another status to see earlier decisions."
            : "No submissions yet. Open a page or shared item and choose Submit for review."}
        </p>
      </Show>
      <div {...stylex.attrs(!p.single && styles.workspace)}>
        <Show when={!p.single}>
          <nav {...stylex.attrs(styles.queue)} aria-label="Submissions">
            <For each={visible()}>
              {(review) => (
                <button
                  {...stylex.attrs(
                    common.button,
                    styles.item,
                    current()?.submission_id === review.submission_id && common.selected,
                  )}
                  aria-pressed={
                    current()?.submission_id === review.submission_id ? "true" : "false"
                  }
                  disabled={busy()}
                  onClick={() => {
                    setSelected(review.submission_id);
                    setError("");
                  }}
                >
                  <strong>{submitted(review).title}</strong>
                  <code>{submitted(review).detail}</code>
                  <small {...stylex.attrs(styles.meta)}>
                    Revision {submitted(review).revision} · Submitted by {review.submitted_by}
                    {publishAt(review) ? ` · Publish ${formatTime(publishAt(review)!)}` : ""}
                  </small>
                </button>
              )}
            </For>
          </nav>
        </Show>
        <For each={current() ? [current()!] : []}>
          {(review) => {
            const [feedback, setFeedback] = createSignal("");
            return (
              <article {...stylex.attrs(common.panel)}>
                <h2 {...stylex.attrs(common.heading)}>{submitted(review).title}</h2>
                <p>
                  <code>{submitted(review).detail}</code> · Revision {submitted(review).revision} ·{" "}
                  <span
                    {...stylex.attrs(common.badge, review.status === "approved" && common.live)}
                    data-status={review.status}
                  >
                    {review.status === "submitted"
                      ? "In review"
                      : review.status === "approved"
                        ? publishAt(review)
                          ? "Approved"
                          : "Approved and published"
                        : "Changes requested"}
                  </span>
                </p>
                <Show when={publishAt(review)}>
                  {(at) => <p>Requested publish time: {formatTime(at())}</p>}
                </Show>
                <Show when={unpublishAt(review)}>
                  {(at) => <p>Requested expiry: {formatTime(at())}</p>}
                </Show>
                <p {...stylex.attrs(styles.meta)}>
                  Submitted by {review.submitted_by}
                  {review.reviewed_by ? ` · Reviewed by ${review.reviewed_by}` : ""}
                </p>
                <div {...stylex.attrs(styles.detail)}>
                  <section aria-label="Submitted preview">
                    <h3>Submitted preview</h3>
                    {isItem(review) ? itemPreview(review) : pagePreview(review)}
                    <details>
                      <summary>Exact submitted data</summary>
                      <pre {...stylex.attrs(styles.data)}>
                        {JSON.stringify(review.content, null, 2)}
                      </pre>
                    </details>
                  </section>
                  <aside {...stylex.attrs(styles.decision)} aria-label="Review decision">
                    <h3>Review decision</h3>
                    <Show when={review.feedback}>
                      <p {...stylex.attrs(common.notice, common.warning)}>
                        <strong>Feedback</strong>
                        <br />
                        {review.feedback}
                      </p>
                    </Show>
                    <NotLiveNotice
                      ids={
                        isItem(review)
                          ? usedItems(review.content.item_type.fields, review.content.item.fields)
                          : pageItems(
                              review.content.page,
                              [review.content.template],
                              review.content.component_types,
                            )
                      }
                      items={p.items}
                    />
                    {isItem(review) && review.status === "submitted" && (
                      <AffectedPages id={review.id} />
                    )}
                    <Show when={p.role !== "editor" && review.status === "submitted"}>
                      <p {...stylex.attrs(common.notice)}>
                        {scheduled(review)
                          ? `Approving schedules this submitted revision to publish ${formatTime(publishAt(review)!)}.`
                          : "Approving publishes this submitted revision immediately."}
                        {expiryNote(review)}
                      </p>
                      <form
                        onSubmit={(e) => {
                          e.preventDefault();
                          const approve = (e.submitter as HTMLButtonElement)?.value === "approve";
                          void decide(review, approve, feedback());
                        }}
                      >
                        <label {...stylex.attrs(common.label)}>
                          Feedback
                          <textarea
                            name="feedback"
                            onInput={(e) => setFeedback(e.currentTarget.value)}
                            {...stylex.attrs(common.control, common.textarea)}
                            disabled={busy()}
                          />
                          <small {...stylex.attrs(common.muted)}>
                            Required when requesting changes.
                          </small>
                        </label>
                        <div {...stylex.attrs(styles.actions)}>
                          <button
                            {...stylex.attrs(common.button)}
                            value="changes"
                            disabled={busy() || !feedback().trim()}
                          >
                            Request changes
                          </button>
                          <button
                            {...stylex.attrs(common.button, common.primary)}
                            value="approve"
                            disabled={busy()}
                          >
                            {scheduled(review) ? "Approve and schedule" : "Approve and publish"}
                          </button>
                        </div>
                      </form>
                    </Show>
                    <p {...stylex.attrs(styles.meta)}>
                      Reviewing a submitted snapshot, not unsaved edits. If the{" "}
                      {isItem(review)
                        ? "shared item or its type changes"
                        : "page or its definitions change"}{" "}
                      after submission, it must be submitted again.
                    </p>
                    <button
                      {...stylex.attrs(common.button)}
                      disabled={busy()}
                      onClick={() => (isItem(review) ? p.onOpenItem : p.onOpen)(review.id)}
                    >
                      Open current draft
                    </button>
                  </aside>
                </div>
              </article>
            );
          }}
        </For>
      </div>
    </section>
  );
}

/** The live pages that approving a shared item changes. */
function AffectedPages(p: { id: string }) {
  const uses = createRequest(() => api.itemUses(untrack(() => p.id)));
  return (
    <Show
      when={uses.value()}
      fallback={
        <p {...stylex.attrs(common.muted)}>
          {uses.error() ? "Could not check which pages use it." : "Checking which pages use it…"}
        </p>
      }
    >
      {(found) => (
        <>
          <p>Approving changes {countPages(found())} at once.</p>
          <UsesList uses={found()} />
        </>
      )}
    </Show>
  );
}
