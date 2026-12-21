// @vitest-environment node
import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

/**
 * The phone's `useReplyAddress` offers each account's own address as the
 * desktop's does: from `ownAddressSuggestion`, which answers a waiting account
 * from what it noted (stage 1b-1b-5a), while the calendar the dialog is for
 * is asked (G14). The hook needs React Native to run, so its source is read.
 */
describe("the phone's reply-address suggestions (1b-1b-5a)", () => {
  it('take each account from ownAddressSuggestion and ask only the calendar opened', () => {
    const hook = readFileSync('mobile/src/state/useReplyAddress.ts', 'utf8');
    expect(hook).toMatch(/ids\.map\(\(id\) => ownAddressSuggestion\(id\)/);
    expect(hook.match(/calendarCurrentUserEmail\(/g)).toEqual(['calendarCurrentUserEmail(']);
    expect(hook).toMatch(/calendarCurrentUserEmail\(calendarId\)/);
  });
});
