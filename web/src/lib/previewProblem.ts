import type { PreviewCheck } from "../types";

/** Why the connected site's preview is not on the canvas. */
export interface PreviewProblem {
  /** For the editor. */
  what: string;
  /** For whoever runs the site. */
  advice: string;
  /** Whether the page itself loaded, so it is still worth looking at. */
  visible: boolean;
}

/** Whether a Content-Security-Policy source, such as `https://*.example.com`, covers the admin. */
function covers(source: string, admin: URL) {
  if (source === "*" || source === admin.protocol) return true;
  const [, scheme, host, port] = /^(?:(https?:)\/\/)?([^/:']+)(?::(\d+|\*))?/.exec(source) ?? [];
  if (!host || (scheme && scheme !== admin.protocol)) return false;
  if (port !== "*" && new URL(`${admin.protocol}//x:${port ?? ""}`).port !== admin.port)
    return false;
  return host.startsWith("*.") ? admin.hostname.endsWith(host.slice(1)) : host === admin.hostname;
}

/** Whether the headers of a page on another origin let the admin frame it, as browsers decide it. */
export function mayFrame(check: PreviewCheck, admin: URL) {
  const policies = (check.content_security_policy ?? "")
    .split(/[,;]/)
    .map((directive) => directive.trim().toLowerCase().split(/\s+/))
    .filter(([name]) => name === "frame-ancestors");
  if (policies.length)
    return policies.every(([, ...sources]) => sources.some((source) => covers(source, admin)));
  return !/deny|sameorigin/i.test(check.x_frame_options ?? "");
}

/**
 * Explains what the CMS server got when it opened the preview at `url` itself.
 * `reachable` says whether this browser can reach the site, for when the server cannot.
 */
export function previewProblem(
  check: PreviewCheck,
  url: URL,
  admin: URL,
  reachable: boolean,
): PreviewProblem {
  const address = url.origin + url.pathname;
  const { status, error, redirect } = check;
  const problem = (what: string, advice: string) => ({ what, advice, visible: false });
  const unconnected = {
    what: "Your site opened but did not connect to the editor. You can look at the page here, but not change it.",
    advice: `The preview page has to start the kit's bridge with this CMS's address, ${admin.origin}. An error in the page's own scripts can also stop it; the browser's console shows those.`,
    visible: true,
  };
  if (error && reachable)
    return {
      ...unconnected,
      advice: `${unconnected.advice} The CMS server could not open ${address} to find out more (${error}).`,
    };
  if (error)
    return problem(
      error === "timed out"
        ? "Your site took too long to answer."
        : "Your site did not answer, so its page cannot be shown here.",
      `The CMS tried ${address} (${error}). Start the site, or correct BADDIE_PREVIEW_URL on the CMS if the address is wrong.`,
    );
  if (redirect)
    return problem(
      `Your site sent the preview on to ${redirect}, where the editor cannot follow.`,
      `If that is a sign-in page, such as Vercel's deployment protection, let ${address} open without it. If the site has moved, set BADDIE_PREVIEW_URL on the CMS to its new address.`,
    );
  if (status === 401 || status === 403)
    return problem(
      `Your site refused to show the preview (${status}).`,
      `${address} has to open without a sign-in, because each preview link carries its own token. Turn off password or deployment protection for that address.`,
    );
  if (status === 404)
    return problem(
      "Your site has no preview for this page (404).",
      `Check that ${address} is the site's preview route; if not, correct BADDIE_PREVIEW_URL on the CMS. If it is, the site did not accept the preview token: CMS_URL and BADDIE_CONTENT_API_KEY on the site have to belong to this CMS.`,
    );
  if (status !== null && status >= 500)
    return problem(
      `Your site failed while making the preview (${status}).`,
      "The site's own log says why. Often it could not read the draft: check that CMS_URL on the site points to this CMS, and that BADDIE_CONTENT_API_KEY is the same on both.",
    );
  if (status !== null && (status < 200 || status > 299))
    return problem(
      `Your site answered ${status} instead of the preview.`,
      `Open ${address} in a new tab to see what it says.`,
    );
  if (admin.protocol === "https:" && url.protocol === "http:" && url.hostname !== "localhost")
    return problem(
      "The browser blocked your site, because its preview address is not secure.",
      "Set BADDIE_PREVIEW_URL on the CMS to an https:// address.",
    );
  if (url.origin !== admin.origin && !mayFrame(check, admin))
    return problem(
      "Your site does not allow the editor to show it.",
      `Send this header with the preview page, and no X-Frame-Options: Content-Security-Policy: frame-ancestors ${admin.origin}. previewHeaders in the kit makes it from CMS_URL, so CMS_URL has to be the address you use for the admin.`,
    );
  return unconnected;
}
