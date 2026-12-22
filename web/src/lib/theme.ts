/** Light or dark for the admin in this browser; "" follows the device's setting. */
export type Theme = "" | "light" | "dark";
const storageKey = "baddiecore.theme";

export const currentTheme = () => (document.documentElement.dataset.theme ?? "") as Theme;

function apply(theme: Theme) {
  if (theme) document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
}

/** Applies the saved choice. Runs before the first render, so no page flashes the other mode. */
export function restoreTheme() {
  try {
    const saved = localStorage.getItem(storageKey);
    if (saved === "light" || saved === "dark") apply(saved);
  } catch {
    // Without storage the device's setting applies.
  }
}

/** Returns false when the browser blocks storage, so the choice lasts until the page reloads. */
export function chooseTheme(theme: Theme) {
  apply(theme);
  try {
    localStorage.setItem(storageKey, theme);
    return true;
  } catch {
    return false;
  }
}
