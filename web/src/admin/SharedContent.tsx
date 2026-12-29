import { createMemo, createSignal, For, Loading, Show, untrack } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { api, ApiError, STALE } from "../lib/api";
import { StatusStrip } from "./StatusStrip";
import { itemStatus, setField } from "../lib/fields";
import { createAction, createLatest, createRequest, errorMessage } from "../lib/resource";
import { reviewLabel } from "../lib/reviews";
import { formatTime } from "../lib/time";
import { common } from "../common.stylex";
import { FieldValues } from "../components/Renderer";
import type {
  Bootstrap,
  FieldValue,
  HistoryEvent,
  Item,
  ItemUses,
  ItemVersion,
  PageLink,
} from "../types";
import { ErrorAlert } from "./ErrorAlert";
import { FieldInput } from "./FieldInput";
import { itemIssues } from "./fieldIssues";
import { NewItemDialog, type SharedContent } from "./ItemField";
import { MessageField } from "./MessageField";
import { type Elsewhere, NewerDraft, newerThan, OpenBadge } from "./OpenElsewhere";
import { eventLabel } from "./PageHistory";

const styles = stylex.create({
  header: {
    display: "flex",
    flexWrap: "wrap",
    justifyContent: "space-between",
    alignItems: "flex-start",
    gap: 16,
  },
  heading: { fontSize: 28, fontWeight: 650, margin: 0, overflowWrap: "anywhere" },
  actions: { display: "flex", flexWrap: "wrap", alignItems: "center", gap: 8 },
  list: { listStyleType: "none", margin: 0, padding: 0 },
  table: {
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "var(--line)",
    borderRadius: "var(--radius-lg)",
    overflow: "hidden",
    backgroundColor: "var(--paper)",
  },
  row: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 10,
    borderTopWidth: { default: 1, ":first-child": 0 },
    borderTopStyle: "solid",
    borderTopColor: "var(--line)",
  },
  tableRow: { padding: "10px 18px" },
  sideRow: { padding: "10px 0", flexWrap: "nowrap" },
  open: {
    font: "inherit",
    color: "inherit",
    textAlign: "left",
    borderWidth: 0,
    padding: 4,
    backgroundColor: "transparent",
    cursor: "pointer",
    flex: 1,
    minWidth: 0,
    overflowWrap: "anywhere",
  },
  detail: {
    display: "block",
    fontSize: 12,
    color: "var(--muted)",
    marginTop: 3,
    overflowWrap: "anywhere",
  },
  layout: {
    display: "grid",
    gridTemplateColumns: {
      default: "minmax(0, 1fr) 320px",
      "@media (max-width: 1100px)": "minmax(0, 1fr)",
    },
    alignItems: "start",
    gap: 20,
  },
  side: { display: "grid", gap: 20, minWidth: 0 },
  sideHeading: { fontSize: 16, fontWeight: 650, margin: "0 0 8px" },
  planned: { marginTop: 20 },
  strip: { marginBottom: 20 },
  footer: { display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 20 },
  version: { maxHeight: "50vh", overflow: "auto", marginBlock: 16 },
});

type Props = {
  data: Bootstrap;
  shared: SharedContent;
  itemId?: string;
  elsewhere: Elsewhere;
  onSave: (item: Item) => Promise<Item>;
  onRefresh: () => Promise<void>;
  onOpenPage: (id: string) => void;
  /** Leaves the open item for the list. */
  onClose: () => void;
  onDirty: (dirty: boolean) => void;
};

/** The items that live outside pages: the list, or the editor of one item. */
export function SharedContentScreen(p: Props) {
  const item = () => p.data.items.find((item) => item.id === p.itemId);
  return (
    <Show when={item()?.id} fallback={<ItemList {...p} />}>
      {(id) => <For each={[id()]}>{() => <ItemEditor {...p} item={item()!} />}</For>}
    </Show>
  );
}

