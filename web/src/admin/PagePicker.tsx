import { createContext, createMemo, createSignal, Show, useContext } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { common } from "../common.stylex";
import { referencedIds, shortDate } from "../lib/fields";
import type { Bootstrap, Field, FieldValue, PageSummary, Template } from "../types";
import { ChosenList } from "./ChosenList";
import { newestFirst, pageDates, type PageDate } from "./pageDates";
import { type Choice, Picker } from "./Picker";

/** The pages of the site, for pickers anywhere in the admin. */
interface SitePages {
  /** Newest first. */
  newest: () => PageSummary[];
  dates: () => Map<string, PageDate>;
  templates: () => Template[];
}
const SitePagesContext = createContext<SitePages>();

export function SitePagesProvider(p: { data: Bootstrap | undefined; children: JSX.Element }) {
  const templates = () => p.data?.templates ?? [];
  const dates = createMemo(() => pageDates(p.data?.pages ?? [], templates(), p.data?.edits ?? []));
  const newest = createMemo(() => [...(p.data?.pages ?? [])].sort(newestFirst(dates())));
  return <SitePagesContext value={{ newest, dates, templates }}>{p.children}</SitePagesContext>;
}

type Shared = {
  title: string;
  /** The IDs of the templates to offer pages of. None offers every page. */
  templates?: string[];
  /** The IDs of pages to leave out. */
  exclude?: string[];
  open: boolean;
  onClose: () => void;
};

function createChoices(p: { templates?: string[]; exclude?: string[]; open: boolean }) {
  const site = useContext(SitePagesContext);
  const accepted = createMemo(() =>
    site.templates().filter((t) => !p.templates?.length || p.templates.includes(t.id)),
  );
  // Building the rows of a large site takes a moment, so a closed picker has none.
  const choices = createMemo((): Choice[] => {
    if (!p.open) return [];
    const names = new Map(accepted().map((template) => [template.id, template.name]));
    const excluded = new Set(p.exclude);
    return site
      .newest()
      .filter((page) => names.has(page.template_id) && !excluded.has(page.id))
      .map((page) => {
        const date = site.dates().get(page.id);
        return {
          id: page.id,
          title: page.title,
          detail: names.size > 1 ? `${names.get(page.template_id)} · ${page.slug}` : page.slug,
          kind: page.template_id,
          warning: page.published_revision === null ? "Not live" : undefined,
          note: date?.day && `${date.saved ? "Saved " : ""}${shortDate(date.day)}`,
        };
      });
  });
  return { accepted, choices };
}

/** A dialog that picks one page. Mount it anywhere in the admin; `onChoose` gets the page's ID. */
export function PagePicker(p: Shared & { value?: string; onChoose: (id: string) => void }) {
  const { accepted, choices } = createChoices(p);
  return (
    <Picker
      title={p.title}
      choices={choices()}
      kinds={accepted()}
      kindLabel="Template"
      searchLabel="Search titles and paths"
      empty="There are no pages to choose."
      value={p.value}
      open={p.open}
      onClose={p.onClose}
      onChoose={([id]) => p.onChoose(id)}
    />
  );
}

/** A dialog that picks several pages and orders them. `onChoose` gets the whole list. */
export function PagesPicker(
  p: Shared & {
    /** The pages to start with. */
    chosen: string[];
    onChoose: (ids: string[]) => void;
  },
) {
  const { accepted, choices } = createChoices(p);
  const describe = createDescriber();
  return (
    <Picker
      title={p.title}
      choices={choices()}
      kinds={accepted()}
      kindLabel="Template"
      searchLabel="Search titles and paths"
      empty="There are no pages to choose."
      chosen={p.chosen}
      nameOf={(id) => describe(id).name}
      nouns={["page", "pages"]}
      open={p.open}
      onClose={p.onClose}
      onChoose={p.onChoose}
    />
  );
}

/** Describes a page by ID, also one that the member cannot open. */
function createDescriber() {
  const site = useContext(SitePagesContext);
  return (id: string) => {
    const page = site.newest().find((page) => page.id === id);
    return page
      ? { name: page.title, detail: page.slug, live: page.published_revision !== null }
      : { name: "A page you don't have access to", live: true };
  };
}

/** Chooses one page, or an ordered list of them. */
export function PageField(p: {
  field: Field;
  value: FieldValue | undefined;
  onChange: (value: FieldValue) => void;
}) {
  const [choosing, setChoosing] = createSignal(false);
  const describe = createDescriber();
  const many = () => p.field.kind === "pages";
  const chosen = () => referencedIds(p.value);
  const title = () => `Choose ${p.field.label.toLowerCase()}`;
  return (
    <div {...stylex.attrs(common.label)} role="group" aria-label={p.field.label}>
      <span>
        {p.field.label}
        {p.field.required ? " *" : ""}
      </span>
      <ChosenList
        ids={chosen()}
        describe={describe}
        many={many()}
        onChange={(next) => p.onChange(many() ? next : (next[0] ?? ""))}
      />
      <span>
        <button {...stylex.attrs(common.button)} type="button" onClick={() => setChoosing(true)}>
          {chosen().length ? "Change" : many() ? "Choose pages" : "Choose page"}
        </button>
      </span>
      <Show
        when={many()}
        fallback={
          <PagePicker
            title={title()}
            templates={p.field.templates}
            value={chosen()[0]}
            open={choosing()}
            onClose={() => setChoosing(false)}
            onChoose={p.onChange}
          />
        }
      >
        <PagesPicker
          title={title()}
          templates={p.field.templates}
          chosen={chosen()}
          open={choosing()}
          onClose={() => setChoosing(false)}
          onChoose={p.onChange}
        />
      </Show>
    </div>
  );
}
