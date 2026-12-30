import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';

import '../api/host';
import type { DayBegun } from '@aperio/shared';
import { dayBegun } from '@aperio/shared/testing/dayStart';
import { words } from '@aperio/shared/testing/removals';

/** Begins the day at the desk, and opens its review where that disturbs nothing. */

const { announced, dialog, host, invokeMock, notified, toasts } = vi.hoisted(() => {
  const host = { isDue: true, begins: async (): Promise<unknown> => null };
  return {
    announced: [] as string[],
    dialog: {
      mode: { kind: 'none' },
      openDayStartReview: vi.fn(),
      invalidateData: vi.fn(),
    },
    host,
    invokeMock: vi.fn(async (command: string, _taken?: unknown): Promise<unknown> => {
      if (command === 'day_start_due') return host.isDue;
      if (command === 'begin_day') {
        // It is due once a day.
        host.isDue = false;
        return host.begins();
      }
      if (command === 'take_back_carry') return { said: [{ words: 'Zurück.' }], stands: 'whole' };
      return null;
    }),
    notified: [] as unknown[][],
    toasts: [] as { message: string; undo?: { action: () => Promise<void> } }[],
  };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {}, emit: async () => {} }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => dialog }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => announced.push(message),
}));
const showToast = (toast: (typeof toasts)[number]) => toasts.push(toast);
vi.mock('../state/toastContext', () => ({ useToast: () => ({ showToast }) }));
vi.mock('../state/notify', () => ({
  notify: async (...said: unknown[]) => void notified.push(said),
}));

import { DayStartReviewChecker } from './DayStartReviewChecker';

const begins = (day: Partial<DayBegun>) => {
  host.begins = async () => dayBegun(day);
};
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command);

beforeEach(() => {
  vi.useFakeTimers();
  begins({});
});

afterEach(() => {
  vi.useRealTimers();
  host.isDue = true;
  dialog.mode = { kind: 'none' };
  document.body.innerHTML = '';
  for (const list of [announced, notified, toasts]) list.length = 0;
  for (const mock of [invokeMock, dialog.openDayStartReview, dialog.invalidateData]) {
    mock.mockClear();
  }
});

/** Everything that waits for nothing goes on. */
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));

async function atTheDesk() {
  const view = render(<DayStartReviewChecker />);
  await settle();
  return {
    /** Another dialog is open now, or none. */
    async shows(kind: string) {
      dialog.mode = { kind };
      view.rerender(<DayStartReviewChecker />);
      await settle();
    },
  };
}

/** The day begins as far as the host, which is not done yet. */
async function whileItBegins(day: Partial<DayBegun>) {
  let finish = () => {};
  host.begins = () =>
    new Promise((resolve) => {
      finish = () => resolve(dayBegun(day));
    });
  const desk = await atTheDesk();
  return {
    ...desk,
    async ends() {
      finish();
      await settle();
    },
  };
}

describe('the day at the desk', () => {
  it('begins once it is due, also while the app stands open', async () => {
    host.isDue = false;
    await atTheDesk();
    expect(calls('begin_day')).toEqual([]);
    await settle(60_000);
    host.isDue = true;
    await settle(60_000);
    expect(calls('begin_day')).toHaveLength(1);
    // The desk has no system that rings for it.
    expect(calls('begin_day')[0][1]).toMatchObject({ rings_ahead: false });
  });

  it('does not begin beside an open dialog, but as soon as it closes', async () => {
    dialog.mode = { kind: 'settings' };
    const { shows } = await atTheDesk();
    await settle(120_000);
    expect(calls('day_start_due')).toEqual([]);
    await shows('none');
    expect(calls('begin_day')).toHaveLength(1);
  });

  it('begins once, however long the accounts take to be read', async () => {
    const { ends } = await whileItBegins({});
    host.isDue = true;
    await settle(180_000);
    expect(calls('begin_day')).toHaveLength(1);
    await ends();
  });

  it('is asked about again where it could not begin', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    host.begins = () => Promise.reject(new Error('kaputt'));
    await atTheDesk();
    host.isDue = true;
    begins({ said: words('Eine Aufgabe auf heute gelegt.') });
    await settle(60_000);
    expect(announced).toEqual(['Eine Aufgabe auf heute gelegt.']);
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
  });
});