function Status(p: { item: Pick<Item, "revision" | "published_revision"> }) {
  const status = () => itemStatus(p.item);
  return (
    <span
      {...stylex.attrs(common.badge, p.item.published_revision === p.item.revision && common.live)}
      data-status={status().key}
    >
      {status().label}
    </span>
  );
}

function ItemList(p: Props) {
  const [type, setType] = createSignal("");
  const [search, setSearch] = createSignal("");
  const [creating, setCreating] = createSignal(false);
  const typeName = (item: Item) =>
    p.data.item_types.find((type) => type.id === item.type_id)?.name ?? item.type_id;
  const matches = createMemo(() => {
    const query = search().trim().toLocaleLowerCase();
    return p.data.items
      .filter((item) => !type() || item.type_id === type())
      .filter((item) => `${item.name} ${item.id}`.toLocaleLowerCase().includes(query))
      .sort((a, b) => a.name.localeCompare(b.name));
  });
  const newTypes = () => {
    const chosen = p.data.item_types.filter((t) => t.id === type());
    return chosen.length ? chosen : p.data.item_types;
  };
  return (
    <section {...stylex.attrs(common.screen)}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Content</p>
          <h1 {...stylex.attrs(styles.heading)}>Shared content</h1>
          <p {...stylex.attrs(common.muted)}>
            Content that several pages use. Change it once here, and every page follows.
          </p>
        </div>
        <button
          {...stylex.attrs(common.button, common.primary)}
          disabled={!p.data.item_types.length}
          onClick={() => setCreating(true)}
        >
          New shared item
        </button>
      </header>
      <Show
        when={p.data.item_types.length}
        fallback={
          <p {...stylex.attrs(common.notice)}>
            {p.data.access.role === "admin"
              ? "Create an item type first, under System. It says which fields a teacher, category or footer has."
              : "An administrator must create an item type before you can add shared content."}
          </p>
        }
      >
        <div {...stylex.attrs(common.filters)}>
          <input
            {...stylex.attrs(common.control, common.filter)}
            type="search"
            aria-label="Search shared items"
            placeholder="Search by name or ID"
            onInput={(e) => setSearch(e.currentTarget.value)}
          />
          <select
            {...stylex.attrs(common.control, common.filter)}
            aria-label="Filter by type"
            onChange={(e) => setType(e.currentTarget.value)}
          >
            <option value="">All types</option>
            <For each={p.data.item_types}>
              {(type) => <option value={type.id}>{type.name}</option>}
            </For>
          </select>
          <span role="status">
            {matches().length === 1 ? "1 shared item" : `${matches().length} shared items`}
          </span>
        </div>
        <Show
          when={matches().length}
          fallback={<p {...stylex.attrs(common.muted)}>No shared items here yet.</p>}
        >
          <ul {...stylex.attrs(styles.list, styles.table)} aria-label="Shared items">
            <For each={matches()}>
              {(item) => (
                <li {...stylex.attrs(styles.row, styles.tableRow)}>
                  <button {...stylex.attrs(styles.open)} onClick={() => p.shared.open(item.id)}>
                    <strong>{item.name}</strong>
                    <span {...stylex.attrs(styles.detail)}>{typeName(item)}</span>
                  </button>
                  <Status item={item} />
                </li>
              )}
            </For>
          </ul>
        </Show>
      </Show>
      <Show when={creating()}>
        <NewItemDialog
          types={newTypes()}
          shared={p.shared}
          pages={p.data.pages}
          media={p.data.media}
          onMediaUploaded={p.onRefresh}
          onCreated={(item) => p.shared.open(item.id)}
          onClose={() => setCreating(false)}
        />
      </Show>
    </section>
  );
}

