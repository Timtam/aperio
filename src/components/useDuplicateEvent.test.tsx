import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import type { Calendar, CalendarEvent } from '../api/types';
import { aChange } from '../testing/pendingChanges';
import { useDuplicateEvent } from './useDuplicateEvent';

/**
 * Ctrl+D asks before the copy loses something of the original — changed
 * occurrences, that it is cancelled (Toni, 2026-12-22) — and writes what it
 * asked about. Day view and agenda share it.
 */

const { invokeMock, announced, answers } = vi.hoisted(() => {
  const announced: string[] = [];
  const answers: { whole: () => Promise<unknown> } = { whole: () => Promise.resolve(null) };
  const invokeMock = vi.fn((command: string): Promise<unknown> =>
    command === 'get_whole_series' ? answers.whole() : Promise.resolve({}),
  );
  return { invokeMock, announced, answers };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const STORE = {
  calendars: [
    { id: 'c1', name: 'Arbeit', account_id: 'acc', read_only: false },
    { id: 'feed', name: 'Ferien', account_id: 'acc', read_only: true },
  ] as unknown as Calendar[],
};
const invalidateData = vi.hoisted(() => vi.fn());
/** The "please wait" around the read; the dialog stack's own is tested with it
 *  (StepWriteDialog.test). */
const readWait = vi.hoisted(() => vi.fn(() => (read: () => Promise<unknown>) => read()));
const stepWriteWait = vi.hoisted(() => () => (_: boolean, write: () => Promise<unknown>) => write());
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData, readWait, stepWriteWait }),
}));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => announced.push(message),
}));

const SERIES = {
  id: 'e1',
  calendar_id: 'c1',
  title: 'Teamrunde',
  start: '2026-06-01T09:00:00.000Z',
  end: '2026-06-01T10:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;COUNT=4', exceptions: [] },
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
const CHANGED = {
  ...SERIES,
  id: 'e1::rid::2026-06-08T09:00:00Z',
  start: '2026-06-08T11:00:00.000Z',
  recurrence: null,
} as unknown as CalendarEvent;

function View({ event }: { event: CalendarEvent }) {
  const { duplicate, duplicateDialog } = useDuplicateEvent();
  return (
    <>
      <button onClick={() => duplicate(event)}>Strg+D</button>
      {duplicateDialog}
    </>
  );
}
/** The view, and a button that leaves it. */
function App({ event }: { event: CalendarEvent }) {
  const [shown, setShown] = useState(true);
  return (
    <div id="app-root">
      <button onClick={() => setShown(false)}>Weg</button>
      {shown && <View event={event} />}
    </div>
  );
}

const callsTo = (name: string) => invokeMock.mock.calls.filter(([command]) => command === name);
const press = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
const question = () => screen.findByRole('dialog', { name: 'Trotzdem duplizieren?' });

afterEach(() => {
  document.body.innerHTML = '';
  announced.length = 0;
  invokeMock.mockClear();
  invalidateData.mockClear();
  readWait.mockClear();
});

describe('useDuplicateEvent', () => {
  it('duplicates a series that loses nothing without a question', async () => {
    answers.whole = () => Promise.resolve({ series: SERIES, rows: [] });
    render(<App event={SERIES} />);
    press('Strg+D');
    await waitFor(() => expect(callsTo('create_event')).toHaveLength(1));
    await waitFor(() => expect(announced).toEqual(['Die ganze Serie „Teamrunde“ wurde dupliziert.']));
    expect(invalidateData).toHaveBeenCalledTimes(1);
  });

  it('says that the copy waits where the provider cannot take it now', async () => {
    answers.whole = () => Promise.resolve({ series: SERIES, rows: [] });
    const given: Record<string, unknown> = {
      create_event: { ...SERIES, id: 'aperio-new-1', pending: 'not_sent' },
      pending_changes: { accounts: [], changes: [aChange({ kind: 'create_event' })] },
      list_accounts: [{ id: 'google', display_name: 'Google' }],
    };
    const usual = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((command: string) =>
      command in given ? Promise.resolve(given[command]) : usual(command),
    );
    render(<App event={SERIES} />);
    press('Strg+D');
    await waitFor(() => expect(announced).toHaveLength(1));
    invokeMock.mockImplementation(usual);
    expect(announced[0]).toMatch(
      /^Die ganze Serie „Teamrunde“ wurde dupliziert\. Auf diesem Gerät gespeichert\. /,
    );
    const [, sent] = callsTo('create_event')[0] as unknown as [string, { request: object }];
    expect(sent.request).toMatchObject({ may_wait: true });
  });

  it('asks how many changed occurrences the copy does not have, and writes once on Yes', async () => {
    answers.whole = () => Promise.resolve({ series: SERIES, rows: [CHANGED] });
    render(<App event={SERIES} />);
    press('Strg+D');
    const asked = await question();
    expect(asked.textContent).toMatch(
      /Ein einzeln geänderter Termin steht in der Kopie zu seiner üblichen Zeit/,
    );
    expect(callsTo('create_event')).toHaveLength(0);
    fireEvent.click(within(asked).getByRole('button', { name: 'Trotzdem duplizieren' }));
    await waitFor(() => expect(callsTo('create_event')).toHaveLength(1));
    // Read once, in the "please wait": the yes writes what it counted.
    expect(callsTo('get_whole_series')).toHaveLength(1);
    expect(readWait).toHaveBeenCalledTimes(1);
  });

  it('writes nothing on No, and asks again the next time', async () => {
    answers.whole = () => Promise.resolve({ series: { ...SERIES, cancelled: true }, rows: [] });
    render(<App event={SERIES} />);
    press('Strg+D');
    const asked = await question();
    expect(asked.textContent).toMatch(/Diese Serie ist abgesagt\. Die Kopie ist eine normale Serie/);
    fireEvent.click(within(asked).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(callsTo('create_event')).toHaveLength(0);
    press('Strg+D');
    await question();
  });

  it('says that nothing was duplicated where the view is left before the question', async () => {
    let done: (whole: unknown) => void = () => {};
    answers.whole = () => new Promise((resolve) => (done = resolve));
    render(<App event={SERIES} />);
    press('Strg+D');
    await waitFor(() => expect(callsTo('get_whole_series')).toHaveLength(1));
    press('Weg');
    await act(async () => done({ series: SERIES, rows: [CHANGED] }));
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).toMatch(/^„Teamrunde“ wurde nicht dupliziert/);
    expect(callsTo('create_event')).toHaveLength(0);
  });

  it('says a series that could not be loaded, and a calendar that takes no copy', async () => {
    answers.whole = () => Promise.reject({ code: 'network', message: 'offline' });
    const { unmount } = render(<App event={SERIES} />);
    press('Strg+D');
    await waitFor(() => expect(announced).toHaveLength(1));
    expect(announced[0]).toMatch(/Die Serie „Teamrunde" konnte nicht geladen werden/);
    unmount();
    announced.length = 0;
    invokeMock.mockClear();
    render(<App event={{ ...SERIES, calendar_id: 'feed' }} />);
    press('Strg+D');
    expect(announced).toHaveLength(1);
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
