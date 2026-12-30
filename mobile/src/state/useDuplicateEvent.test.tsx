import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { installHost } from '@aperio/shared';
import { LOSES, asksFirst, brought, broughtBy } from '@aperio/shared/testing/bringing';
import { hostThat } from '@aperio/shared/testing/host';
import { anEvent } from '@aperio/shared/testing/items';

import { useAfterWrite } from './afterWrite';
import { useDuplicateEvent } from './useDuplicateEvent';

/** "Duplicate" on an event in the phone's lists (`useDuplicateEvent.ts`). */

const h = vi.hoisted(() => ({
  bring: vi.fn<[string, unknown], Promise<unknown>>(),
  alert: vi.fn(),
  /** Settles once a pop-up may open. */
  inFront: () => Promise.resolve(false),
}));
const reactNative = vi.hoisted(() => () => ({
  Alert: { alert: h.alert },
  Platform: { OS: 'ios' },
}));
vi.mock('react-native', reactNative);
const translated = vi.hoisted(() => {
  const t = (key: string) => key;
  return { useTranslation: () => ({ t, i18n: { language: 'de' } }) };
});
vi.mock('react-i18next', () => translated);
vi.mock('./whenAlertCanShow', () => ({
  whenAlertCanShow: () => h.inFront(),
}));
vi.mock('./stepWriteWait', () => ({
  stepWriteWait: (_: boolean, write: () => Promise<unknown>) => write(),
  waitForRead: (_: unknown, read: () => Promise<unknown>) => read(),
}));

type Button = { text: string; onPress?: () => void };

const EVENT = anEvent({ id: 'e1', calendar_id: 'c1', title: 'Standup' });

function list() {
  const own = { reload: vi.fn(), written: vi.fn(), failed: vi.fn() };
  const { result, unmount } = renderHook(() => useDuplicateEvent(useAfterWrite(own)));
  return { ...own, duplicate: () => act(async () => void result.current(EVENT)), leaves: unmount };
}
/** The host answers when it is told to. */
function onItsWay() {
  let arrive: (answer: unknown) => void = () => {};
  h.bring.mockReturnValue(new Promise((resolve) => (arrive = resolve)));
  return (answer: unknown) => act(async () => arrive(answer));
}
const written = () => broughtBy(h.bring.mock.calls);

beforeEach(() => {
  installHost(hostThat({ bring_event: (taken) => h.bring('bring_event', taken) }));
});
afterEach(() => {
  cleanup();
  h.bring.mockReset();
  h.alert.mockReset();
  h.inFront = () => Promise.resolve(false);
});

describe('an event duplicated from a list of the phone', () => {
  it('asks in a pop-up, and can be pressed again after a no', async () => {
    const answer = asksFirst(LOSES, brought('Dupliziert.'));
    h.bring.mockImplementation(async (_call, payload) => answer(payload));
    const day = list();
    const answers = () => h.alert.mock.calls.at(-1)?.[2] as Button[];
    await day.duplicate();
    await waitFor(() => expect(h.alert).toHaveBeenCalledTimes(1));
    await act(async () => answers()[0].onPress?.());
    expect(written()).toEqual([]);
    expect(day.reload).not.toHaveBeenCalled();

    await day.duplicate();
    await waitFor(() => expect(h.alert).toHaveBeenCalledTimes(2));
    await act(async () => answers()[1].onPress?.());
    await waitFor(() => expect(day.written.mock.calls).toEqual([['Dupliziert.']]));
    expect(written()).toMatchObject([{ event_id: 'e1', way: 'duplicate' }]);
    expect(day.reload).toHaveBeenCalledTimes(1);
  });

  it('is written once for two presses, also in the list that takes the place', async () => {
    const day = list();
    const arrive = onItsWay();
    await day.duplicate();
    day.leaves();
    const week = list();
    await week.duplicate();
    await arrive(brought('Das ging nicht.', { stands: 'nothing' }));
    await waitFor(() => expect(week.failed.mock.calls).toEqual([['Das ging nicht.']]));
    expect(h.bring).toHaveBeenCalledTimes(1);
    expect([week.reload.mock.calls.length, day.reload.mock.calls.length]).toEqual([1, 0]);
  });

  it('says a copy that may stand in a pop-up, once the app is in front', async () => {
    let comesBack: (waited: boolean) => void = () => {};
    h.inFront = () => new Promise((resolve) => (comesBack = resolve));
    const day = list();
    h.bring.mockResolvedValue(brought('Die Kopie steht vielleicht schon da.', { stands: 'partly' }));
    await day.duplicate();
    expect(h.alert).not.toHaveBeenCalled();
    await act(async () => comesBack(true));
    expect(h.alert.mock.calls[0].slice(0, 2)).toEqual([
      'Standup',
      'Die Kopie steht vielleicht schon da.',
    ]);
    expect([day.written.mock.calls, day.failed.mock.calls]).toEqual([[], []]);
    expect(day.reload).toHaveBeenCalledTimes(1);
  });
});
