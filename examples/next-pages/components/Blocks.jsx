import { BaddieBlock } from "@baddiecore/kit/react";

// Map each component ID to your own component. Unknown IDs render visibly, so
// a missing renderer never hides content silently.
const components = {
  hero: ({ title, body }) => (
    <header>
      <h1>{title}</h1>
      <p>{body}</p>
    </header>
  ),
  text: ({ title, body }) => (
    <section>
      <h2>{title}</h2>
      <p>{body}</p>
    </section>
  ),
};

/** Renders a page's blocks region by region. Use it on published pages too. */
export function Blocks({ content }) {
  return content.template.regions.map((region) => (
    <div key={region.name}>
      {content.page.blocks
        .filter((block) => block.region === region.name)
        .map((block) => {
          const Component = components[block.component_id];
          return (
            <BaddieBlock key={block.id} block={block}>
              {Component ? <Component {...block.fields} /> : <p>No renderer for {block.component_id}</p>}
            </BaddieBlock>
          );
        })}
    </div>
  ));
}
