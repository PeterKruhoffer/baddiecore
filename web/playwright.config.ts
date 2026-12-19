import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests",
  fullyParallel: true,
  // When the dev server stops answering, every test times out; stop after a few instead of
  // spending 30 s on each. CI uploads test-results/, traces included, when a run fails.
  maxFailures: process.env.CI ? 5 : 0,
  use: {
    trace: "retain-on-failure",
    baseURL: "http://127.0.0.1:5173",
    viewport: { width: 1440, height: 1000 },
    deviceScaleFactor: 2,
    launchOptions: {
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH,
    },
  },
  webServer: {
    // Run Vite+ directly so Playwright owns the server process during teardown.
    command:
      "node node_modules/vite/dist/vite/node/cli.js --host 127.0.0.1 --port 5173 --strictPort",
    url: "http://127.0.0.1:5173",
    reuseExistingServer: !process.env.CI,
  },
});