/** Pages that use an item: the live ones, or those that are planned. */
export function UsesList(p: {
  uses: Pick<ItemUses, "hidden"> & { pages: (PageLink & { publish_at?: number | null })[] };
  label?: string;
  onOpenPage?: (id: string) => void;
}) {
  return (
    <>
      <ul {...stylex.attrs(styles.list)} aria-label={p.label ?? "Live pages"}>
        <For each={p.uses.pages} keyed={(page) => page.id}>
          {(page) => (
            <li {...stylex.attrs(styles.row, styles.sideRow)}>
              <span>
                {page().title}
                <span {...stylex.attrs(styles.detail)}>{page().slug}</span>
                <Show when={page().publish_at !== undefined}>
                  <span {...stylex.attrs(styles.detail)}>
                    {page().publish_at
                      ? `Goes live ${formatTime(page().publish_at!)}`
                      : "Draft, no date"}
                  </span>
                </Show>
              </span>
              <Show when={p.onOpenPage}>
                {(open) => (
                  <button
                    {...stylex.attrs(common.button)}
                    type="button"
                    aria-label={`Open ${page().title}`}
                    onClick={() => open()(page().id)}
                  >
                    Open
                  </button>
                )}
              </Show>
            </li>
          )}
        </For>
      </ul>
      <Show when={p.uses.hidden}>
        <p {...stylex.attrs(common.muted)}>
          {p.uses.pages.length ? "And " : ""}
          {p.uses.hidden} {p.uses.hidden === 1 ? "page" : "pages"} you don't have access to.
        </p>
      </Show>
    </>
  );
}

const total = (uses: { pages: PageLink[]; hidden: number }) => uses.pages.length + uses.hidden;
export const countPages = (uses: ItemUses) =>
  total(uses) === 1 ? "1 live page" : `${total(uses)} live pages`;

type Confirming = "publish" | "submit" | "unpublish";

