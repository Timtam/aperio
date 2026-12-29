import { afterEach, expect, it, vi } from 'vitest';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn(() => Promise.resolve()) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { installConsoleBridge } from './consoleBridge';

const { log, info, warn, error, debug } = console;
afterEach(() => void Object.assign(console, { log, info, warn, error, debug }));

/** The log a user exports names an error by its code: messages change, and some say
 *  nothing. */
it('writes what the window says into the log, a refusal with its code', () => {
  console.warn = () => {};
  installConsoleBridge();
  const refused = Object.assign(new Error('wrong key'), { code: 'encryption_key_mismatch' });
  console.warn('no devices', refused, new TypeError('no such thing'), { tries: 2 });
  expect(invoke.mock.calls).toEqual([
    [
      'frontend_log',
      {
        level: 'warn',
        message:
          'no devices Error (encryption_key_mismatch): wrong key TypeError: no such thing {"tries":2}',
      },
    ],
  ]);
});
