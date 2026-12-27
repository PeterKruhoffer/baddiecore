import * as stylex from "@stylexjs/stylex";

/** What the sign-in screen and the approval of an agent share. */
export const signIn = stylex.create({
  screen: {
    minHeight: "100dvh",
    display: "grid",
    placeItems: "center",
    color: "var(--ink)",
    accentColor: "var(--accent)",
    backgroundColor: "var(--rail)",
  },
  card: { padding: "clamp(24px, 5vw, 40px)", boxShadow: "0 24px 70px #10101e55" },
  text: { margin: "6px 0 24px" },
});