function ItemEditor(p: Props & { item: Item }) {
  // The editor is remounted per item, so it seeds its draft from props once.
  const [draft, setDraft] = createSignal(untrack(() => structuredClone(p.item)));
  const [dirty, setDirty] = createSignal(false);
  const { busy, error, setError, run } = createAction();
  /** The draft that someone else saved. A save from here counts only once it has answered. */
  const newer = () => (busy() ? undefined : newerThan(draft().revision, p.elsewhere));
  const [rejected, setRejected] = createSignal(false);
  const [confirming, setConfirming] = createSignal<Confirming>("publish");
  const [message, setMessage] = createSignal("");
  const id = untrack(() => p.item.id);
  const uses = createRequest(() => api.itemUses(id));
  let dialog!: HTMLDialogElement;
  const type = () => p.data.item_types.find((type) => type.id === draft().type_id);
  const role = () => p.data.access.role;
  const review = () => p.data.item_reviews.find((review) => review.id === id);
  const issues = createMemo(() => (rejected() ? itemIssues(draft(), type()) : []));
  function markDirty(value: boolean) {
    setDirty(value);
    p.onDirty(value);
  }
  function update(value: Item) {
    setDraft(value);
    markDirty(true);
  }
  function changeField(name: string, value: FieldValue | undefined) {
    update({ ...draft(), fields: setField(draft().fields, name, value) });
  }
  async function save() {
    setRejected(false);
    try {
      const saved = await p.onSave(draft());
      setDraft(structuredClone(saved));
      markDirty(false);
      return saved;
    } catch (e) {
      if (e instanceof ApiError && e.status === 400) setRejected(true);
      throw e;
    }
  }
  const runAndReload = (action: () => Promise<unknown>) =>
    run(async () => {
      await action();
      await Promise.all([p.onRefresh(), uses.refetch()]);
    });
  function ask(action: Confirming) {
    setError("");
    setConfirming(action);
    void uses.refetch();
    dialog.showModal();
  }
  const confirmed = () =>
    runAndReload(async () => {
      if (confirming() === "unpublish") {
        const result = await api.unpublishItem(id);
        // Unpublishing never changes the draft, so unsaved edits stay in place.
        setDraft({ ...draft(), published_revision: result.published_revision });
      } else {
        const saved = dirty() ? await save() : draft();
        if (confirming() === "submit") await api.submitItem(saved, message());
        else setDraft(structuredClone(await api.publishItem(saved)));
      }
      dialog.close();
      setMessage("");
    });
  async function remove() {
    if (busy() || !confirm(`Move ${draft().name} to the trash? Administrators can restore it.`))
      return;
    await run(async () => {
      await api.deleteItem(id);
      markDirty(false);
      p.onClose();
      await p.onRefresh();
    });
  }
  const verb = () =>
    ({ publish: "Publish", submit: "Submit", unpublish: "Unpublish" })[confirming()];
  return (
    <section {...stylex.attrs(common.screen)}>
      <header {...stylex.attrs(styles.header)}>
        <div>
          <p {...stylex.attrs(common.eyebrow)}>Shared content / {type()?.name}</p>
          <h1 {...stylex.attrs(styles.heading)}>{draft().name || "Unnamed shared item"}</h1>
          <p {...stylex.attrs(common.muted)}>
            ID <code>{id}</code>
          </p>
        </div>
        <div {...stylex.attrs(styles.actions)}>
          <OpenBadge elsewhere={p.elsewhere} />
          <Status item={draft()} />
          <Show when={dirty()}>
            <span {...stylex.attrs(common.badge)} role="status" data-status="unsaved">
              Unsaved changes
            </span>
          </Show>
          <button
            {...stylex.attrs(common.button)}
            disabled={busy() || !!newer()}
            onClick={() => void runAndReload(save)}
          >
            Save draft
          </button>
          <button
            {...stylex.attrs(common.button, p.data.access.role !== "admin" && common.primary)}
            disabled={busy() || !!newer()}
            onClick={() => ask("submit")}
          >
            Submit for review
          </button>
          <Show when={role() !== "editor" && draft().published_revision !== null}>
            <button
              {...stylex.attrs(common.button)}
              disabled={busy()}
              onClick={() => ask("unpublish")}
            >
              Unpublish
            </button>
          </Show>
          <Show when={role() === "admin"}>
            <button
              {...stylex.attrs(common.button, common.primary)}
              disabled={busy() || !!newer()}
              onClick={() => ask("publish")}
            >
              Publish
            </button>
            <button
              {...stylex.attrs(common.button, common.danger)}
              aria-label="Delete shared item"
              disabled={busy()}
              onClick={() => void remove()}
            >
              Delete
            </button>
          </Show>
        </div>
      </header>
      <Show when={newer()}>
        {(newer) => (
          <div {...stylex.attrs(styles.strip)}>
            <NewerDraft
              draft={newer()}
              me={p.elsewhere.me}
              unsaved={dirty()}
              screen="Shared content: item editor"
              onLoad={() => p.elsewhere.onLoad()}
            />
          </div>
        )}
      </Show>
      <Show when={review()}>
        {(review) => (
          <div {...stylex.attrs(styles.strip)}>
            <StatusStrip
              warning={review().status === "changes_requested"}
              feedback={review().feedback}
            >
              <strong>{reviewLabel(review())}</strong>
              <span>Submitted revision {review().content.item.revision}</span>
              <Show when={dirty() || review().content.item.revision !== draft().revision}>
                <span>Draft changed. Submit it again to have the changes reviewed.</span>
              </Show>
            </StatusStrip>
          </div>
        )}
      </Show>
      <Show when={error() && !(newer() && error() === STALE)}>
        <ErrorAlert message={error()} screen="Shared content: item editor" />
      </Show>
      <div {...stylex.attrs(styles.layout)}>
        <div {...stylex.attrs(common.panel)} inert={busy()}>
          <label {...stylex.attrs(common.label)}>
            Name *
            <input
              {...stylex.attrs(common.control)}
              required
              value={draft().name}
              onInput={(e) => update({ ...draft(), name: e.currentTarget.value })}
            />
          </label>
          {/* Rows follow field names, which keep their identity when bootstrap reloads. */}
          <For each={type()?.fields.map((field) => field.name)}>
            {(name) => {
              const field = untrack(() => type()!.fields.find((f) => f.name === name)!);
              return (
                <FieldInput
                  path={`item/${name}`}
                  issues={issues()}
                  field={field}
                  value={draft().fields[name]}
                  pages={p.data.pages}
                  media={p.data.media}
                  shared={p.shared}
                  onMediaUploaded={p.onRefresh}
                  onChange={(value) => changeField(name, value)}
                />
              );
            }}
          </For>
        </div>
        <aside {...stylex.attrs(styles.side)}>
          <section {...stylex.attrs(common.panel)} aria-label="Where it is used">
            <Show
              when={uses.value()}
              fallback={
                <p {...stylex.attrs(common.muted)}>
                  {uses.error() ? "Could not load the pages that use it." : "Loading…"}
                </p>
              }
            >
              {(found) => (
                <>
                  <h2 {...stylex.attrs(styles.sideHeading)}>Used on {countPages(found())}</h2>
                  <UsesList uses={found()} onOpenPage={p.onOpenPage} />
                  <Show when={total(found().planned)}>
                    {(count) => (
                      <>
                        <h2 {...stylex.attrs(styles.sideHeading, styles.planned)}>
                          Planned for {count()} {count() === 1 ? "page" : "pages"}
                        </h2>
                        <UsesList
                          uses={found().planned}
                          label="Planned pages"
                          onOpenPage={p.onOpenPage}
                        />
                      </>
                    )}
                  </Show>
                  <p {...stylex.attrs(common.muted, styles.detail)}>
                    Your app may also fetch this item by its ID, which is not counted here.
                  </p>
                </>
              )}
            </Show>
          </section>
          <ItemHistory
            item={draft()}
            data={p.data}
            onRestore={({ content }) => {
              update({
                ...draft(),
                name: content.item.name,
                fields: structuredClone(content.item.fields),
              });
              setError("");
            }}
          />
        </aside>
      </div>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="item-confirm-heading"
        onCancel={(e) => {
          if (busy()) e.preventDefault();
        }}
      >
        <h2 id="item-confirm-heading" {...stylex.attrs(common.heading)}>
          {verb()} {draft().name}
          {confirming() === "submit" ? " for review?" : "?"}
        </h2>
        <Show when={confirming() === "submit"}>
          <MessageField value={message()} disabled={busy()} onChange={setMessage} />
        </Show>
        <Show
          when={!uses.loading() && uses.value()}
          fallback={
            <p {...stylex.attrs(common.muted)}>
              {uses.error()
                ? "Could not check which pages use it."
                : "Checking which pages use it…"}
            </p>
          }
        >
          {(found) => (
            <>
              <p {...stylex.attrs(common.notice)}>
                {confirming() === "unpublish"
                  ? `It disappears from ${countPages(found())} at once. The draft is kept.`
                  : confirming() === "submit"
                    ? `Once approved, it changes ${countPages(found())} at once.`
                    : `It changes ${countPages(found())} at once.`}
              </p>
              <UsesList uses={found()} />
            </>
          )}
        </Show>
        <Show when={dirty() && confirming() !== "unpublish"}>
          <p {...stylex.attrs(common.muted)}>Unsaved changes will be saved first.</p>
        </Show>
        <Show when={error()}>
          <ErrorAlert message={error()} screen="Shared content: confirm dialog" />
        </Show>
        <div {...stylex.attrs(styles.footer)}>
          <button {...stylex.attrs(common.button)} disabled={busy()} onClick={() => dialog.close()}>
            Cancel
          </button>
          <button
            {...stylex.attrs(
              common.button,
              confirming() === "unpublish" && common.danger,
              confirming() !== "unpublish" && common.primary,
            )}
            disabled={busy() || uses.loading()}
            onClick={() => void confirmed()}
          >
            {busy() ? "Working…" : `${verb()} shared item`}
          </button>
        </div>
      </dialog>
    </section>
  );
}

