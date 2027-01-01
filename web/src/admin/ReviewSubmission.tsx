import {
  // oxlint-disable-next-line no-restricted-imports -- scrolls to the change that the reviewer asked for, in whichever view is shown
  createEffect,
  createMemo,
  For,
  Show,
  untrack,
} from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type { Audience, Bootstrap, Content, ItemReview, PreviewLink } from "../types";
import { api } from "../lib/api";
import { common } from "../common.stylex";
import type { Opened } from "./openedReviews";
import { type Comparison, type ItemPage, liveContent, marked } from "./reviewComparison";
import { reviews } from "./reviews.stylex";
import { ErrorAlert } from "./ErrorAlert";
import { FieldList } from "./FieldList";
import { Components } from "../components/Renderer";
import { draftLinks, type LiveAudiences } from "../lib/fields";
import { previewQuery, seenBy, type Visitor } from "../lib/visitors";
import { type FullReview, isItemReview } from "../lib/reviews";
import { type FrameCommand, type Marked, SiteFrame } from "./SiteFrame";
import { ForVisitor } from "./VisitorChoice";

const styles = stylex.create({
  behind: { visibility: "hidden" },
  visitor: {
    gridArea: "1 / 1",
    display: "grid",
    gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
    minHeight: 0,
  },
  builtIn: {
    gridArea: "1 / 1",
    overflow: "auto",
    marginInline: "auto",
    maxWidth: "100%",
    minWidth: 0,
  },
  marked: { outlineWidth: 2, outlineStyle: "solid", outlineColor: "var(--cut)", outlineOffset: -2 },
  fields: {
    gridArea: "1 / 1",
    overflow: "auto",
    padding: 22,
    backgroundColor: "var(--paper)",
  },
  component: {
    maxWidth: 760,
    marginInline: "auto",
    paddingBlock: 18,
    borderBottomWidth: 1,
    borderBottomStyle: "solid",
    borderBottomColor: "var(--line)",
  },
  componentName: { fontSize: 15, fontWeight: 650, margin: "0 0 12px" },
});

/** The submitted page, what readers see now, or every field of the submission. */
export type View = "page" | "live" | "fields";
/** Stands where the submission will be. */
export function Unopened(p: { opened?: Opened; onRetry: () => void }) {
  return (
    <Show
      when={p.opened?.state === "failed" && p.opened}
      fallback={
        <p {...stylex.attrs(reviews.empty)} role="status">
          Opening submission…
        </p>
      }
    >
      {(failed) => (
        <div {...stylex.attrs(reviews.empty)}>
          <ErrorAlert
            message={`Could not open this submission: ${failed().message}`}
            screen="Reviews"
          />
          <button {...stylex.attrs(common.button)} onClick={() => p.onRetry()}>
            Retry
          </button>
        </div>
      )}
    </Show>
  );
}

type ShownProps = {
  data: Bootstrap;
  shown: boolean;
  view: View;
  comparison?: Comparison;
  /** Whom to show the page as. Undefined when all visitors get the same. */
  visitor?: Visitor;
  live: LiveAudiences;
  /** The page that a submitted shared item shows on. */
  on?: ItemPage;
  onPage: (id: string) => void;
  command?: FrameCommand;
  onKey: (key: string) => void;
};

