import { fileURLToPath, URL } from 'node:url';

import { defineConfig } from 'vitest/config';

// The tests of what both apps share. Each app has its own (`desktop/`, `mobile/`).
export default defineConfig({
  resolve: {
    alias: { '@aperio/locales': fileURLToPath(new URL('./locales', import.meta.url)) },
  },
  test: {
    include: ['shared/**/*.test.ts'],
    setupFiles: ['shared/testing/setup.ts'],
    testTimeout: 20_000,
  },
});
