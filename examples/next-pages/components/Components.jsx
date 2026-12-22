import { sharedItems } from "@baddiecore/kit/fields";
import { BaddieComponent, Image, RichText, SharedItem, Text } from "@baddiecore/kit/react";

// Map each component type to your own component. Unknown types render visibly, so
// a missing renderer never hides content silently. Text, RichText and Image show
// a field and let editors change it on the page.
const renderers = {
  hero: ({ component, items, ...images }) => (
    <header>
      <Text as="h1" source={component} field="title" />
      <RichText source={component} field="body" />
      <Image source={component} field="image" style={{ maxWidth: "100%" }} {...images} />
    </header>
  ),
  text: ({ component }) => (
    <section>
      <Text as="h2" source={component} field="title" />
      <RichText source={component} field="body" />
    </section>
  ),
  // A Shared items field. Each teacher is edited here and changes on every page that shows it.
  teachers: ({ component, items, cmsUrl }) => (
    <section>
      {sharedItems(component, "teachers", items).map((teacher) => (
        <SharedItem key={teacher.id} item={teacher}>
          <Text as="h3" source={teacher} field="name" />
          <Text as="p" source={teacher} field="job_title" />
          <RichText source={teacher} field="biography" />
          <Image source={teacher} field="photo" media={teacher.media} cmsUrl={cmsUrl} width={160} />
        </SharedItem>
      ))}
    </section>
  ),
};

/** Renders a page's components region by region. Use it on published pages too. */
export function Components({ content, cmsUrl }) {
  return content.template.regions.map((region) => (
    <div key={region.name}>
      {content.page.components
        .filter((component) => component.region === region.name)
        .map((component) => {
          const Renderer = renderers[component.type_id];
          return (
            <BaddieComponent key={component.id} component={component}>
              {Renderer ? (
                <Renderer
                  component={component}
                  items={content.items}
                  media={content.media}
                  cmsUrl={cmsUrl}
                />
              ) : (
                <p>No renderer for {component.type_id}</p>
              )}
            </BaddieComponent>
          );
        })}
    </div>
  ));
}
