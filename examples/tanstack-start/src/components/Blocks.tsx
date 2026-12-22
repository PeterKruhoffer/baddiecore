import { BaddieBlock, Image, RichText, Text } from "@baddiecore/kit/react";
import type { Block, Content } from "@baddiecore/kit/server";

// Your components' fields, as defined in the CMS. A misspelled field below is a type error.
type Hero = Block<{ title: string; body?: string; image?: string }, "hero">;
type TextBlock = Block<{ title: string; body?: string }, "text">;

type Props = { content: Content; cmsUrl: string };

/**
 * Renders one block with your own component. Text, RichText and Image show a field
 * and let editors change it on the page.
 */
function render(block: Hero | TextBlock, { content, cmsUrl }: Props) {
  switch (block.component_id) {
    case "hero":
      return (
        <header>
          <Text as="h1" block={block} field="title" />
          <RichText block={block} field="body" />
          <Image
            block={block}
            field="image"
            media={content.media}
            cmsUrl={cmsUrl}
            style={{ maxWidth: "100%" }}
          />
        </header>
      );
    case "text":
      return (
        <section>
          <Text as="h2" block={block} field="title" />
          <RichText block={block} field="body" />
        </section>
      );
  }
}

/** Renders a page's blocks region by region. Use it on published pages too. */
export function Blocks(props: Props) {
  const { page, template } = props.content;
  return template.regions.map((region) => (
    <div key={region.name}>
      {page.blocks
        .filter((block) => block.region === region.name)
        .map((block) => (
          <BaddieBlock key={block.id} block={block}>
            {/* Unknown IDs render visibly, so a missing renderer never hides content silently. */}
            {render(block as Hero | TextBlock, props) ?? <p>No renderer for {block.component_id}</p>}
          </BaddieBlock>
        ))}
    </div>
  ));
}
