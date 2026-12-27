import * as stylex from "@stylexjs/stylex";

/** What the page editor's bars, panels and dialogs share. */
export const editor = stylex.create({
  actions: {
    display: "flex",
    gap: { default: 8, "@media (max-width: 720px)": 10 },
    alignItems: "center",
    flexWrap: { default: null, "@media (max-width: 1050px)": "wrap" },
  },
  dialogActions: { marginTop: 16 },
});
