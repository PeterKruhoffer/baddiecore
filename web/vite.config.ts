import solid from "@solidjs/vite-plugin";
import stylex from "@stylexjs/unplugin";
import { defineConfig } from "vite-plus";
import { version } from "./package.json";

// `changeOrigin: false` keeps the browser's Host, which the server compares with Origin.
// Giving the proxy a plain URL turns it on, and every sign-in and save is then refused.
const cms = { target: "http://localhost:3000", changeOrigin: false };

export default defineConfig(({ mode }) => ({
  define: { __APP_VERSION__: JSON.stringify(`${version} (${mode} build)`) },
  lint: {
    options: { typeAware: true },
    rules: {
      // A promise nobody waits for hides its failure. Await it, or mark it with `void`.
      "typescript/no-floating-promises": "error",
      "typescript/await-thenable": "error",
      // Event handlers may be async; elsewhere a promise passed as a plain function or condition is a bug.
      "typescript/no-misused-promises": ["error", { checksVoidReturn: { attributes: false } }],
      // Type-aware mode turns these on. They flag every form value and Object.assign-style header merge here.
      "typescript/no-base-to-string": "off",
      "typescript/no-misused-spread": "off",
      "typescript/restrict-template-expressions": "off",
    },
  },
  // The bundled libraries' licenses ask for their notices to travel with the bundle.
  build: { license: { fileName: "third-party-licenses.md" } },
  plugins: [
    stylex.vite({
      devMode: "full",
      runtimeInjection: false,
      useCSSLayers: true,
    }),
    solid(),
  ],
  optimizeDeps: {
    // Vite 8.3 can deadlock when a page loads while it is still scanning dependencies on a
    // cold cache: it holds optimized deps until the import crawl ends, and the crawl waits
    // on those same requests, so the dev server never answers them again. The scanner finds
    // every dependency here, so use its result as soon as it is bundled.
    holdUntilCrawlEnd: false,
  },
  server: {
    proxy: { "/api": cms, "/health": cms, "/media": cms },
  },
}));
