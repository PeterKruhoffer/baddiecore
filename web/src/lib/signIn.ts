/** Leaving for the sign-in provider's page and coming back to where someone was. */
const KEY = "baddie-return";
/** Longer than a sign-in attempt may take, so an abandoned one leads nowhere later. */
const RETURN_MS = 15 * 60 * 1000;

/** Opens the provider's page. `switchAccount` asks it to offer other accounts too. */
export function leaveForProvider(switchAccount: boolean) {
  // The provider always answers to /admin, so any other address has to be remembered, such as
  // that of a page or an agent's approval, also when the first attempt fails. Starting again from the admin forgets it.
  const retry = new URLSearchParams(location.search).has("auth_error");
  try {
    if (location.pathname.startsWith("/admin/")) {
      const page = location.pathname + location.search;
      sessionStorage.setItem(KEY, JSON.stringify({ page, at: Date.now() }));
    } else if (!retry) sessionStorage.removeItem(KEY);
  } catch {
    // Without storage, sign-in still works and ends at /admin.
  }
  location.assign(switchAccount ? "/api/login?switch" : "/api/login");
}

/** Puts back the page that someone left to sign in. Call it before reading the address. */
export function resumePage() {
  if (location.pathname !== "/admin" || new URLSearchParams(location.search).has("auth_error"))
    return;
  try {
    const saved = JSON.parse(sessionStorage.getItem(KEY) ?? "null");
    sessionStorage.removeItem(KEY);
    if (saved?.at > Date.now() - RETURN_MS && saved.page.startsWith("/admin/"))
      history.replaceState(null, "", saved.page);
  } catch {
    // Blocked storage never held a page.
  }
}
