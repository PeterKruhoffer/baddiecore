import * as stylex from "@stylexjs/stylex";

/** The rows of the sidebar: its page tree, definitions and search results. */
export const sidebar = stylex.create({
  list: { listStyleType: "none", padding: 0, margin: 0 },
  row: { display: "flex", alignItems: "center", minWidth: 0 },
  button: {
    font: "inherit",
    borderWidth: 0,
    borderRadius: "var(--radius)",
    padding: "8px",
    width: "100%",
    minWidth: 0,
    textAlign: "left",
    cursor: "pointer",
    overflowWrap: "anywhere",
    outlineColor: "var(--accent)",
    outlineOffset: -2,
  },
  active: { fontWeight: 600 },
  toggle: { width: 26, flexShrink: 0, padding: "8px 3px", textAlign: "center" },
  detail: { display: "block", color: "var(--muted)", fontSize: 11, lineHeight: 1.5, marginTop: 3 },
});
