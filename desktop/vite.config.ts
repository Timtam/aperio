import { fileURLToPath, URL } from 'node:url';

import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Tauri-specific configuration — see https://v2.tauri.app/start/frontend/vite/
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react()],

  resolve: {
    alias: {
      // The core's: the texts of the app, and what both apps share.
      '@aperio/locales': fileURLToPath(new URL('../locales', import.meta.url)),
      '@aperio/shared': fileURLToPath(
        new URL('../shared/index.ts', import.meta.url),
      ),
    },
    // What the core's TypeScript asks for comes from here, not from a second install there.
    dedupe: ['linkify-it'],
  },

  // Tauri expects a fixed port and bails out if the dev server moves.
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: host || false,
    // The core lies beside this folder. What is imported from there is served anyway; the
    // WebAssembly is fetched, which Vite refuses outside of what stands here.
    fs: { allow: ['.', '../crates/cal-core-wasm/pkg', '../locales', '../shared'] },
    hmr: host
      ? {
          protocol: 'ws',
          host,
          port: 5174,
        }
      : undefined,
    watch: {
      // Exclude Tauri-side sources from the Vite watcher.
      ignored: ['**/src-tauri/**', '**/target/**'],
    },
  },

  envPrefix: ['VITE_', 'TAURI_ENV_*'],
  build: {
    target:
      process.env.TAURI_ENV_PLATFORM === 'windows'
        ? 'chrome105'
        : 'safari13',
    minify: !process.env.TAURI_ENV_DEBUG ? 'esbuild' : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});
