import { defineConfig } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [sveltekit()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // Keep font subsets as separate files instead of base64-inlining them into the root stylesheet.
  build: {
    assetsInlineLimit: 0,
  },
  // Coalesce eager client boot modules into a couple chunks so WebView2 serves ~10 files instead
  // of ~35 tiny chunks at startup, while keeping all lazy views/overlays split out.
  environments: {
    client: {
      build: {
        rollupOptions: {
          output: {
            manualChunks(id) {
              const norm = id.replace(/\\/g, "/");
              if (norm.includes("/node_modules/svelte/") || norm.includes("/node_modules/@tauri-apps/api/")) {
                return "boot-runtime";
              }
              if (
                /\/src\/lib\/(api|gate\.svelte|events|state\.svelte|modal|keynav|look\.svelte|color|preload|files\.svelte|add\.svelte|manage\.svelte|updates\.svelte)\.ts$/.test(norm) ||
                /\/src\/lib\/report\/boot\.svelte\.ts$/.test(norm) ||
                /\/src\/lib\/components\/(Icon|Cover|InkPrint|Lazy|TopBar|SidePanel|WindowControls)\.svelte$/.test(norm)
              ) {
                return "boot-core";
              }
            },
          },
        },
      },
    },
  },
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
