/**
 * A plain-text report an editor can paste to a developer or agent when the admin shows an error.
 * It never holds request or response bodies, cookies, query values, member IDs or usernames,
 * so it carries no passwords, session tokens, page content or file names.
 */
declare const __APP_VERSION__: string;

interface RequestRecord {
  at: Date;
  method: string;
  path: string;
  status: number | "network error";
  ms: number;
  error?: string;
  /** The server's X-Request-Id, which its log prints next to each failed request. */
  requestId?: string;
}

const recent: RequestRecord[] = [];
const keep = 10;
let serverVersion = "unknown";
let context: () => Record<string, string | undefined> = () => ({});

/** Supplies what the editor is working on, read when a report is made. */
export function setDiagnosticsContext(read: typeof context) {
  context = read;
}

/** Strips what could identify a person: query values and member IDs. */
export function redactPath(url: string) {
  const parsed = new URL(url, location.origin);
  const path = parsed.pathname.replace(/(\/members\/)[^/]+/, "$1…");
  const names = [...new Set(parsed.searchParams.keys())];
  return names.length ? `${path}?${names.map((name) => `${name}=…`).join("&")}` : path;
}

/** Records one finished API request for the next report. */
export function recordRequest(record: RequestRecord, version?: string | null) {
  if (version) serverVersion = version;
  recent.push(record);
  if (recent.length > keep) recent.shift();
}

export function diagnosticsReport(message: string, screen: string) {
  const line = (r: RequestRecord) =>
    `- ${r.at.toISOString()} ${r.method} ${r.path} -> ${r.status} (${r.ms} ms)` +
    (r.requestId ? ` [request ${r.requestId}]` : "") +
    (r.error ? `: ${r.error}` : "");
  const details = Object.entries(context()).filter(([, value]) => value);
  return [
    "Baddiecore diagnostics",
    "",
    `Error: ${message}`,
    `Screen: ${screen || "unknown"}`,
    `Page: ${location.pathname}`,
    `Time: ${new Date().toISOString()}`,
    ...details.map(([name, value]) => `${name}: ${value}`),
    "",
    `Admin version: ${__APP_VERSION__}`,
    `Server version: ${serverVersion}`,
    `Browser: ${navigator.userAgent}`,
    `Language: ${navigator.language}, time zone ${Intl.DateTimeFormat().resolvedOptions().timeZone}`,
    `Window: ${innerWidth}x${innerHeight}, ${navigator.onLine ? "online" : "offline"}`,
    "",
    `Recent API requests (oldest first, last ${keep}):`,
    ...(recent.length ? recent.map(line) : ["- none"]),
  ].join("\n");
}
