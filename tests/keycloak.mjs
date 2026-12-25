// Signs in to the real server through Keycloak, a real OpenID Connect provider, in Docker.
// `scripts/check sso` runs it. `node tests/keycloak.mjs --keep` starts the same setup and
// leaves it open for you to try. Build the server and the admin first; both commands need Docker.
// tests/sso.rs covers what an honest provider never does, such as sending forged tokens.
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const KEYCLOAK = "quay.io/keycloak/keycloak:26.4";
const MYSQL = "mysql:8.4";
const PASSWORD = "try-baddiecore";
const SECRET = "keycloak-client-secret";
const keep = process.argv.includes("--keep");
const root = join(import.meta.dirname, "..");
const id = `baddie-sso-${process.pid}`;
const dir = mkdtempSync(join(tmpdir(), `${id}-`));

const dockerCommand = spawnSync("docker", ["info"], { stdio: "ignore" }).status === 0 ? ["docker"] : ["sudo", "docker"];
function docker(...args) {
  const [command, ...rest] = [...dockerCommand, ...args];
  const result = spawnSync(command, rest, { encoding: "utf8" });
  if (result.status !== 0) throw new Error(`docker ${args[0]} failed: ${result.stderr}`);
  return result.stdout.trim();
}

const freePort = () =>
  new Promise((resolve) => {
    const server = net.createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });

async function until(what, seconds, check) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(500)) {
    try {
      const result = await check();
      if (result) return result;
    } catch {
      // Not up yet.
    }
  }
  throw new Error(`gave up waiting for ${what} after ${seconds} s`);
}

const people = [
  ["peter", "Peter", "Admin", ["cms-admins"]],
  ["rikke", "Rikke", "Reviewer", ["cms-reviewers"]],
  ["anna", "Anna", "Editor", ["cms-editors", "news-desk"]],
  ["gustav", "Gustav", "Guest", ["staff"]],
];

function realm(origin) {
  return {
    realm: "company",
    enabled: true,
    sslRequired: "none",
    groups: ["cms-admins", "cms-reviewers", "cms-editors", "news-desk", "staff"].map((name) => ({ name })),
    users: people.map(([username, firstName, lastName, groups]) => ({
      username,
      firstName,
      lastName,
      email: `${username}@company.example`,
      emailVerified: true,
      enabled: true,
      credentials: [{ type: "password", value: PASSWORD }],
      groups,
      // An imported user gets no default roles, and Keycloak gives `offline_access` by role.
      realmRoles: ["offline_access"],
    })),
    clients: [
      {
        clientId: "baddiecore",
        secret: SECRET,
        redirectUris: [`${origin}/api/login/callback`],
        attributes: { "pkce.code.challenge.method": "S256" },
        protocolMappers: [
          {
            name: "groups",
            protocol: "openid-connect",
            protocolMapper: "oidc-group-membership-mapper",
            config: { "claim.name": "groups", "full.path": "false", "id.token.claim": "true" },
          },
        ],
      },
    ],
  };
}

/** One browser: it keeps cookies per site and follows redirects only when told. */
class Browser {
  cookies = new Map();
  async open(url, form) {
    const site = new URL(url).origin;
    const jar = this.cookies.get(site) ?? new Map();
    this.cookies.set(site, jar);
    const response = await fetch(url, {
      method: form ? "POST" : "GET",
      body: form && new URLSearchParams(form),
      redirect: "manual",
      headers: { cookie: [...jar].map(([name, value]) => `${name}=${value}`).join("; ") },
    });
    for (const cookie of response.headers.getSetCookie()) {
      const [, name, value] = /^([^=]+)=([^;]*)/.exec(cookie);
      if (value) jar.set(name, value);
      else jar.delete(name);
    }
    return response;
  }
}

let failed = 0;
let server;
function check(name, actual, expected) {
  const [got, wanted] = [actual, expected].map((value) => JSON.stringify(value));
  if (got === wanted) return console.log(`ok    ${name}`);
  failed += 1;
  console.error(`FAIL  ${name}: got ${got}, expected ${wanted}`);
}

