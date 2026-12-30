// Runs the tests of the app in the current folder on devices in other time zones.
//
// A run in the zone of CI's runner, UTC, has the clock of the device and UTC agree, so a test
// that mixes them up passes. These put the device west of UTC with daylight saving (New York)
// and far east of it (Auckland, +13 in its summer), where a UTC midnight is another day. Node
// reads TZ from the environment; each run first proves that it took, so a machine that ignored
// it fails here instead of passing in its own zone again.
//
//   node scripts/vitest-in-zones.mjs [what vitest is to be given]

import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';

const ZONES = ['America/New_York', 'Pacific/Auckland'];
const VITEST = resolve(process.cwd(), 'node_modules/vitest/vitest.mjs');
const PROOF =
  'process.exit(Intl.DateTimeFormat().resolvedOptions().timeZone === process.env.TZ' +
  ' && new Date().getTimezoneOffset() !== 0 ? 0 : 1)';

for (const TZ of ZONES) {
  const node = (...args) =>
    spawnSync(process.execPath, args, { stdio: 'inherit', env: { ...process.env, TZ } }).status;
  if (node('-e', PROOF) !== 0) {
    console.error(`the device is not in ${TZ}`);
    process.exit(1);
  }
  console.log(`\nthe device is in ${TZ}`);
  if (node(VITEST, 'run', ...process.argv.slice(2)) !== 0) process.exit(1);
}
