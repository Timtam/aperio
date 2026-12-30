import '@testing-library/jest-dom/vitest';

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { afterEach } from 'vitest';

import { installCore } from '@aperio/shared';
import { nothingStored } from '@aperio/shared/testing/settingsHost';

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

afterEach(nothingStored);
