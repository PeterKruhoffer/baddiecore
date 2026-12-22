import type { ComponentType } from "react";
import { BaddieBlock } from "@baddiecore/kit/react";
import { richTextHtml } from "@baddiecore/kit/rich-text";
import type { Content } from "@baddiecore/kit/server";

type Fields = { title?: string; body?: string };

// Map each component ID to your own component. Unknown IDs render visibly, so
// a missing renderer never hides content silently. data-baddie-field names the
// field an element shows, so editors can type in it on the page.
const components: Record<string, ComponentType<Fields>> = {
  hero: ({ title, body }) => (
    <header>
      <h1 data-baddie-field="title">{title}</h1>
      <div data-baddie-field="body" dangerouslySetInnerHTML={{ __html: richTextHtml(body) }} />
    </header>
  ),
  text: ({ title, body }) => (
    <section>
      <h2 data-baddie-field="title">{title}</h2>
      <div data-baddie-field="body" dangerouslySetInnerHTML={{ __html: richTextHtml(body) }} />
    </section>
  ),
};

/** Renders a page's blocks region by region. Use it on published pages too. */
export function Blocks({ content }: { content: Content }) {
  return content.template.regions.map((region) => (
    <div key={region.name}>
      {content.page.blocks
        .filter((block) => block.region === region.name)
        .map((block) => {
          const Component = components[block.component_id];
          return (
            <BaddieBlock key={block.id} block={block}>
              {Component ? <Component {...(block.fields as Fields)} /> : <p>No renderer for {block.component_id}</p>}
            </BaddieBlock>
          );
        })}
    </div>
  ));
}
