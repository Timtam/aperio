import { readFileSync } from 'node:fs';

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { Facts, androidError, coreError, iosError } from '../testing/coreErrors';

/**
 * The session memo of your own person in a task list (`currentUserForList`),
 * on both surfaces. A view's lookup waits on a waiting account where nothing
 * is noted (stage 1b-1b-5a), so it answers busy; the memo forgets that answer
 * and the next caller asks again rather than keep "nobody" for the session.
 * Any other failure stays a memoized `null`. The phone has no test runner of
 * its own, so its twin runs here.
 */

const { desktopAsk, phoneAsk } = vi.hoisted(() => ({
  desktopAsk: vi.fn(),
  phoneAsk: vi.fn(),
}));
vi.mock('../api/client', () => ({ taskCurrentUser: desktopAsk }));
vi.mock('../../mobile/src/api/client', () => ({ taskCurrentUser: phoneAsk }));

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_CURRENT_USER = '../../mobile/src/state/currentUser';
type Memo = (listId: string) => Promise<unknown>;
const desktopMemo = async () => (await import('./currentUser')).currentUserForList;
const phoneMemo = async () =>
  ((await import(/* @vite-ignore */ PHONE_CURRENT_USER)) as { currentUserForList: Memo })
    .currentUserForList;
/** Each surface with the shape its busy answer arrives in. */
const SURFACES: [string, () => Promise<Memo>, ReturnType<typeof vi.fn>, unknown][] = [
  ['desktop', desktopMemo, desktopAsk, coreError(Facts.busy())],
  ['Android phone', phoneMemo, phoneAsk, androidError(Facts.busy(), 'taskCurrentUserJson')],
  ['iPhone', phoneMemo, phoneAsk, iosError(Facts.busy(), 'taskCurrentUserJson')],
];
const ME = { id: '7', name: 'Toni', email: null };

// Braces: a function returned from beforeEach runs as its teardown.
beforeEach(() => {
  desktopAsk.mockReset();
  phoneAsk.mockReset();
});

describe.each(SURFACES)('your own person in a list on the %s', (surface, memoOf, ask, busy) => {
  it('asks again after a busy answer', async () => {
    const memo = await memoOf();
    const list = `busy-${surface}`;
    ask.mockRejectedValueOnce(busy).mockResolvedValueOnce(ME);
    expect(await memo(list)).toBeNull();
    expect(await memo(list)).toEqual(ME);
    expect(await memo(list)).toEqual(ME);
    expect(ask).toHaveBeenCalledTimes(2);
    expect(ask).toHaveBeenCalledWith(list);
  });

  it('keeps any other failure as nobody for the session', async () => {
    const memo = await memoOf();
    const list = `offline-${surface}`;
    ask.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(ME);
    expect(await memo(list)).toBeNull();
    expect(await memo(list)).toBeNull();
    expect(ask).toHaveBeenCalledTimes(1);
  });
});

describe("the phone's task editor", () => {
  it('asks who you are as a dialog you opened, which asks even a waiting account', () => {
    // G14: what you open asks; the editor cannot render here, so its source.
    const editor = readFileSync('mobile/src/screens/TaskEditorModal.tsx', 'utf8');
    expect(editor).toMatch(/taskCurrentUser\(\w+, true\)/);
  });
});
