// Opens the landing page's article editor in a browser, changes the article and publishes it. The editor runs
// files from web/src and kit/ that site/build.mjs copies, so a change there can break it while the build passes.
// `scripts/check site-test` runs this.
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { join } from "node:path";

const repo = join(import.meta.dirname, "..");
const { chromium } = createRequire(join(repo, "web/package.json"))("@playwright/test");
const port = "4399";
const added = "Checked. ";

const server = spawn("node", [join(repo, "site/build.mjs"), "--serve"], {
  env: { ...process.env, PORT: port },
  stdio: ["ignore", "pipe", "inherit"],
});
let browser;
const problems = [];
try {
  await new Promise((resolve, reject) => {
    server.stdout.on("data", (text) => String(text).includes(`localhost:${port}`) && resolve());
    server.on("exit", () => reject(new Error("the site did not build or start")));
  });
  browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH });
  const page = await browser.newPage();
  page.setDefaultTimeout(10_000);
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("response", (response) => response.status() >= 400 && problems.push(`${response.status()} ${response.url()}`));
  await page.goto(`http://localhost:${port}/`);
  await page.locator("#demo .bench").scrollIntoViewIfNeeded();
  await page.frameLocator("#edit-frame").locator("h1").click();
  await page.keyboard.press("Home");
  await page.keyboard.type(added);
  await page.locator("#demo-publish").click();
  await page.frameLocator("#live-frame").locator("h1", { hasText: added.trim() }).waitFor();
  await page.locator("#response", { hasText: added.trim() }).waitFor();
} catch (error) {
  problems.push(error.message);
} finally {
  await browser?.close();
  server.kill();
}
if (problems.length) {
  console.error(`the landing page's article editor does not work:\n  ${problems.join("\n  ")}`);
  process.exitCode = 1;
}
