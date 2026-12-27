import * as stylex from "@stylexjs/stylex";

/** What the page editor's bars, panels and dialogs share. */
export const editor = stylex.create({
  actions: {
    display: "flex",
    gap: { default: 8, "@media (max-width: 720px)": 10 },
    alignItems: "center",
    flexWrap: { default: null, "@media (max-width: 1050px)": "wrap" },
  },
  /** A button in the bar above the page. */
  tool: { fontSize: 13, padding: "7px 12px" },
  heading: { fontSize: 16, fontWeight: 650, margin: "0 0 12px" },
  dialogActions: { marginTop: 16 },
});
