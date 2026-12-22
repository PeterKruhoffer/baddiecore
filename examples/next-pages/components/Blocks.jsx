import { BaddieBlock, Image, RichText, Text } from "@baddiecore/kit/react";

// Map each component ID to your own component. Unknown IDs render visibly, so
// a missing renderer never hides content silently. Text, RichText and Image show
// a field and let editors change it on the page.
const components = {
  hero: ({ block, ...images }) => (
    <header>
      <Text as="h1" block={block} field="title" />
      <RichText block={block} field="body" />
      <Image block={block} field="image" style={{ maxWidth: "100%" }} {...images} />
    </header>
  ),
  text: ({ block }) => (
    <section>
      <Text as="h2" block={block} field="title" />
      <RichText block={block} field="body" />
    </section>
  ),
};

/** Renders a page's blocks region by region. Use it on published pages too. */
export function Blocks({ content, cmsUrl }) {
  return content.template.regions.map((region) => (
    <div key={region.name}>
      {content.page.blocks
        .filter((block) => block.region === region.name)
        .map((block) => {
          const Component = components[block.component_id];
          return (
            <BaddieBlock key={block.id} block={block}>
              {Component ? (
                <Component block={block} media={content.media} cmsUrl={cmsUrl} />
              ) : (
                <p>No renderer for {block.component_id}</p>
              )}
            </BaddieBlock>
          );
        })}
    </div>
  ));
}
