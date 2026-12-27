import { Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Audience, MemberGroup, PreviewLink } from "../types";
import { common } from "../common.stylex";
import { formatTime } from "../lib/time";
import { canRead, readerOf, type Visitor, visitorLabel } from "../lib/visitors";
import { VisitorChoice } from "./VisitorChoice";

const styles = stylex.create({
  previewNotice: {
    margin: "12px 20px 0",
    display: "flex",
    gap: 12,
    alignItems: "center",
    flexWrap: "wrap",
  },
  previewToken: { flex: "1 1 260px", fontFamily: "monospace", fontSize: 12 },
});

/** The link that opens the saved draft in the app, or its token when the app has no preview URL. */
export function PreviewLinkNotice(p: {
  /** Whom the link shows the page as, when visitors can differ in what they get. */
  visitor?: Visitor;
  /** Undefined until it arrives, and when it could not be made. */
  link?: PreviewLink;
  audience: Audience;
  groups: MemberGroup[];
  busy: boolean;
  /** Whether the link is on its way. */
  preparing: boolean;
  /** Asks for a link for a visitor. */
  onOpen: (visitor?: Visitor) => void;
  onDismiss: () => void;
}) {
  return (
    <div {...stylex.attrs(common.notice, styles.previewNotice)} role="status">
      <Show when={p.visitor}>
        {(visitor) => (
          <VisitorChoice
            visitor={visitor()}
            groups={p.groups}
            disabled={p.busy}
            onChange={(as) => p.onOpen(as)}
          />
        )}
      </Show>
      <Show
        when={canRead(p.visitor ?? readerOf(p.audience), p.audience)}
        fallback={
          <span>
            This page is not for {visitorLabel(p.visitor!, p.groups)}, so there is nothing to open.
          </span>
        }
      >
        <Show
          when={p.link}
          fallback={
            <Show when={!p.preparing} fallback={<span>Preparing the link…</span>}>
              <span>The link could not be made.</span>
              <button
                {...stylex.attrs(common.button)}
                disabled={p.busy}
                onClick={() => p.onOpen(p.visitor)}
              >
                Try again
              </button>
            </Show>
          }
        >
          {(link) => (
            <Show
              when={link().url}
              fallback={
                <>
                  <span>
                    Preview token for your app, valid until {formatTime(link().expires_at)}:
                  </span>
                  <input
                    {...stylex.attrs(common.control, styles.previewToken)}
                    aria-label="Preview token"
                    readonly
                    value={link().token}
                    onFocus={(e) => e.currentTarget.select()}
                  />
                </>
              }
            >
              {(url) => (
                <>
                  <a
                    {...stylex.attrs(common.button, common.primary)}
                    href={url()}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Open preview ↗
                  </a>
                  <span>
                    Shows saved changes. The link works until {formatTime(link().expires_at)}
                    <Show when={p.visitor && p.visitor !== "guests"}>
                      {" "}
                      and shows anyone who has it what is for members
                    </Show>
                    .
                  </span>
                </>
              )}
            </Show>
          )}
        </Show>
      </Show>
      <button {...stylex.attrs(common.button)} onClick={p.onDismiss}>
        Dismiss
      </button>
    </div>
  );
}
