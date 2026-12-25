import { mediaUrl } from "./api";
import type { DisplaySize, Media } from "../types";

// The widths that the server makes WebP copies in, and what it makes them of. kit/fields.js
// does the same for connected sites.
const copyWidths = [640, 1600, 2400];
const copied = ["image/webp", "image/png", "image/jpeg"];

/** The smallest copy of an image, for a small picture. */
export const thumbnailUrl = (item: Media) =>
  mediaUrl(item.id) + (copied.includes(item.content_type) ? `?w=${copyWidths[0]}` : "");

/** An `<img>` that is as large as `display` says or the image is, and loads a copy that suits the screen. */
export function imageAttributes(item: Media, display?: DisplaySize) {
  const natural = item.width && item.height ? item.height / item.width : undefined;
  const crops = !!display?.height;
  const shape = display?.height ? display.height / display.width : natural;
  const width = crops
    ? display.width
    : Math.min(display?.width ?? Infinity, item.width ?? Infinity);
  const known = Number.isFinite(width);
  const size = {
    width: known ? width : undefined,
    height: known && shape ? Math.round(width * shape) : undefined,
    // The browser would take the shape from the file where the stylesheet says `height: auto`.
    style: crops
      ? { "aspect-ratio": `${display.width} / ${display.height}`, "object-fit": "cover" as const }
      : undefined,
  };
  const src = mediaUrl(item.id);
  if (!copied.includes(item.content_type)) return { src, ...size };
  if (!item.width) return { src: `${src}?w=1600`, ...size };
  // A copy is never wider than its original, so one that reaches it is the last.
  const across = item.width;
  const last = copyWidths.findIndex((copy) => copy >= across);
  const widths = last < 0 ? copyWidths : copyWidths.slice(0, last + 1);
  // An image that is cut at the sides is wider than what shows of it.
  const shown = Math.ceil(
    crops && shape && natural ? Math.max(width, (width * shape) / natural) : width,
  );
  return {
    src: `${src}?w=${widths[1] ?? widths[0]}`,
    srcset: widths.map((copy) => `${src}?w=${copy} ${Math.min(copy, across)}w`).join(", "),
    sizes: `(max-width: ${shown}px) 100vw, ${shown}px`,
    ...size,
  };
}
