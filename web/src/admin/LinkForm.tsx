// The form that says where a link in rich text leads: a page, a PDF or another address.
import { createSignal, createUniqueId, For, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import type { Media, PageSummary } from "../types";
import { common } from "../common.stylex";
import { fileUrl } from "../lib/api";
import { linkAddress, pageAt, pathNotice, safeHref, typedHref } from "../lib/richtext";
import { ErrorAlert } from "./ErrorAlert";
import { MediaPicker } from "./MediaPicker";
import { PagePicker } from "./PagePicker";

const styles = stylex.create({
  linkTitle: { margin: "0 0 12px", fontSize: 14, fontWeight: 600 },
  linkChoices: { display: "flex", gap: 16 },
  choice: { display: "flex", alignItems: "center", gap: 6 },
  pageChoices: { display: "flex", flexWrap: "wrap", gap: 6 },
  hint: { color: "var(--muted)", fontSize: 12, overflowWrap: "anywhere" },
  notice: { fontSize: 12, fontWeight: 600 },
  newTab: { marginTop: 14 },
  actions: { display: "flex", flexWrap: "wrap", gap: 6, marginTop: 14 },
  action: { padding: "7px 10px", fontSize: 12 },
});

/** What the mark of a link in rich text stores. */
export type Link = {
  href: string;
  /** The ID of the page it leads to, so the link follows the page when it moves. */
  page: string | null;
  new_tab: boolean;
};

export function LinkForm(p: {
  /** The link to change, or nothing for a new one. */
  link?: Link;
  pages: PageSummary[];
  media: Media[];
  onMediaUploaded: () => Promise<void>;
  onApply: (link: Link) => void;
  onRemove: () => void;
  onCancel: () => void;
}) {
  /** Where the link leads now, when the form opened. */
  const opened = untrack(() => (p.link ? linkAddress(p.link, p.pages) : ""));
  const [linkKind, setLinkKind] = createSignal<"internal" | "file" | "external">(
    opened.startsWith("/media/")
      ? "file"
      : opened && !opened.startsWith("/")
        ? "external"
        : "internal",
  );
  const [sitePage, setSitePage] = createSignal(
    untrack(() => p.pages.some((page) => page.slug === opened)) ? opened : opened ? "custom" : "",
  );
  const [href, setHref] = createSignal(opened);
  const [newTab, setNewTab] = createSignal(untrack(() => p.link?.new_tab === true));
  const [error, setError] = createSignal("");
  const [choosingPage, setChoosingPage] = createSignal(false);
  const [choosingFile, setChoosingFile] = createSignal(false);
  /** The library item that the link in the form points to. */
  const linkedFile = () => p.media.find((item) => href().startsWith(`/media/${item.id}`));
  const chosenPage = () => p.pages.find((page) => page.slug === sitePage());
  const linkGroup = createUniqueId();
  function apply() {
    // A file's address copied from this admin is stored as its path, so the file counts as used.
    const value = typedHref(href()).replace(`${location.origin}/media/`, "/media/");
    if (linkKind() === "file" && !value) return setError("Choose a PDF.");
    if (
      !safeHref(value) ||
      (linkKind() === "internal" && !value.startsWith("/")) ||
      (linkKind() === "external" && !/^(https?:\/\/|\/media\/|mailto:|tel:)/i.test(value))
    ) {
      setError(
        linkKind() === "internal"
          ? "Choose a page or enter a site path starting with /."
          : "Enter a full http:// or https:// URL, an email address, or a phone number as tel:+4512345678.",
      );
      return;
    }
    // A page that this member cannot see is not in the list, so an unchanged address keeps it.
    const page = value === opened ? p.link?.page : undefined;
    p.onApply({ href: value, page: page ?? pageAt(value, p.pages)?.id ?? null, new_tab: newTab() });
  }
  return (
    <div
      onKeyDown={(e) => {
        if (
          e.key === "Enter" &&
          !e.defaultPrevented &&
          e.target instanceof HTMLInputElement &&
          e.target.type !== "radio"
        ) {
          e.preventDefault();
          apply();
        }
      }}
    >
      <p {...stylex.attrs(styles.linkTitle)}>Link destination</p>
      <div {...stylex.attrs(styles.linkChoices)}>
        <For
          each={[
            { id: "internal" as const, label: "Site link" },
            { id: "file" as const, label: "PDF" },
            { id: "external" as const, label: "External link" },
          ]}
        >
          {(kind) => (
            <label {...stylex.attrs(styles.choice)}>
              <input
                type="radio"
                name={linkGroup}
                checked={linkKind() === kind.id}
                onChange={() => {
                  setLinkKind(kind.id);
                  setHref("");
                  setSitePage("");
                  setError("");
                }}
              />
              {kind.label}
            </label>
          )}
        </For>
      </div>
      <Show when={linkKind() === "internal"}>
        <div {...stylex.attrs(common.label)} role="group" aria-label="Site page">
          <span>Site page</span>
          <Show when={chosenPage()}>
            {(page) => (
              <strong>
                {page().title} · {page().slug}
              </strong>
            )}
          </Show>
          <span {...stylex.attrs(styles.pageChoices)}>
            <button
              type="button"
              {...stylex.attrs(common.button, styles.action)}
              onClick={() => setChoosingPage(true)}
            >
              {chosenPage() ? "Change page" : "Choose page"}
            </button>
            <Show when={sitePage() !== "custom"}>
              <button
                type="button"
                {...stylex.attrs(common.button, styles.action)}
                onClick={() => {
                  setSitePage("custom");
                  setError("");
                }}
              >
                Type a path
              </button>
            </Show>
          </span>
        </div>
        <Show when={chosenPage()?.published_revision === null}>
          <p {...stylex.attrs(styles.hint)}>Publish this page before readers can visit it.</p>
        </Show>
      </Show>
      <Show when={linkKind() === "file"}>
        <p {...stylex.attrs(styles.hint)}>
          {linkedFile()?.filename ?? (href() || "No PDF selected")}
        </p>
        <button
          type="button"
          {...stylex.attrs(common.button, styles.action)}
          onClick={() => setChoosingFile(true)}
        >
          Choose file
        </button>
      </Show>
      <Show when={linkKind() === "external" || sitePage() === "custom"}>
        <label {...stylex.attrs(common.label)}>
          Link URL
          <input
            {...stylex.attrs(common.control)}
            value={href()}
            onInput={(e) => setHref(e.currentTarget.value)}
            placeholder={
              linkKind() === "internal" ? "/about#team" : "https://example.com or name@example.com"
            }
          />
        </label>
        <Show when={linkKind() === "internal" && pathNotice(href(), p.pages)}>
          {(notice) => <p {...stylex.attrs(styles.notice)}>{notice()}</p>}
        </Show>
      </Show>
      <label {...stylex.attrs(styles.choice, styles.newTab)}>
        <input
          type="checkbox"
          checked={newTab()}
          onChange={(e) => setNewTab(e.currentTarget.checked)}
        />
        Open in a new tab
      </label>
      <div {...stylex.attrs(styles.actions)}>
        <button
          type="button"
          {...stylex.attrs(common.button, common.primary, styles.action)}
          onClick={apply}
        >
          Apply link
        </button>
        <Show when={p.link}>
          <button
            type="button"
            {...stylex.attrs(common.button, common.danger, styles.action)}
            onClick={() => p.onRemove()}
          >
            Remove link
          </button>
        </Show>
        <button
          type="button"
          {...stylex.attrs(common.button, styles.action)}
          onClick={() => p.onCancel()}
        >
          Cancel
        </button>
      </div>
      <Show when={error()}>
        <ErrorAlert message={error()} screen="Rich text editor" />
      </Show>
      <PagePicker
        title="Choose the page to link to"
        value={chosenPage()?.id}
        open={choosingPage()}
        onClose={() => setChoosingPage(false)}
        onChoose={(id) => {
          const slug = p.pages.find((page) => page.id === id)?.slug ?? "";
          setSitePage(slug);
          setHref(slug);
          setError("");
        }}
      />
      <MediaPicker
        label="File"
        kind="file"
        value={linkedFile()?.id ?? ""}
        media={p.media}
        open={choosingFile()}
        onClose={() => setChoosingFile(false)}
        onChoose={(item) => {
          setHref(fileUrl(item));
          setError("");
        }}
        onUploaded={p.onMediaUploaded}
      />
    </div>
  );
}
