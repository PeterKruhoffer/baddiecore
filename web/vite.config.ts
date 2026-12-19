import solid from "@solidjs/vite-plugin";
import stylex from "@stylexjs/unplugin";
import { defineConfig } from "vite-plus";
import { version } from "./package.json";

export default defineConfig(({ mode }) => ({
  define: { __APP_VERSION__: JSON.stringify(`${version} (${mode} build)`) },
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
    proxy: {
      "/api": "http://localhost:3000",
      "/health": "http://localhost:3000",
      "/media": "http://localhost:3000",
    },
  },
}));
