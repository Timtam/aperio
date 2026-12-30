import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import * as core from '../../crates/cal-core-wasm/pkg/cal_core_wasm';
import { installCore } from '../index';

// The tests ask the core itself, as WebAssembly (`npm run build:wasm`).
const PACKAGE = join(__dirname, '../../crates/cal-core-wasm/pkg');
core.initSync({ module: readFileSync(join(PACKAGE, 'cal_core_wasm_bg.wasm')) });
installCore({
  rule: core.coreRule,
  compareNames: core.compareNames,
  compareTitles: core.compareTitles,
  languageTag: () => 'de',
});
