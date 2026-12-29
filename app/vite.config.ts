/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// The frontend lives in ui/; it builds to app/dist (tauri.conf.json frontendDist).
export default defineConfig(() => ({
  root: "ui",
  plugins: [react()],
  // engine.ts takes ghostty-web's wasm as a data URL.
  assetsInclude: ["**/*.wasm"],
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: "safari16",
    // ghostty-web inlines its wasm.
    chunkSizeWarningLimit: 2000,
  },
  test: {
    include: ["src/**/*.test.ts", "src/**/*.test.tsx"],
    environment: "node",
    // Component tests opt into jsdom per file; this stubs what jsdom lacks.
    setupFiles: ["src/test-setup.ts"],
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