async function run() {
  const [cmsPort, keycloakPort] = [await freePort(), await freePort()];
  const cms = `http://127.0.0.1:${cmsPort}`;
  // Another site to the browser than 127.0.0.1, as a real provider is.
  const provider = `http://localhost:${keycloakPort}`;
  const issuer = `${provider}/realms/company`;
  writeFileSync(join(dir, "company-realm.json"), JSON.stringify(realm(cms)), { mode: 0o644 });

  console.log("starting MySQL and Keycloak; the first run downloads them");
  docker("run", "-d", "--rm", "--name", `${id}-mysql`, "-p", "127.0.0.1::3306",
    "-e", "MYSQL_ROOT_PASSWORD=test", "-e", "MYSQL_DATABASE=cms", MYSQL);
  docker("create", "--name", `${id}-keycloak`, "-p", `127.0.0.1:${keycloakPort}:8080`,
    "-e", "KC_BOOTSTRAP_ADMIN_USERNAME=admin", "-e", `KC_BOOTSTRAP_ADMIN_PASSWORD=${PASSWORD}`,
    "-e", "JAVA_OPTS_KC_HEAP=-Xms128m -Xmx512m", KEYCLOAK, "start-dev", "--import-realm");
  // The copy keeps its owner, and Keycloak runs as another user than CI does.
  chmodSync(dir, 0o755);
  docker("cp", dir, `${id}-keycloak:/opt/keycloak/data/import`);
  docker("start", `${id}-keycloak`);
  const sql = (statement) =>
    docker("exec", "-e", "MYSQL_PWD=test", `${id}-mysql`, "mysql", "--protocol=TCP", "-h127.0.0.1", "-uroot", "-N", "cms", "-e", statement);
  await until("MySQL", 120, () => sql("SELECT 1"));
  const mysqlPort = docker("port", `${id}-mysql`, "3306/tcp").split(":").at(-1);

  const { HOME, PATH } = process.env;
  server = spawn(join(root, "target/debug/baddiecore"), {
    cwd: dir,
    env: {
      HOME,
      PATH,
      DATABASE_URL: `mysql://root:test@127.0.0.1:${mysqlPort}/cms`,
      BADDIE_BIND: `127.0.0.1:${cmsPort}`,
      BADDIE_STATIC: join(root, "web/dist"),
      BADDIE_ADMIN_PASSWORD: PASSWORD,
      BADDIE_ORIGIN: cms,
      BADDIE_MCP: "true",
      BADDIE_OIDC_ISSUER: issuer,
      BADDIE_OIDC_CLIENT_ID: "baddiecore",
      BADDIE_OIDC_CLIENT_SECRET: SECRET,
      BADDIE_OIDC_ADMINS: "cms-admins",
      BADDIE_OIDC_REVIEWERS: "cms-reviewers",
      BADDIE_OIDC_EDITORS: "cms-editors",
    },
  });
  let log = "";
  for (const stream of [server.stdout, server.stderr])
    stream.on("data", (chunk) => {
      log += chunk;
      if (keep) process.stdout.write(chunk);
    });
  try {
    // Keycloak takes longer to start, so this also proves the CMS does not wait for it.
    await until("the CMS", 60, async () => (await fetch(`${cms}/health`)).ok);
    const early = await new Browser().open(`${cms}/api/login`);
    check("the CMS runs while the provider is down", early.headers.get("location"), "/admin?auth_error=provider");
    await until("Keycloak", 180, async () => (await fetch(`${issuer}/.well-known/openid-configuration`)).ok);
    await sleep(10_000); // The CMS remembers the failure above for this long.

    if (keep) {
      console.log(`\nOpen ${cms}/admin and sign in as ${people.map(([name]) => name).join(", ")}, password ${PASSWORD}.
The local administrator is admin, with the same password. Change people and groups at
${provider}/admin (admin, same password). Press Ctrl-C to stop.\n`);
      return await stopped;
    }
    await scenarios({ cms, provider, sql });
    check("the log holds no secret or token", [SECRET, PASSWORD, "eyJ"].filter((text) => log.includes(text)), []);
  } catch (error) {
    failed += 1;
    console.error(error);
  } finally {
    if (failed) console.error(`\nserver log:\n${log}`);
  }
}

