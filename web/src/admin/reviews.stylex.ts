import * as stylex from "@stylexjs/stylex";

/** What the parts of the Reviews screen share. */
export const reviews = stylex.create({
  end: { marginLeft: "auto" },
  empty: { padding: 22 },
  meta: { fontSize: 12, color: "var(--muted)", overflowWrap: "anywhere" },
});
