import * as stylex from "@stylexjs/stylex";

/** The links of the sidebar, the rows of its search results and what a tree's rows share with them. */
export const sidebar = stylex.create({
  list: { listStyleType: "none", padding: 0, margin: 0 },
  link: {
    display: "flex",
    alignItems: "center",
    justifyContent: "start",
    gap: 11,
    font: "inherit",
    fontSize: 13,
    fontWeight: 500,
    padding: "10px 12px",
    borderWidth: 0,
    borderRadius: "var(--radius)",
    textDecoration: "none",
    cursor: "pointer",
    color: { default: "var(--rail-ink)", ":hover": "var(--rail-on-ink)" },
    backgroundColor: { default: "transparent", ":hover": "var(--rail-hover)" },
  },
  count: { marginLeft: "auto", fontSize: 11, color: "var(--muted)" },
  button: {
    font: "inherit",
    fontSize: 12,
    color: { default: "var(--rail-ink)", ":hover": "var(--rail-on-ink)" },
    backgroundColor: { default: "transparent", ":hover": "var(--rail-hover)" },
    borderWidth: 0,
    borderRadius: "var(--radius)",
    padding: "6px 8px",
    width: "100%",
    minWidth: 0,
    textAlign: "left",
    cursor: "pointer",
    overflowWrap: "anywhere",
  },
  /** The link or result that is open. */
  current: {
    fontWeight: 650,
    color: "var(--rail-on-ink)",
    backgroundColor: "var(--rail-on)",
    boxShadow: "inset 4px 0 0 var(--cut)",
  },
  detail: { display: "block", color: "var(--muted)", fontSize: 11, lineHeight: 1.5, marginTop: 3 },
});

/** The height of a row with one line. */
const ROW = 28;

/**
 * The look of a tree. Every title starts right of its arrow's column, so siblings line up
 * whether or not they have rows below them, and one line per level runs down from the arrow.
 * The list has `data-tree`, which keeps the button styles of desk.css out. `--ground` is the
 * background around the tree, which hides the rows that scroll under an open section.
 */
export const tree = stylex.create({
  list: {
    isolation: "isolate",
    fontSize: 12,
    lineHeight: "16px",
    color: "var(--ink)",
    "--focus-offset": "-2px",
  },
  row: {
    display: "flex",
    alignItems: "stretch",
    minWidth: 0,
    minHeight: ROW,
    paddingLeft: 4,
    backgroundColor: {
      default: "var(--ground, var(--paper))",
      ":hover": "var(--ground-hover, var(--row-hover))",
    },
  },
  /**
   * An open section stays in view while its rows scroll. It stops at `--top`, below the sections
   * it is in. Tree.tsx sets `--below` again on sections that are taller than one line.
   */
  item: { "--below": `calc(var(--top, 0px) + ${ROW}px)` },
  open: {
    position: "sticky",
    top: "var(--top, 0px)",
    zIndex: "calc(var(--level) + 1)",
  },
  current: {
    fontWeight: 650,
    color: "var(--rail-on-ink)",
    backgroundColor: "var(--rail-on)",
    "--icon": "currentColor",
  },
  /** A row that leads to the current one. */
  above: { fontWeight: 650, color: "var(--rail-on-ink)" },
  /** A closed section with the current row in it has a pink icon. */
  holdsCurrent: { "--icon": "var(--cut)" },
  highlighted: { outline: "2px solid var(--cut)", outlineOffset: -2 },
  toggle: {
    flexShrink: 0,
    display: "grid",
    placeItems: "center",
    width: 19,
    height: ROW,
    padding: 0,
    borderWidth: 0,
    backgroundColor: "transparent",
    color: "inherit",
    cursor: "pointer",
  },
  arrow: { width: 10, height: 10 },
  arrowOpen: { transform: "rotate(90deg)" },
  button: {
    flexGrow: 1,
    display: "flex",
    alignItems: "flex-start",
    gap: 5,
    minWidth: 0,
    padding: "6px 4px 6px 3px",
    borderWidth: 0,
    font: "inherit",
    textAlign: "left",
    backgroundColor: "transparent",
    color: "inherit",
    cursor: "pointer",
    scrollMarginTop: "var(--top, 0px)",
  },
  /** A row without an arrow keeps its column free. */
  leaf: { paddingLeft: 22 },
  /** Pages have this column empty, so that only folders have a shape to look for. */
  icon: {
    flexShrink: 0,
    display: "grid",
    placeItems: "center",
    width: 14,
    height: 16,
    color: "var(--icon, var(--muted))",
  },
  text: { flexGrow: 1, minWidth: 0 },
  title: {
    display: "-webkit-box",
    WebkitBoxOrient: "vertical",
    WebkitLineClamp: 2,
    overflow: "hidden",
    overflowWrap: "anywhere",
  },
  /** The current row and those that lead to it show their whole title. */
  whole: { display: "block" },
  folder: { color: "var(--muted)" },
  more: { paddingLeft: 41, color: "var(--muted)", textDecorationLine: "underline" },
  gap: { paddingLeft: 45, color: "var(--muted)" },
  nested: {
    "--top": "var(--below)",
    marginLeft: 13,
    borderLeftWidth: 1,
    borderLeftStyle: "solid",
    borderLeftColor: "var(--line)",
  },
  /** The line beside the current row and its siblings. */
  nestedCurrent: { marginLeft: 12, borderLeftWidth: 2, borderLeftColor: "var(--cut)" },
});