async function scenarios({ cms, provider, sql }) {
  /** Fills in Keycloak's sign-in page. Returns the address it sends the browser back to. */
  async function approve(browser, username, password = PASSWORD) {
    const start = await browser.open(`${cms}/api/login`);
    const page = await browser.open(start.headers.get("location"));
    if (page.status === 302) return page.headers.get("location"); // Already signed in there.
    const action = /action="([^"]+)"/.exec(await page.text())[1].replaceAll("&amp;", "&");
    const answer = await browser.open(action, { username, password });
    return answer.headers.get("location");
  }
  async function signIn(username) {
    const browser = new Browser();
    const answer = await browser.open(await approve(browser, username));
    return { browser, to: answer.headers.get("location") };
  }
  async function access(browser) {
    const response = await browser.open(`${cms}/api/admin/overview`);
    if (!response.ok) return response.status;
    const { id, role, paths } = (await response.json()).access;
    return [id, role, paths];
  }
  async function api(browser, method, path, body) {
    const jar = browser.cookies.get(cms) ?? new Map();
    const response = await fetch(cms + path, {
      method,
      body: body && JSON.stringify(body),
      headers: {
        "content-type": "application/json",
        origin: cms,
        cookie: [...jar].map(([name, value]) => `${name}=${value}`).join("; "),
      },
    });
    for (const cookie of response.headers.getSetCookie()) {
      const [, name, value] = /^([^=]+)=([^;]*)/.exec(cookie);
      jar.set(name, value);
    }
    browser.cookies.set(cms, jar);
    return response;
  }

  const local = new Browser();
  check("the local administrator signs in", (await api(local, "POST", "/api/login", { username: "admin", password: PASSWORD })).status, 204);
  const org = await (await api(local, "GET", "/api/admin/organization")).json();
  org.groups.push({ id: "news", name: "News", paths: ["/news"], provider_group: "news-desk" });
  check("a CMS group follows a Keycloak group", (await api(local, "PUT", "/api/admin/organization", org)).status, 200);

  const peter = await signIn("peter");
  const rikke = await signIn("rikke");
  const anna = await signIn("anna");
  check("an administrator signs in", await access(peter.browser), ["peter", "admin", []]);
  check("a reviewer signs in", await access(rikke.browser), ["rikke", "reviewer", []]);
  check("an editor signs in with their paths", await access(anna.browser), ["anna", "editor", ["/news"]]);
  check("someone without a CMS group stays out", (await signIn("gustav")).to, "/admin?auth_error=access");

  const browser = new Browser();
  const used = await approve(browser, "anna");
  const cookies = new Map(browser.cookies.get(cms));
  check("another browser cannot use the answer", (await new Browser().open(used)).headers.get("location"), "/admin?auth_error=attempt");
  check("this browser can", (await browser.open(used)).headers.get("location"), "/admin");
  browser.cookies.set(cms, cookies);
  check("Keycloak refuses the same code again", (await browser.open(used)).headers.get("location"), "/admin?auth_error=attempt");

  const second = await browser.open(await approve(browser, "anna"));
  check("the same browser signs in again", second.headers.get("location"), "/admin");
  const signOut = await api(browser, "POST", "/api/logout");
  check("signing out ends the CMS session", [signOut.status, await access(browser)], [204, 401]);
  const other = await browser.open((await browser.open(`${cms}/api/login?switch`)).headers.get("location"));
  check("another account can be chosen", [other.status < 400, other.headers.get("location")?.startsWith(cms) ?? false], [true, false]);

  const agent = async (who) =>
    (await (await api(who.browser, "POST", "/api/admin/agents", { name: "Agent", write: false, days: 90 })).json()).token;
  const agents = { peter: await agent(peter), rikke: await agent(rikke), anna: await agent(anna) };
  const works = async (token) =>
    (
      await fetch(`${cms}/mcp`, {
        method: "POST",
        headers: { authorization: `Bearer ${token}`, "content-type": "application/json", "mcp-protocol-version": "2025-11-25" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list" }),
      })
    ).status;
  check("agents work", [await works(agents.peter), await works(agents.rikke), await works(agents.anna)], [200, 200, 200]);
  check("everyone has a refresh token", sql("SELECT COUNT(*) FROM accounts WHERE refresh_token IS NOT NULL"), "3");

  // Keycloak's own administration API changes the people, as an IT department would.
  const keycloak = async (method, path, body) => {
    // Its token lasts a minute, less than the wait for a check below.
    const admin = await fetch(`${provider}/realms/master/protocol/openid-connect/token`, {
      method: "POST",
      body: new URLSearchParams({ grant_type: "password", client_id: "admin-cli", username: "admin", password: PASSWORD }),
    });
    const { access_token } = await admin.json();
    const response = await fetch(`${provider}/admin/realms/company${path}`, {
      method,
      body: body && JSON.stringify(body),
      headers: { authorization: `Bearer ${access_token}`, "content-type": "application/json" },
    });
    if (!response.ok) throw new Error(`Keycloak ${method} ${path}: ${response.status}`);
    return response.status === 204 ? undefined : response.json();
  };
  const find = async (username) => (await keycloak("GET", `/users?exact=true&username=${username}`))[0].id;
  const [annaId, rikkeId] = [await find("anna"), await find("rikke")];
  await keycloak("PUT", `/users/${annaId}`, { enabled: false });
  const [group] = await keycloak("GET", `/users/${rikkeId}/groups`);
  await keycloak("DELETE", `/users/${rikkeId}/groups/${group.id}`);

  console.log("      waiting for the hourly check, moved forward to now");
  const hourPasses = async () => {
    const before = sql("SELECT GROUP_CONCAT(verified_at ORDER BY id) FROM accounts WHERE issuer IS NOT NULL");
    await sleep(1100); // verified_at counts in seconds.
    sql("UPDATE accounts SET check_at=1 WHERE check_at IS NOT NULL");
    await until("the check", 90, () => sql("SELECT COUNT(*) FROM accounts WHERE check_at<=UNIX_TIMESTAMP()+600") === "0");
    return before;
  };
  await hourPasses();
  check("a closed account loses its session", await access(anna.browser), 401);
  check("a lost group loses its session", await access(rikke.browser), 401);
  check("everyone else keeps theirs", await access(peter.browser), ["peter", "admin", []]);
  check("their agents follow", [await works(agents.peter), await works(agents.rikke), await works(agents.anna)], [200, 401, 401]);
  await hourPasses();
  check("the replaced refresh token works next time", await access(peter.browser), ["peter", "admin", []]);

  await keycloak("PUT", `/users/${annaId}`, { enabled: true });
  const back = await signIn("anna");
  check("a reopened account gets back in, with its agent", [await access(back.browser), await works(agents.anna)], [["anna", "editor", ["/news"]], 200]);

  // Keycloak calls a code's lifetime the client login timeout.
  await keycloak("PUT", "", { accessCodeLifespan: 1 });
  const slow = new Browser();
  const late = await approve(slow, "anna");
  await sleep(2500);
  check("an expired code fails", (await slow.open(late)).headers.get("location"), "/admin?auth_error=attempt");

  docker("stop", "-t", "2", `${id}-keycloak`);
  check("sessions survive an outage", await access(peter.browser), ["peter", "admin", []]);
  check("the local administrator still signs in", (await api(new Browser(), "POST", "/api/login", { username: "admin", password: PASSWORD })).status, 204);
}

function cleanUp() {
  server?.kill();
  for (const name of ["mysql", "keycloak"]) {
    const [command, ...rest] = [...dockerCommand, "rm", "-f", "-v", `${id}-${name}`];
    spawnSync(command, rest, { stdio: "ignore" });
  }
  rmSync(dir, { recursive: true, force: true });
}

let stop;
const stopped = new Promise((resolve) => (stop = resolve));
for (const signal of ["SIGINT", "SIGTERM"]) process.once(signal, stop);
try {
  await Promise.race([run(), stopped]);
} catch (error) {
  failed += 1;
  console.error(error);
} finally {
  cleanUp();
}
process.exit(failed ? 1 : 0);
