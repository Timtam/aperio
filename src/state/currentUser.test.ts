import { readFileSync } from 'node:fs';

import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { BUSY_ANSWER_STANDS_MS } from '@aperio/shared';
import { Facts, androidError, coreError, iosError } from '../testing/coreErrors';

/**
 * Both surfaces' `currentUser` modules over the shared memo
 * (`currentUserMemo.test.ts` pins the memo itself): Aperio's own read asks as
 * its own read, the task editor as the user's own act (G14), and a busy
 * answer, as each surface receives it, stands a minute. The phone has no
 * test runner of its own, so its twin runs here.
 */

const { desktopAsk, phoneAsk } = vi.hoisted(() => ({
  desktopAsk: vi.fn(),
  phoneAsk: vi.fn(),
}));
vi.mock('../api/client', () => ({ taskCurrentUser: desktopAsk }));
vi.mock('../../mobile/src/api/client', () => ({ taskCurrentUser: phoneAsk }));

import { currentUserForOpened, useCurrentUserByList } from './currentUser';

/** Through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const PHONE_CURRENT_USER = '../../mobile/src/state/currentUser';
interface Twin {
  currentUserForList(listId: string): Promise<unknown>;
  currentUserForOpened(listId: string): Promise<unknown>;
}
const desktop = async () => (await import('./currentUser')) as Twin;
const phone = async () => (await import(/* @vite-ignore */ PHONE_CURRENT_USER)) as Twin;
/** Each surface with the shape its busy answer arrives in. */
const SURFACES: [string, () => Promise<Twin>, ReturnType<typeof vi.fn>, unknown][] = [
  ['desktop', desktop, desktopAsk, coreError(Facts.busy())],
  ['Android phone', phone, phoneAsk, androidError(Facts.busy(), 'taskCurrentUserJson')],
  ['iPhone', phone, phoneAsk, iosError(Facts.busy(), 'taskCurrentUserJson')],
];
const ME = { id: '7', name: 'Toni', email: null };

// Braces: a function returned from beforeEach runs as its teardown.
beforeEach(() => {
  desktopAsk.mockReset();
  phoneAsk.mockReset();
  // Time also runs on its own, so the hook tests' `waitFor` polls.
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'], shouldAdvanceTime: true });
});
afterEach(() => {
  vi.useRealTimers();
});

describe.each(SURFACES)('your own person in a list on the %s', (surface, twin, ask, busy) => {
  it('keeps a busy answer of its own read a minute, then asks again', async () => {
    const { currentUserForList } = await twin();
    const list = `busy-${surface}`;
    ask.mockRejectedValueOnce(busy).mockResolvedValue(ME);
    expect(await currentUserForList(list)).toBeNull();
    expect(await currentUserForList(list)).toBeNull();
    vi.advanceTimersByTime(BUSY_ANSWER_STANDS_MS);
    expect(await currentUserForList(list)).toEqual(ME);
    expect(ask.mock.calls).toEqual([
      [list, false],
      [list, false],
    ]);
  });

  it('asks for the task editor every time as the user’s own act', async () => {
    const { currentUserForOpened } = await twin();
    const list = `editor-${surface}`;
    ask.mockResolvedValue(ME);
    await currentUserForOpened(list);
    await currentUserForOpened(list);
    expect(ask.mock.calls).toEqual([
      [list, true],
      [list, true],
    ]);
  });
});

describe('a view’s map of your own person', () => {
  const tasks = (list: string) => [{ list_id: list }];

  it('takes the person the task editor found while the view stays open', async () => {
    desktopAsk.mockImplementation((_: string, opened: boolean) =>
      opened ? Promise.resolve(ME) : Promise.reject(coreError(Facts.busy())),
    );
    const rows = tasks('view-opened');
    const { result } = renderHook(() => useCurrentUserByList(rows));
    await waitFor(() => expect(result.current).toEqual({ 'view-opened': null }));
    await act(async () => {
      await currentUserForOpened('view-opened');
    });
    await waitFor(() => expect(result.current).toEqual({ 'view-opened': ME }));
  });

  it('asks again once a busy answer stood its minute, while the view stays open', async () => {
    desktopAsk.mockRejectedValueOnce(coreError(Facts.busy())).mockResolvedValue(ME);
    const rows = tasks('view-busy');
    const { result } = renderHook(() => useCurrentUserByList(rows));
    await waitFor(() => expect(result.current).toEqual({ 'view-busy': null }));
    await act(async () => {
      vi.advanceTimersByTime(BUSY_ANSWER_STANDS_MS);
    });
    await waitFor(() => expect(result.current).toEqual({ 'view-busy': ME }));
    expect(desktopAsk).toHaveBeenCalledTimes(2);
  });

  it('is the same hook on the phone', () => {
    const hook = (path: string) => {
      const text = readFileSync(path, 'utf8').replace(/\r\n/g, '\n');
      const from = text.indexOf('export function useCurrentUserByList');
      return text.slice(from, text.indexOf('\n}\n', from));
    };
    expect(hook('mobile/src/state/currentUser.ts')).toBe(hook('src/state/currentUser.ts'));
  });
});

describe('the task editors', () => {
  // G14: what you open asks. Neither editor's source may read the views' memo.
  it.each([
    ['desktop', 'src/components/TaskDialog.tsx', /currentUserForOpened\(form\.listId\)/],
    ['phone', 'mobile/src/screens/TaskEditorModal.tsx', /currentUserForOpened\(list\)/],
  ])('ask as the user’s own act on the %s', (_, path, asks) => {
    const editor = readFileSync(path, 'utf8');
    expect(editor).toMatch(asks);
    expect(editor).not.toMatch(/currentUsers?ForLists?/);
  });
});
