import '@testing-library/jest-dom/vitest';

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { configure } from '@testing-library/react';
import { afterEach, beforeEach } from 'vitest';

import { installCore, installHost } from '@aperio/shared';
import { hostThat } from '@aperio/shared/testing/host';
import { nothingStored, settingsHost } from '@aperio/shared/testing/settingsHost';

import * as core from '../../../crates/cal-core-wasm/pkg/cal_core_wasm';

// The phone asks the core through its native module (`index.ts`). There is none here, so
// the tests ask the same core as WebAssembly.
const PACKAGE = resolve(process.cwd(), '../crates/cal-core-wasm/pkg');
core.initSync({ module: readFileSync(resolve(PACKAGE, 'cal_core_wasm_bg.wasm')) });
installCore({
  rule: core.coreRule,
  compareNames: core.compareNames,
  compareTitles: core.compareTitles,
  languageTag: () => 'de',
});

// How long a test may wait for something to appear, for the reason `testTimeout` is long.
configure({ asyncUtilTimeout: 10_000 });

// The host answers what is stored on the device, until a test stands in with another.
beforeEach(() => void installHost(hostThat(settingsHost)));
afterEach(nothingStored);
