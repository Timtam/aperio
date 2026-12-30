import { fileURLToPath, URL } from 'node:url';

import { defineConfig } from 'vitest/config';

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));

export default defineConfig({
  // Not the `tsconfig.json` beside it, which is Expo's and says nothing of JSX to esbuild.
  esbuild: { jsx: 'automatic', tsconfigRaw: '{}' },
  resolve: {
    alias: {
      '@aperio/locales': at('../locales'),
      // What the core answers, for the tests of both apps.
      '@aperio/shared/testing': at('../shared/testing'),
      '@aperio/shared': at('../shared/index.ts'),
      // Nothing native runs here: what a module takes of it is a stand-in, which a test
      // replaces where it has to hear the calls.
      'react-native': at('./src/testing/stubs/reactNative.ts'),
      'expo-localization': at('./src/testing/stubs/localization.ts'),
      '@react-native-async-storage/async-storage': at('./src/testing/stubs/asyncStorage.ts'),
      '@react-navigation/native': at('./src/testing/stubs/reactNavigation.ts'),
    },
  },
  test: {
    environment: 'jsdom',
    globals: true,
    include: ['src/**/*.test.{ts,tsx}'],
    setupFiles: ['src/testing/setup.ts'],
    // How long a test may take, also on a machine that is busy elsewhere.
    testTimeout: 20_000,
  },
});
