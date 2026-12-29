import * as stylex from "@stylexjs/stylex";

const styles = stylex.create({
  key: {
    display: "inline-block",
    minWidth: 16,
    marginLeft: 7,
    padding: "0 4px",
    textAlign: "center",
    fontFamily: "inherit",
    fontSize: 11,
    fontWeight: 600,
    lineHeight: "16px",
    borderWidth: 1,
    borderStyle: "solid",
    borderColor: "currentColor",
    opacity: 0.65,
  },
  keys: { display: { default: null, "@media (hover: none)": "none" } },
});

/** The key that does the same as the button it is in. */
export const Key = (p: { name: string }) => (
  <kbd {...stylex.attrs(styles.key, styles.keys)} aria-hidden="true">
    {p.name}
  </kbd>
);
