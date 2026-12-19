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
  server: {
    proxy: {
      "/api": "http://localhost:3000",
      "/health": "http://localhost:3000",
      "/media": "http://localhost:3000",
    },
  },
}));