/** One submission as its page looks, as that page is now, or as all its fields. */
export function Submission(p: ShownProps & { review: FullReview }) {
  const review = untrack(() => p.review);
  const links = () => draftLinks(p.data.pages);
  const live = () => liveContent(p.comparison);
  return isItemReview(review) ? (
    <ItemSubmission {...p} review={review} />
  ) : (
    <>
      <Show
        when={p.data.app_preview}
        fallback={
          <>
            <BuiltIn {...p} content={review.content} shown={p.shown && p.view === "page"} />
            <Show when={p.shown && p.view === "live" && live()}>
              {(content) => <BuiltIn {...p} content={content()} shown />}
            </Show>
          </>
        }
      >
        <VisitorFrame
          {...p}
          audience={review.content.page.audience}
          load={(visitor) => api.previewReview(review, visitor)}
          title={`${review.content.page.title} as submitted`}
          shown={p.shown && p.view === "page"}
          changed={marked(p.comparison)}
        />
        <LiveFrame {...p} page={review.id} changed={marked(p.comparison)} />
      </Show>
      <Show when={p.shown && p.view === "fields"}>
        <Pane {...p}>
          <For each={review.content.page.components}>
            {(component) => {
              const type = review.content.component_types.find((t) => t.id === component.type_id);
              return (
                <section {...stylex.attrs(styles.component)} data-reviewed={component.id}>
                  <h3 {...stylex.attrs(styles.componentName)}>{type?.name ?? component.type_id}</h3>
                  <FieldList
                    fields={type?.fields ?? []}
                    values={component.fields}
                    media={review.content.media}
                    links={links()}
                    items={p.data.items}
                  />
                </section>
              );
            }}
          </For>
        </Pane>
      </Show>
    </>
  );
}

/** The page on the site as the chosen visitor gets it, in a new frame for each visitor. */
function VisitorFrame(
  p: Pick<ShownProps, "data" | "visitor" | "shown" | "command" | "onKey"> & {
    audience: Audience;
    load: (visitor?: Visitor) => Promise<PreviewLink>;
    title: string;
    changed: Marked[];
    start?: Marked;
  },
) {
  return (
    <For each={[previewQuery(p.visitor)]}>
      {() => (
        <div {...stylex.attrs(styles.visitor, !p.shown && styles.behind)}>
          <ForVisitor
            visitor={p.visitor}
            audience={p.audience}
            groups={p.data.member_groups.groups}
          >
            <SiteFrame
              load={() => p.load(p.visitor)}
              title={p.title}
              shown={p.shown}
              changed={p.changed}
              start={p.start}
              command={p.command}
              onKey={p.onKey}
              hint={hint}
            />
          </ForVisitor>
        </div>
      )}
    </For>
  );
}

const hint = "All fields shows the same content without it.";

/** The live version of a page, which loads when the reviewer first looks at it. */
function LiveFrame(p: ShownProps & { page: string; changed: Marked[]; start?: Marked }) {
  const opened = createMemo((before?: boolean) => before || (p.shown && p.view === "live"));
  return (
    <Show when={opened()}>
      <VisitorFrame
        {...p}
        audience={p.live[p.page] ?? "public"}
        load={(visitor) => api.previewLive(p.page, visitor)}
        title="What readers see now"
        shown={p.shown && p.view === "live"}
      />
    </Show>
  );
}

/** Carries out the reviewer's commands in an element that the admin scrolls itself. */
function follow(p: { shown: boolean; command?: FrameCommand }, element: () => HTMLElement) {
  createEffect(
    () => p.command,
    (command) => {
      if (!command || !untrack(() => p.shown)) return;
      if ("turn" in command)
        return element().scrollBy({ top: element().clientHeight * command.turn });
      if ("component" in command.show)
        element()
          .querySelector(`[data-reviewed="${CSS.escape(command.show.component)}"]`)
          ?.scrollIntoView({ block: "center" });
    },
  );
}

function Pane(p: { shown: boolean; command?: FrameCommand; children: JSX.Element }) {
  let element!: HTMLDivElement;
  follow(p, () => element);
  return (
    <div
      ref={(node) => {
        element = node;
      }}
      {...stylex.attrs(styles.fields)}
    >
      {p.children}
    </div>
  );
}

