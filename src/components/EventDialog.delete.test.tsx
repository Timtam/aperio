import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { Calendar, CalendarEvent } from '../api/types';
import { anEvent } from '../testing/pendingChanges';
import { asks, refused, removed } from '../testing/removals';

/** Deleting from the editor: the core asks and deletes, the editor shows its questions and
 *  closes once the event is gone. */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  announced: [] as string[],
  /** What the core answers, one after the other. */
  steps: [] as unknown[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const STORE = {
  calendars: [
    { id: 'cal-1', name: 'Privat', read_only: false, account_id: 'google' },
    {
      id: 'cal-icloud',
      name: 'iCloud',
      read_only: false,
      account_id: 'icloud',
      supports_scheduling: true,
      invitations_reply_only: true,
    },
  ] as unknown as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-1', 'cal-icloud']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {}, invalidateData: () => {} };
const REMINDERS = { getDefaultsFor: () => [] };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => void h.announced.push(message),
}));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));

const SLOT = '2026-11-16T09:00:00Z';
const SERIES = anEvent({
  id: 'series',
  start: '2026-11-09T09:00:00Z',
  end: '2026-11-09T10:00:00Z',
  recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } as CalendarEvent['recurrence'],
});
/** An occurrence that was changed on its own: a row the provider sent, which names its
 *  series and no rule. */
const CHANGED = {
  ...SERIES,
  id: `series::rid::${SLOT}`,
  start: '2026-11-16T11:00:00Z',
  end: '2026-11-16T12:00:00Z',
  recurrence: null,
} as CalendarEvent;

beforeEach(() => {
  document.body.innerHTML = '';
  h.announced = [];
  h.steps = [];
  h.invoke.mockReset().mockImplementation((command: string) => {
    if (command === 'remove_event') return Promise.resolve(h.steps.shift());
    if (command === 'get_event_by_id') return Promise.resolve(SERIES);
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    const nothing = ['get_user_pref', 'calendar_current_user_email'];
    return Promise.resolve(nothing.includes(command) ? null : []);
  });
});

type Scope = 'occurrence' | 'this_and_future' | 'series';
async function open(event: CalendarEvent, initialScope?: Scope) {
  const onClose = vi.fn();
  const { EventDialog } = await import('./EventDialog');
  render(<EventDialog isOpen onClose={onClose} event={event} initialScope={initialScope} />);
  await screen.findByRole('button', { name: /^löschen$/i }, { timeout: 8000 });
  return onClose;
}
const pressDelete = () => fireEvent.click(screen.getByRole('button', { name: /^löschen$/i }));
const taken = () =>
  h.invoke.mock.calls
    .filter(([command]) => command === 'remove_event')
    .map(([, args]) => (args as { removal: Record<string, unknown> }).removal);

describe('deleting from the editor', () => {
  it.each([
    [undefined, 'occurrence'],
    ['occurrence', 'occurrence'],
    ['this_and_future', 'this_and_future'],
    ['series', 'series'],
  ] as const)('goes as far as the editor was opened for (%s)', async (scope, reach) => {
    h.steps = [removed('Weg.')];
    const onClose = await open(CHANGED, scope);
    pressDelete();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(taken()).toEqual([
      expect.objectContaining({
        event_id: 'series',
        occurrence: expect.stringMatching(/^2026-11-16T09:00:00/) as string,
        reach,
      }),
    ]);
    expect(h.announced).toEqual(['Weg.']);
  });

  it('leaves it to the core how much of an event goes that is no occurrence', async () => {
    h.steps = [removed('Weg.')];
    const onClose = await open(anEvent());
    pressDelete();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(taken()[0]).not.toHaveProperty('reach');
  });

  it('asks, one question after the other, and stays open where you call it off', async () => {
    const sure = asks('sure', 'Löschen?', { yes: '!Ja, löschen' });
    const meeting = asks('meeting', 'Das Meeting auch?', { keep: 'Behalten', delete: '!Auch' });
    h.steps = [sure, meeting, sure, meeting, removed('Weg.')];
    const onClose = await open(anEvent());
    const answer = async (question: string, label: string) => {
      const dialog = await screen.findByRole('dialog', { name: `${question} (Titel)` });
      fireEvent.click(within(dialog).getByRole('button', { name: label }));
    };
    pressDelete();
    await answer('Löschen?', 'Ja, löschen');
    await answer('Das Meeting auch?', 'Abbrechen');
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Das Meeting auch? (Titel)' })).toBeNull(),
    );
    expect(onClose).not.toHaveBeenCalled();
    expect(h.announced).toEqual([]);

    pressDelete();
    await answer('Löschen?', 'Ja, löschen');
    await answer('Das Meeting auch?', 'Behalten');
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(taken().at(-1)).toMatchObject({ answers: { sure: 'yes', meeting: 'keep' } });
  });

  it('shows why it did not go, and stays open', async () => {
    h.steps = [refused('Der Kalender ist nur lesbar.')];
    const onClose = await open(anEvent());
    pressDelete();
    expect(await screen.findByText('Der Kalender ist nur lesbar.')).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('deletes once, however often you press', async () => {
    let answer = (_step: unknown) => {};
    h.steps = [new Promise((resolve) => (answer = resolve))];
    const onClose = await open(anEvent());
    pressDelete();
    pressDelete();
    answer(removed('Weg.'));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(taken()).toHaveLength(1);
  });

  it('is there for an invitation of somebody else too', async () => {
    h.steps = [removed('Abgesagt.')];
    const onClose = await open(
      anEvent({
        calendar_id: 'cal-icloud',
        attendees: ['Boss <boss@example.net>', 'me@example.com'],
        organizer: 'boss@example.net',
        organized_elsewhere: true,
      }),
    );
    pressDelete();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual(['Abgesagt.']);
  });
});
