import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import viteReact from "@vitejs/plugin-react";
import { nitro } from "nitro/vite";
import { defineConfig } from "vite";

// Nitro turns the build into a server that runs on Node and on most hosts.
export default defineConfig({ plugins: [tanstackStart(), nitro(), viteReact()] });
