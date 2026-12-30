import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { EditScope } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { button, showEditor } from '../testing/eventDialog';
import { aCalendar, anEditor, stored } from '@aperio/shared/testing/eventForm';
import { anEvent } from '@aperio/shared/testing/items';
import { asks, refused, removed } from '@aperio/shared/testing/removals';

/** Deleting from the editor: the core asks and deletes, the editor shows its questions and
 *  closes once the event is gone. */

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  /** What the core answers, one after the other. */
  steps: [] as unknown[],
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));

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
  h.steps = [];
  h.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'remove_event') return h.steps.shift();
    return ['list_accounts', 'guest_offers'].includes(command) ? [] : null;
  });
});

const pressDelete = () => fireEvent.click(button('Löschen'));
/** The editor of an event that is no occurrence. */
const open = (event: CalendarEvent) =>
  showEditor(anEditor(event, { calendars: [aCalendar(), ICLOUD] }));
const ICLOUD = aCalendar({
  id: 'cal-icloud',
  supports_scheduling: true,
  invitations_reply_only: true,
});
const taken = () =>
  h.invoke.mock.calls
    .filter(([command]) => command === 'remove_event')
    .map(([, args]) => (args as { removal: Record<string, unknown> }).removal);

describe('deleting from the editor', () => {
  it.each<EditScope>([
    'occurrence',
    'this_and_future',
    'series',
  ])('goes as far as the form says (%s)', async (scope) => {
    h.steps = [removed('Weg.')];
    const on = stored(CHANGED, { slot: SLOT, series: SERIES, is_scope_asked: true });
    const told = await showEditor(anEditor(CHANGED, { on, form: { scope } }));
    pressDelete();
    await waitFor(() => expect(told.closed).toBe(1));
    expect(taken()).toEqual([
      expect.objectContaining({
        event_id: 'series',
        occurrence: expect.stringMatching(/^2026-11-16T09:00:00/) as string,
        reach: scope,
      }),
    ]);
    expect(told.announced).toEqual(['Weg.']);
  });

  it('leaves it to the core how much of an event goes that is no occurrence', async () => {
    h.steps = [removed('Weg.')];
    const told = await open(anEvent());
    pressDelete();
    await waitFor(() => expect(told.closed).toBe(1));
    expect(taken()[0]).not.toHaveProperty('reach');
  });

  it('asks, one question after the other, and stays open where you call it off', async () => {
    const sure = asks('sure', 'Löschen?', { yes: '!Ja, löschen' });
    const meeting = asks('meeting', 'Das Meeting auch?', { keep: 'Behalten', delete: '!Auch' });
    h.steps = [sure, meeting, sure, meeting, removed('Weg.')];
    const told = await open(anEvent());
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
    expect(told.closed).toBe(0);
    expect(told.announced).toEqual([]);

    pressDelete();
    await answer('Löschen?', 'Ja, löschen');
    await answer('Das Meeting auch?', 'Behalten');
    await waitFor(() => expect(told.closed).toBe(1));
    expect(taken().at(-1)).toMatchObject({ answers: { sure: 'yes', meeting: 'keep' } });
  });

  it('shows why it did not go, and stays open', async () => {
    h.steps = [refused('Der Kalender ist nur lesbar.')];
    const told = await open(anEvent());
    pressDelete();
    expect(await screen.findByText('Der Kalender ist nur lesbar.')).toBeInTheDocument();
    expect(told.closed).toBe(0);
  });

  it('deletes once, however often you press', async () => {
    let answer = (_step: unknown) => {};
    h.steps = [new Promise((resolve) => (answer = resolve))];
    const told = await open(anEvent());
    pressDelete();
    pressDelete();
    answer(removed('Weg.'));
    await waitFor(() => expect(told.closed).toBe(1));
    expect(taken()).toHaveLength(1);
  });

  it('is there for an invitation of somebody else too', async () => {
    h.steps = [removed('Abgesagt.')];
    const told = await open(
      anEvent({
        calendar_id: 'cal-icloud',
        attendees: ['Boss <boss@example.net>', 'me@example.com'],
        organizer: 'boss@example.net',
        organized_elsewhere: true,
      }),
    );
    pressDelete();
    await waitFor(() => expect(told.closed).toBe(1));
    expect(told.announced).toEqual(['Abgesagt.']);
  });
});