/** A version of a page in the built-in site's design, for a CMS without a connected site. */
function BuiltIn(p: ShownProps & { content: Content }) {
  let element!: HTMLDivElement;
  follow(p, () => element);
  const changed = createMemo(
    () => new Set(marked(p.comparison).flatMap((at) => ("component" in at ? [at.component] : []))),
  );
  return (
    <div
      ref={(node) => {
        element = node;
      }}
      {...stylex.attrs(styles.builtIn, !p.shown && styles.behind)}
      style={{ width: "var(--preview-width)", "container-type": "inline-size" }}
      data-site=""
      onClick={(e) => {
        if ((e.target as HTMLElement).closest("a")) e.preventDefault();
      }}
    >
      <ForVisitor
        visitor={p.visitor}
        audience={p.content.page.audience}
        groups={p.data.member_groups.groups}
      >
        <Components
          components={
            p.visitor ? seenBy(p.visitor, p.content.page.components) : p.content.page.components
          }
          componentTypes={p.content.component_types}
          regions={p.content.template.regions}
          media={p.content.media}
          links={draftLinks(p.data.pages)}
          items={p.data.items}
          wrap={(component, shown) => (
            <div
              {...stylex.attrs(changed().has(component.id) && styles.marked)}
              data-reviewed={component.id}
            >
              {shown}
            </div>
          )}
        />
      </ForVisitor>
    </div>
  );
}

/** A submitted shared item on one of the live pages that show it, or its fields alone. */
function ItemSubmission(p: ShownProps & { review: ItemReview }) {
  const review = untrack(() => p.review);
  const item = { item: review.id };
  /** The version whose fields to list. */
  const content = () => {
    const live = p.view === "live" && p.comparison?.state === "compared" && p.comparison.live;
    return live && "item" in live ? live : review.content;
  };
  return (
    <>
      <Show when={p.on}>
        <For each={[p.on!.id]}>
          {(id) => (
            <>
              <VisitorFrame
                {...p}
                audience={p.live[id] ?? "public"}
                load={(visitor) => api.previewItemReview(review, id, visitor)}
                title={`${review.content.item.name} as submitted, on a page that shows it`}
                shown={p.shown && p.view === "page"}
                changed={[item]}
                start={item}
              />
              <LiveFrame {...p} page={id} changed={[item]} start={item} />
            </>
          )}
        </For>
      </Show>
      <Show when={p.shown && (p.view === "fields" || !p.on)}>
        <Pane {...p}>
          <div {...stylex.attrs(styles.component)}>
            <h3 {...stylex.attrs(styles.componentName)}>{content().item.name}</h3>
            <FieldList
              fields={content().item_type.fields}
              values={content().item.fields}
              media={content().media}
              links={draftLinks(p.data.pages)}
              items={p.data.items}
            />
          </div>
        </Pane>
      </Show>
      <Show when={p.shown && p.view !== "fields" && p.on && p.on.pages.length > 1}>
        <PageChoice pages={p.on!.pages} value={p.on!.id} onChange={(id) => p.onPage(id)} />
      </Show>
    </>
  );
}

const choiceStyles = stylex.create({
  box: {
    gridArea: "1 / 1",
    placeSelf: "end center",
    display: "flex",
    alignItems: "center",
    gap: 8,
    margin: 12,
    padding: "6px 10px",
    fontSize: 12,
    backgroundColor: "var(--paper)",
    boxShadow: "var(--shadow-dialog)",
    zIndex: 1,
  },
  select: { width: "auto", maxWidth: 320, padding: "5px 8px" },
});

/** Which of the live pages that show a shared item to look at. */
function PageChoice(p: {
  pages: { id: string; title: string; slug: string }[];
  value: string;
  onChange: (id: string) => void;
}) {
  return (
    <label {...stylex.attrs(choiceStyles.box)}>
      Shown on
      <select
        {...stylex.attrs(common.control, choiceStyles.select)}
        value={p.value}
        onChange={(e) => p.onChange(e.currentTarget.value)}
      >
        <For each={p.pages}>{(page) => <option value={page.id}>{page.title}</option>}</For>
      </select>
    </label>
  );
}
