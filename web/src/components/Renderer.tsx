import { For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import type {
  Component,
  ComponentType,
  Field,
  Fields,
  Item,
  Media,
  PageLink,
  Region,
  RendererName,
} from "../types";
import { RichText, RichTextNode } from "./RichText";
import { richTextDocument, safeHref } from "../lib/richtext";
import { common } from "../common.stylex";
import { fileUrl, findMedia } from "../lib/api";
import { imageAttributes, thumbnailUrl } from "../lib/images";
import { entries, formatDate, referencedIds, text } from "../lib/fields";
const styles = stylex.create({
  render: { padding: "70px clamp(30px, 8vw, 90px)" },
  heading: {
    fontFamily: "Georgia, serif",
    margin: "0 0 15px",
    lineHeight: 1.04,
  },
  h1: { fontSize: "clamp(42px, 7vw, 76px)" },
  h2: { fontSize: 38 },
  paragraph: {
    whiteSpace: "pre-line",
    lineHeight: 1.65,
    maxWidth: 680,
    color: "#58524c",
  },
  button: {
    display: "inline-block",
    padding: "11px 17px",
    borderRadius: 7,
    marginTop: 12,
  },
  hero: { backgroundColor: "var(--site-tint)", paddingBlock: 100 },
  text: { maxWidth: 850, margin: "auto" },
  callout: {
    margin: 35,
    backgroundColor: "#282521",
    color: "white",
    borderRadius: 13,
    display: "flex",
    justifyContent: "space-between",
    alignItems: "center",
    padding: 45,
  },
  calloutParagraph: { color: "#d1cbc4" },
  image: { display: "block", maxWidth: "100%", height: "auto", borderRadius: 10, marginBottom: 24 },
  file: { color: "inherit" },
  thumbnail: { display: "block", maxWidth: 160, maxHeight: 120, borderRadius: 4 },
  cards: { backgroundColor: "#f6f1e8" },
  cardGrid: {
    display: "grid",
    gridTemplateColumns: {
      default: "repeat(3, 1fr)",
      "@media (max-width: 720px)": "1fr",
    },
    gap: 13,
  },
  // The connected app decides how nested components look; here an edge shows what is inside.
  inside: {
    paddingLeft: 24,
    backgroundColor: "#f6f1e8",
  },
  card: {
    backgroundColor: "white",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "#ddd6cb",
    borderRadius: 10,
    padding: 25,
  },
});
/**
 * `media` resolves alt text for the media IDs that components reference, and `links`
 * resolves page fields to current paths; a page missing from `links` shows as text.
 * `items` resolves shared items to their names; an item missing from it is left out.
 */
export type Resolved = { media: Media[]; links?: PageLink[]; items?: Pick<Item, "id" | "name">[] };
type Props = Resolved & { component: Component; definition: ComponentType };
function Image(p: Props & { name: string; thumbnail?: boolean }) {
  const field = () => p.definition.fields.find((f) => f.name === p.name && f.kind === "media");
  const item = () => field() && findMedia(p.media, text(p.component.fields[p.name]));
  const small = () => p.thumbnail && !field()?.display_size;
  return (
    <Show when={item()}>
      {(item) => (
        <img
          {...stylex.attrs(small() ? styles.thumbnail : styles.image)}
          {...(small()
            ? { src: thumbnailUrl(item()) }
            : imageAttributes(item(), field()?.display_size))}
          alt={item().alt}
        />
      )}
    </Show>
  );
}
/** The PDF in a file field named `file`, as a download link. */
function File(p: Props & { callout?: boolean }) {
  const field = () => p.definition.fields.find((f) => f.name === "file" && f.kind === "file");
  return (
    <Show when={field() && text(p.component.fields.file)}>
      <p {...stylex.attrs(styles.paragraph, p.callout && styles.calloutParagraph)}>
        <FieldValue {...p} name="file" />
      </p>
    </Show>
  );
}
/** One value of any field kind as reader-facing content. */
export function Value(
  p: Resolved & {
    field?: Field;
    value: Fields[string] | undefined;
    inline?: boolean;
    fallback?: string;
  },
) {
  const shown = (): JSX.Element => {
    const value = p.value;
    const field = p.field;
    if (field?.kind === "boolean") return value === true ? "Yes" : "No";
    if (typeof value === "number") return String(value);
    if (field?.kind === "group") {
      const list = entries(value);
      if (!list.length) return p.fallback;
      return (
        <ol>
          <For each={list}>
            {(entry) => (
              <li>
                <For each={field.fields ?? []}>
                  {(sub) => (
                    <Show when={entry[sub.name] !== undefined && entry[sub.name] !== ""}>
                      <div>
                        <strong>{sub.label}: </strong>
                        <Value
                          field={sub}
                          value={entry[sub.name]}
                          media={p.media}
                          links={p.links}
                          items={p.items}
                        />
                      </div>
                    </Show>
                  )}
                </For>
              </li>
            )}
          </For>
        </ol>
      );
    }
    if (field?.kind === "item" || field?.kind === "items")
      return (
        referencedIds(value)
          .flatMap((id) => p.items?.find((item) => item.id === id)?.name ?? [])
          .join(", ") || p.fallback
      );
    if (field?.kind === "pages") {
      const ids = referencedIds(value);
      return ids.length ? (
        <ul>
          <For each={ids}>
            {(id) => (
              <li>
                <PageLinkValue id={id} links={p.links} />
              </li>
            )}
          </For>
        </ul>
      ) : (
        p.fallback
      );
    }
    const raw = text(value);
    if (!raw) return p.fallback;
    switch (field?.kind) {
      case "richtext":
        return <RichText value={raw} config={field.richtext} inline={p.inline} />;
      case "media": {
        const item = findMedia(p.media, raw);
        return item ? (
          <img {...stylex.attrs(styles.thumbnail)} src={thumbnailUrl(item)} alt={item.alt} />
        ) : (
          p.fallback
        );
      }
      case "file": {
        const item = findMedia(p.media, raw);
        // Its public address is gone while it is for members.
        if (item?.audience) return item.filename;
        return item ? (
          <a {...stylex.attrs(styles.file)} href={fileUrl(item)}>
            {item.filename}
          </a>
        ) : (
          p.fallback
        );
      }
      case "date":
        return formatDate(raw);
      case "select":
        return field.options?.find((option) => option.value === raw)?.label ?? raw;
      case "page":
        return <PageLinkValue id={raw} links={p.links} />;
      default:
        return raw;
    }
  };
  return <>{shown()}</>;
}
/** A page field as a link to the page's current path, or its ID while unpublished. */
function PageLinkValue(p: { id: string; links?: PageLink[]; children?: JSX.Element }) {
  const link = () => p.links?.find((link) => link.id === p.id);
  return (
    <Show when={link()} fallback={p.children ?? p.id}>
      {(link) => <a href={link().slug}>{p.children ?? link().title}</a>}
    </Show>
  );
}
function FieldValue(p: Props & { name: string; inline?: boolean; fallback?: string }) {
  return (
    <Value
      field={p.definition.fields.find((field) => field.name === p.name)}
      value={p.component.fields[p.name]}
      media={p.media}
      links={p.links}
      items={p.items}
      inline={p.inline}
      fallback={p.fallback}
    />
  );
}
function Body(p: Props & { callout?: boolean }) {
  return (
    <Show
      when={p.definition.fields.find((f) => f.name === "body")?.kind === "richtext"}
      fallback={
        <p {...stylex.attrs(styles.paragraph, p.callout && styles.calloutParagraph)}>
          {text(p.component.fields.body)}
        </p>
      }
    >
      <div {...stylex.attrs(styles.paragraph, p.callout && styles.calloutParagraph)}>
        <FieldValue {...p} name="body" />
      </div>
    </Show>
  );
}
const Link = (p: { href?: string; children: JSX.Element }) => (
  <Show when={safeHref(p.href)}>
    {(href) => (
      <a {...stylex.attrs(common.primary, styles.button)} href={href()}>
        {p.children}
      </a>
    )}
  </Show>
);
function componentsInTemplateOrder(components: Component[], regions: { name: string }[]) {
  const order = new Map(regions.map((region, index) => [region.name, index]));
  return components
    .map((component, index) => ({ component, index }))
    .sort(
      (a, b) =>
        (order.get(a.component.region) ?? regions.length) -
          (order.get(b.component.region) ?? regions.length) || a.index - b.index,
    )
    .map(({ component }) => component);
}
const renderers: Record<RendererName, (p: Props) => JSX.Element> = {
  hero: (p) => (
    <section {...stylex.attrs(styles.render, styles.hero)}>
      <Image {...p} name="image" />
      <p {...stylex.attrs(common.eyebrow, styles.paragraph)}>
        <FieldValue {...p} name="eyebrow" inline />
      </p>
      <h1 {...stylex.attrs(styles.heading, styles.h1)}>
        <FieldValue {...p} name="title" inline fallback="Untitled hero" />
      </h1>
      <Body {...p} />
      <File {...p} />
      <Link href={text(p.component.fields.button_url)}>
        <FieldValue {...p} name="button_label" inline />
      </Link>
    </section>
  ),
  text: (p) => (
    <section {...stylex.attrs(styles.render, styles.text)}>
      <Image {...p} name="image" />
      <h2 {...stylex.attrs(styles.heading, styles.h2)}>
        <FieldValue {...p} name="title" inline fallback="Untitled section" />
      </h2>
      <Body {...p} />
      <File {...p} />
    </section>
  ),
  callout: (p) => (
    <section {...stylex.attrs(styles.render, styles.callout)}>
      <div>
        <Image {...p} name="image" />
        <h2 {...stylex.attrs(styles.heading, styles.h2)}>
          <FieldValue {...p} name="title" inline fallback="A useful callout" />
        </h2>
        <Body {...p} callout />
        <File {...p} callout />
      </div>
      <Link href={text(p.component.fields.button_url)}>
        <FieldValue {...p} name="button_label" inline />
      </Link>
    </section>
  ),
  cards: (p) => {
    const body = () => p.definition.fields.find((f) => f.name === "body");
    const group = () => p.definition.fields.find((f) => f.kind === "group");
    return (
      <section {...stylex.attrs(styles.render, styles.cards)}>
        <h2 {...stylex.attrs(styles.heading, styles.h2)}>
          <FieldValue {...p} name="title" inline fallback="Cards" />
        </h2>
        <div {...stylex.attrs(styles.cardGrid)} data-card-grid="">
          <Show
            when={!group()}
            fallback={
              <For each={entries(p.component.fields[group()!.name])} fallback={<p>Add a card</p>}>
                {(card) => <Card {...p} card={card} group={group()!} />}
              </For>
            }
          >
            {/* Definitions from before group fields keep one body line or rich-text block per card. */}
            <Show
              when={body()?.kind !== "richtext"}
              fallback={
                <For each={richTextDocument(text(p.component.fields.body)).content}>
                  {(node) => (
                    <article {...stylex.attrs(styles.card)}>
                      <RichTextNode node={node} config={body()?.richtext} />
                    </article>
                  )}
                </For>
              }
            >
              <For
                each={
                  text(p.component.fields.body).split("\n").filter(Boolean).length
                    ? text(p.component.fields.body).split("\n").filter(Boolean)
                    : ["Add one card per line"]
                }
              >
                {(item) => <article {...stylex.attrs(styles.card)}>{item}</article>}
              </For>
            </Show>
          </Show>
        </div>
      </section>
    );
  },
  external: (p) => (
    <section {...stylex.attrs(styles.render, styles.cards)}>
      <p {...stylex.attrs(common.eyebrow)}>External component · {p.definition.id}</p>
      <h2 {...stylex.attrs(styles.heading, styles.h2)}>{p.definition.name}</h2>
      <p {...stylex.attrs(styles.paragraph)}>
        Content preview. The connected app controls this component's appearance.
      </p>
      <FieldValues
        fields={p.definition.fields}
        values={p.component.fields}
        media={p.media}
        links={p.links}
        items={p.items}
      />
    </section>
  ),
};
/** Every field with its label and value. */
export function FieldValues(p: Resolved & { fields: Field[]; values: Fields }) {
  return (
    <dl>
      <For each={p.fields}>
        {(field) => (
          <>
            <dt>
              <strong>{field.label}</strong>
            </dt>
            <dd {...stylex.attrs(styles.paragraph)}>
              <Value
                field={field}
                value={p.values[field.name]}
                media={p.media}
                links={p.links}
                items={p.items}
                fallback="Not set"
              />
            </dd>
          </>
        )}
      </For>
    </dl>
  );
}
/** One card from a group entry: its title, then its other fields, linked when `link` names a page. */
function Card(p: Props & { card: Fields; group: Field }) {
  const sub = (name: string) => p.group.fields?.find((f) => f.name === name);
  const rest = () => (p.group.fields ?? []).filter((f) => f.name !== "title" && f.name !== "link");
  return (
    <article {...stylex.attrs(styles.card)}>
      <h3>
        <Show
          when={sub("link")?.kind === "page" && text(p.card.link)}
          fallback={text(p.card.title)}
        >
          <PageLinkValue id={text(p.card.link)} links={p.links}>
            {text(p.card.title)}
          </PageLinkValue>
        </Show>
      </h3>
      <For each={rest()}>
        {(field) => (
          <div {...stylex.attrs(styles.paragraph)}>
            <Value
              field={field}
              value={p.card[field.name]}
              media={p.media}
              links={p.links}
              items={p.items}
            />
          </div>
        )}
      </For>
    </article>
  );
}
/**
 * The components of a page, or those inside `parent`, region by region, each with its built-in
 * renderer. `wrap` puts something around each one, such as the preview's selection outline.
 */
export function Components(
  p: Resolved & {
    components: Component[];
    componentTypes: ComponentType[];
    regions: Region[];
    parent?: string;
    wrap?: (component: Component, shown: JSX.Element) => JSX.Element;
  },
): JSX.Element {
  const shown = () =>
    componentsInTemplateOrder(
      p.components.filter((component) => component.parent === p.parent),
      p.regions,
    );
  return (
    <For each={shown()}>
      {(component) => {
        const definition = untrack(() => p.componentTypes.find((c) => c.id === component.type_id));
        if (!definition) return null;
        const rendered = (
          <>
            {renderers[definition.renderer]({
              component,
              definition,
              get media() {
                return p.media;
              },
              get links() {
                return p.links;
              },
              get items() {
                return p.items;
              },
            })}
            <Show when={definition.regions?.length}>
              <div {...stylex.attrs(definition.renderer === "external" && styles.inside)}>
                <Components {...p} regions={definition.regions ?? []} parent={component.id} />
              </div>
            </Show>
          </>
        );
        return p.wrap ? p.wrap(component, rendered) : rendered;
      }}
    </For>
  );
}
