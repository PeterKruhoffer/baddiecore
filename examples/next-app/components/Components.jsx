import { sharedItems } from "@baddiecore/kit/fields";
import { BaddieComponent, File, Image, Region, RichText, SharedItem, Text } from "@baddiecore/kit/react";

// Map each component type to your own component. Unknown types render visibly, so
// a missing renderer never hides content silently. Text, RichText, Image
// and File show a field and let editors change it on the page.
const renderers = {
  hero: ({ component, content, cmsUrl }) => (
    <header>
      <Text as="h1" source={component} field="title" />
      <RichText source={component} field="body" cmsUrl={cmsUrl} />
      <Image
        source={component}
        field="image"
        media={content.media}
        cmsUrl={cmsUrl}
        style={{ maxWidth: "100%" }}
      />
    </header>
  ),
  text: ({ component, content, cmsUrl }) => (
    <section>
      <Text as="h2" source={component} field="title" />
      <RichText source={component} field="body" cmsUrl={cmsUrl} />
      <File source={component} field="file" media={content.media} cmsUrl={cmsUrl} />
    </section>
  ),
  // A Shared items field. Each teacher is edited here and changes on every page that shows it.
  teachers: ({ component, content, cmsUrl }) => (
    <section>
      {sharedItems(component, "teachers", content.items).map((teacher) => (
        <SharedItem key={teacher.id} item={teacher}>
          <Text as="h3" source={teacher} field="name" />
          <Text as="p" source={teacher} field="job_title" />
          <RichText source={teacher} field="biography" cmsUrl={cmsUrl} />
          <Image source={teacher} field="photo" media={teacher.media} cmsUrl={cmsUrl} width={160} />
        </SharedItem>
      ))}
    </section>
  ),
  // Components inside components: an accordion has a region for its sections, and each section
  // one for whatever it shows. The editor opens a closed <details> when something in it is selected.
  accordion: ({ component, ...page }) => (
    <section>
      <Text as="h2" source={component} field="title" />
      <Components {...page} region="sections" parent={component} />
    </section>
  ),
  "accordion-section": ({ component, ...page }) => (
    <details>
      <summary>
        <Text source={component} field="title" />
      </summary>
      <Components {...page} region="content" parent={component} />
    </details>
  ),
};

/** Renders the components in one region of the page, or of `parent`. */
function Components({ region, parent, ...page }) {
  return (
    <Region content={page.content} name={region} parent={parent}>
      {(component) => {
        const Renderer = renderers[component.type_id];
        return (
          <BaddieComponent component={component}>
            {Renderer ? (
              <Renderer component={component} {...page} />
            ) : (
              <p>No renderer for {component.type_id}</p>
            )}
          </BaddieComponent>
        );
      }}
    </Region>
  );
}

/** Renders a page region by region. Use it on published pages too. */
export function Page({ content, cmsUrl }) {
  return content.template.regions.map(({ name }) => (
    <Components key={name} region={name} content={content} cmsUrl={cmsUrl} />
  ));
}
