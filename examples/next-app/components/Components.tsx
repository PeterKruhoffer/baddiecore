import { groupEntries, href, pageSource, sharedItems } from "@baddiecore/kit/fields";
import { BaddieComponent, File, Image, Region, RichText, SharedItem, Text } from "@baddiecore/kit/react";
import type { Component, Content } from "@baddiecore/kit/server";

// Your components' fields, as defined in the CMS. A misspelled field below is a type error.
type Button = { button_label?: string; button_url?: string };
type Hero = Component<{ eyebrow?: string; title: string; body?: string; image?: string } & Button, "hero">;
type TextComponent = Component<{ title: string; body?: string; file?: string }, "text">;
type Callout = Component<{ title: string; body?: string } & Button, "callout">;
type Card = { title: string; body?: string; link?: string };
type Cards = Component<{ title: string; cards?: Card[] }, "cards">;
type Teachers = Component<{ teachers?: string[] }, "teachers">;
type Teacher = { job_title?: string; biography?: string; photo?: string };
// Components with regions of their own name those last.
type Accordion = Component<{ title?: string }, "accordion", "sections">;
type AccordionSection = Component<{ title: string }, "accordion-section", "content">;
type KnownComponent = Hero | TextComponent | Callout | Cards | Teachers | Accordion | AccordionSection;

type Props = { content: Content; cmsUrl: string };

/**
 * Renders one component from the page with your own code. Text, RichText, Image and File show a
 * field and let editors change it on the page.
 */
function render(component: KnownComponent, page: Props) {
  const { content, cmsUrl } = page;
  const { links, media } = content;
  switch (component.type_id) {
    case "hero":
      return (
        <header>
          <Text as="p" source={component} field="eyebrow" />
          <Text as="h1" source={component} field="title" />
          <RichText source={component} field="body" cmsUrl={cmsUrl} />
          <Text
            as="a"
            href={href(component, "button_url", { links, cmsUrl })}
            source={component}
            field="button_label"
          />
          <Image source={component} field="image" media={media} cmsUrl={cmsUrl} />
        </header>
      );
    case "text":
      return (
        <section>
          <Text as="h2" source={component} field="title" />
          <RichText source={component} field="body" cmsUrl={cmsUrl} />
          <File source={component} field="file" media={media} cmsUrl={cmsUrl} />
        </section>
      );
    case "callout":
      return (
        <aside>
          <Text as="h2" source={component} field="title" />
          <RichText source={component} field="body" cmsUrl={cmsUrl} />
          <Text
            as="a"
            href={href(component, "button_url", { links, cmsUrl })}
            source={component}
            field="button_label"
          />
        </aside>
      );
    // A group field. Each entry has fields of its own, and `link` names a page.
    case "cards":
      return (
        <section>
          <Text as="h2" source={component} field="title" />
          <ul className="cards">
            {groupEntries(component, "cards").map((card) => (
              <li key={card.path}>
                <h3>
                  <Text as="a" href={href(card, "link", { links, cmsUrl })} source={card} field="title" />
                </h3>
                <Text as="p" source={card} field="body" />
              </li>
            ))}
          </ul>
        </section>
      );
    // A Shared items field. Each teacher is edited here and changes on every page that shows it.
    case "teachers":
      return (
        <section>
          {sharedItems<Teacher>(component, "teachers", content.items).map((teacher) => (
            <SharedItem key={teacher.id} item={teacher}>
              <Text as="h3" source={teacher} field="name" />
              <Text as="p" source={teacher} field="job_title" />
              <RichText source={teacher} field="biography" cmsUrl={cmsUrl} />
              <Image source={teacher} field="photo" media={teacher.media} cmsUrl={cmsUrl} width={160} />
            </SharedItem>
          ))}
        </section>
      );
    // Components inside components: an accordion has a region for its sections, and each section
    // one for whatever it shows. The editor opens a closed <details> when something in it is selected.
    case "accordion":
      return (
        <section>
          <Text as="h2" source={component} field="title" />
          <Components {...page} region="sections" parent={component} />
        </section>
      );
    case "accordion-section":
      return (
        <details>
          <summary>
            <Text source={component} field="title" />
          </summary>
          <Components {...page} region="content" parent={component} />
        </details>
      );
  }
}

/** Renders the components in one region of the page, or of `parent`. */
function Components<Names extends string = string>({
  region,
  parent,
  ...page
}: Props & { region: NoInfer<Names>; parent?: Component<object, string, Names> }) {
  return (
    <Region content={page.content} name={region} parent={parent}>
      {(component: KnownComponent) => (
        <BaddieComponent component={component}>
          {/* Unknown types render visibly, so a missing renderer never hides content silently. */}
          {render(component, page) ?? <p>No renderer for {component.type_id}</p>}
        </BaddieComponent>
      )}
    </Region>
  );
}

/** The top of a page whose template has a `summary` and `picture` of its own, such as an article. */
type Article = { summary?: string; picture?: string };

/** Renders a page region by region, live or as a draft. */
export function Page(page: Props) {
  const { content, cmsUrl } = page;
  const article = pageSource<Article>(content);
  return (
    <>
      {content.template.fields?.some(({ name }) => name === "summary") && (
        <header>
          <Text as="h1" source={article} field="title" />
          <Text as="p" source={article} field="summary" />
          <Image source={article} field="picture" media={content.media} cmsUrl={cmsUrl} />
        </header>
      )}
      {content.template.regions.map(({ name }) => (
        <Components key={name} region={name} {...page} />
      ))}
    </>
  );
}
