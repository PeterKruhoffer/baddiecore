import type { ComponentPropsWithoutRef, ElementType, ReactNode } from "react";
import type { FieldSource, FileOptions, ImageOptions, RichTextOptions, TextField } from "./fields.js";
import type { Component, Content, RegionNames } from "./server.js";

/** The element or component to render, and its own props. */
type As<Element extends ElementType, Own> = { as?: Element } & Own &
  Omit<ComponentPropsWithoutRef<Element>, keyof Own | "as" | "children" | "dangerouslySetInnerHTML">;
type Shows<Fields extends object> = { source: FieldSource<Fields>; field: TextField<Fields> };

export function BaddieComponent(props: { component: { id: string }; children?: ReactNode }): ReactNode;
/**
 * Renders the components in a region of the page, or of `parent`, in a `div` unless `as` says
 * otherwise. `children` renders one component.
 */
export function Region<Names extends string = string, Element extends ElementType = "div">(
  props: As<
    Element,
    {
      content: Pick<Content, "page">;
      name: NoInfer<Names>;
      parent?: { id: string } & RegionNames<Names>;
      // Written as a method, so it may take your own union of component types.
      children(component: Component): ReactNode;
    }
  >,
): ReactNode;
/** Wraps one item from `sharedItems`, so edits inside it change the item instead of the component. */
export function SharedItem(props: { item: { id: string }; children?: ReactNode }): ReactNode;
export function BaddieBridge(props: { cmsOrigin: string }): null;
/** A text or textarea field, in a `span` unless `as` says otherwise. */
export function Text<Fields extends object, Element extends ElementType = "span">(
  props: As<Element, Shows<Fields>>,
): ReactNode;
/** A rich-text field, in a `div` unless `as` says otherwise. */
export function RichText<Fields extends object, Element extends ElementType = "div">(
  props: As<Element, Shows<Fields> & RichTextOptions>,
): ReactNode;
/** A media field, with its alt text from the library. Other props go to the `img`. */
export function Image<Fields extends object>(
  props: Shows<Fields> &
    ImageOptions &
    Omit<ComponentPropsWithoutRef<"img">, "src" | "children" | keyof ImageOptions>,
): ReactNode;
/** A file field, as a download link that shows the filename unless it has children. Other props go to the `a`. */
export function File<Fields extends object>(
  props: Shows<Fields> &
    FileOptions &
    Omit<ComponentPropsWithoutRef<"a">, "href" | keyof FileOptions>,
): ReactNode;
