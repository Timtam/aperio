import { expect, it } from 'vitest';

import { say } from '@aperio/shared';

/** The sentences of the core in words. It has a twin in `cal_core::message`. */

const TEXTS: Record<string, string> = {
  repeats: 'It repeats on {{day}}.',
  password: 'Password: {{value}}',
  done: 'Done',
};
const t = (key: string, slots: Record<string, unknown> = {}) =>
  TEXTS[key].replace(/{{(\w+)}}/g, (_, name: string) => String(slots[name]));

const said = (key: string, slots: Record<string, string> = {}) =>
  say([{ key, slots }, { key: 'done', slots: {} }], t);

it('ends each sentence once, and leaves what fills it as it is', () => {
  expect(said('done')).toBe('Done. Done');
  expect(said('repeats', { day: 'the 15th.' })).toBe('It repeats on the 15th. Done');
  expect(said('password', { value: 'abc..' })).toBe('Password: abc.. Done');
});