function ItemHistory(p: {
  item: Item;
  data: Bootstrap;
  /** Puts an earlier version's content into the unsaved draft. */
  onRestore: (version: ItemVersion) => void;
}) {
  const [version, setVersion] = createSignal<ItemVersion>();
  let dialog!: HTMLDialogElement;
  const reviewed = () => p.data.item_reviews.find((review) => review.id === p.item.id);
  // Reload whenever the item is published or reviewed.
  const {
    value: entries,
    error,
    setError,
  } = createLatest(
    () => api.itemHistory(untrack(() => p.item.id)),
    () => [p.item.id, p.item.published_revision, reviewed()?.submission_id, reviewed()?.status],
  );
  async function view(entry: HistoryEvent) {
    setError(undefined);
    try {
      setVersion(await api.itemVersion(p.item.id, entry.id));
      dialog.showModal();
    } catch (e) {
      setError(e);
    }
  }
  return (
    <section {...stylex.attrs(common.panel)} aria-label="History">
      <h2 {...stylex.attrs(styles.sideHeading)}>History</h2>
      <Loading>
        <Show when={error()}>
          <ErrorAlert message={errorMessage(error())} screen="Shared content: history" />
        </Show>
        <Show when={entries()?.length === 0}>
          <p {...stylex.attrs(common.muted)}>Not published or reviewed yet.</p>
        </Show>
        <ul {...stylex.attrs(styles.list)} aria-label="Shared item history">
          <For each={entries()} keyed={(entry) => entry.id}>
            {(entry) => (
              <li {...stylex.attrs(styles.row, styles.sideRow)}>
                <span>
                  {eventLabel(entry())}
                  <span {...stylex.attrs(styles.detail)}>
                    Revision {entry().revision} · {entry().by} · {formatTime(entry().at)}
                  </span>
                  <Show when={entry().message || entry().feedback}>
                    <span {...stylex.attrs(styles.detail)}>
                      {entry().message || entry().feedback}
                    </span>
                  </Show>
                </span>
                <Show when={entry().event === "published"}>
                  <button
                    {...stylex.attrs(common.button)}
                    aria-label={`View revision ${entry().revision} published ${formatTime(entry().at)}`}
                    onClick={() => void view(entry())}
                  >
                    View
                  </button>
                </Show>
              </li>
            )}
          </For>
        </ul>
      </Loading>
      <dialog
        ref={(element) => {
          dialog = element;
        }}
        {...stylex.attrs(common.dialog)}
        aria-labelledby="item-version-heading"
      >
        <Show when={version()}>
          {(v) => (
            <>
              <h2 id="item-version-heading" {...stylex.attrs(common.heading)}>
                {v().content.item.name}
              </h2>
              <p {...stylex.attrs(common.muted)}>
                Revision {v().entry.revision}, published by {v().entry.by}{" "}
                {formatTime(v().entry.at)}
              </p>
              <div {...stylex.attrs(styles.version)}>
                <FieldValues
                  fields={v().content.item_type.fields}
                  values={v().content.item.fields}
                  media={v().content.media}
                  links={p.data.pages}
                  items={p.data.items}
                />
              </div>
              <p {...stylex.attrs(common.notice)}>
                Restoring copies this version into the draft. Nothing goes live until you save and
                publish or submit it.
              </p>
              <div {...stylex.attrs(styles.footer)}>
                <button {...stylex.attrs(common.button)} onClick={() => dialog.close()}>
                  Close
                </button>
                <button
                  {...stylex.attrs(common.button, common.primary)}
                  onClick={() => {
                    p.onRestore(v());
                    dialog.close();
                  }}
                >
                  Restore into draft
                </button>
              </div>
            </>
          )}
        </Show>
      </dialog>
    </section>
  );
}