describe('what the start of the day did', () => {
  it('is said, and whoever shows tasks reads them again', async () => {
    begins({ said: words('Eine Aufgabe auf heute gelegt.') });
    await atTheDesk();
    expect(announced).toEqual(['Eine Aufgabe auf heute gelegt.']);
    expect(dialog.invalidateData).toHaveBeenCalledOnce();
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
  });

  it('is nothing on most days', async () => {
    await atTheDesk();
    expect(announced).toEqual([]);
    expect(dialog.invalidateData).not.toHaveBeenCalled();
  });

  it('is told by the system as well where you are reminded of something', async () => {
    begins({ notice: { title: words('Erinnerungen'), body: words('Eine Aufgabe.') } });
    await atTheDesk();
    expect(notified).toEqual([
      ['Erinnerungen', 'Eine Aufgabe.', 'day start', { kind: 'day_start' }],
    ]);
  });

  it('can be taken back', async () => {
    const back = { day: '2026-12-29', tasks: [] };
    begins({
      said: words('Drei Aufgaben übernommen.'),
      offers: [
        { said: words('Zwei auf heute.'), back },
        { said: words('Eine ins Backlog.'), back: null },
      ],
    });
    await atTheDesk();
    expect(toasts.map(({ message, undo }) => [message, undo !== undefined])).toEqual([
      ['Zwei auf heute.', true],
      ['Eine ins Backlog.', false],
    ]);
    await act(() => toasts[0].undo?.action());
    expect(calls('take_back_carry')).toEqual([['take_back_carry', expect.objectContaining({ back })]]);
    expect(announced).toEqual(['Drei Aufgaben übernommen.', 'Zurück.']);
    expect(dialog.invalidateData).toHaveBeenCalledTimes(2);
  });
});

describe('the review of the day', () => {
  it('opens and says itself what the start of the day did', async () => {
    begins({ said: words('Eine Aufgabe auf heute gelegt.'), opens: true });
    await atTheDesk();
    expect(dialog.openDayStartReview).toHaveBeenCalledWith('Eine Aufgabe auf heute gelegt.');
    expect(announced).toEqual([]);
  });

  it('opens without a word of it where there is none', async () => {
    begins({ opens: true });
    await atTheDesk();
    expect(dialog.openDayStartReview).toHaveBeenCalledWith(undefined);
  });

  it('waits for a dialog that opened meanwhile', async () => {
    const { shows, ends } = await whileItBegins({ said: words('Verschoben.'), opens: true });
    await shows('settings');
    await ends();
    expect(announced).toEqual(['Verschoben.']);
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
    await shows('none');
    expect(dialog.openDayStartReview).toHaveBeenCalledOnce();
    // What was said already.
    expect(dialog.openDayStartReview).toHaveBeenCalledWith(undefined);
  });

  it('waits for you to leave a field', async () => {
    const field = document.body.appendChild(document.createElement('input'));
    const button = document.body.appendChild(document.createElement('button'));
    const { ends } = await whileItBegins({ opens: true });
    act(() => field.focus());
    await ends();
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
    act(() => button.focus());
    expect(dialog.openDayStartReview).toHaveBeenCalledOnce();
  });

  it('does not come a second time after a click on its notification', async () => {
    const { shows, ends } = await whileItBegins({ said: words('Verschoben.'), opens: true });
    await shows('dayStartReview');
    await ends();
    // It is open, and does not know of this.
    expect(announced).toEqual(['Verschoben.']);
    await shows('none');
    expect(dialog.openDayStartReview).not.toHaveBeenCalled();
  });
});
