// Test environment bootstrap.
// jsdom does not implement `matchMedia`. Stub it so hooks that probe
// prefers-color-scheme / prefers-reduced-motion can run.
import '@testing-library/jest-dom/vitest';

// How long a test may wait for something to appear, for the reason `testTimeout` is long: a
// second is too short on a machine that is busy elsewhere.
import { configure } from '@testing-library/react';
configure({ asyncUtilTimeout: 10_000 });

// Pin the test language so component assertions stay deterministic — the
// app default is now the *system* language (jsdom would resolve to English),
// but the existing tests assert the German UI strings.
import i18n from './i18n';
void i18n.changeLanguage('de');

// The host is whatever `invoke` a test stands in with (`api/__mocks__/host.ts`).
import { afterEach, vi } from 'vitest';
vi.mock('./api/host');

import { nothingStored } from '@aperio/shared/testing/settingsHost';
afterEach(nothingStored);

if (typeof window !== 'undefined' && !window.matchMedia) {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    value: (query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }),
  });
}

// The core rules the desktop calls during render live in `cal-core`, compiled
// into the webview as WebAssembly. The app awaits `initCoreRules()` once in
// `main.tsx` before the first render; the test environment does the equivalent
// here, so any test that reaches a rule through `@aperio/shared` finds it
// ready.
//
// `initSync` rather than the async loader: Node has no limit on synchronous
// module compilation (browsers do, which is why the app awaits), and a setup
// file that cannot await keeps every existing test synchronous.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { installCore, installHost } from '@aperio/shared';

import { initSync } from '../../crates/cal-core-wasm/pkg/cal_core_wasm';
import { markCoreRulesReady, wasmCoreDoor } from './wasm/coreRules';

initSync({
  module: readFileSync(
    resolve(process.cwd(), '../crates/cal-core-wasm/pkg/cal_core_wasm_bg.wasm'),
  ),
});
markCoreRulesReady();

// The door the app installs. German, because the suite asserts the German UI.
installCore(wasmCoreDoor(() => 'de'));

// A test may ask the host without the client that installs its door. Not loaded before it
// asks: what the test itself mocks has to be mocked by then.
installHost(async (...asked) => (await import('./api/__mocks__/host')).door(...asked));
