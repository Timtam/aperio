import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import {
  DEFAULT_RECURRENCE_CAPABILITIES,
  carryTargetKey,
  fieldInstant,
  occurrenceOfSeries,
  overrideIdFor,
  planCarry,
  seriesClockChange,
  zoneAppliedSeries,
  type CarryableFields,
  type CopyZonesAsked,
  type ZoneCarry,
  type ZoneMove,
  type FutureCopiesAsked,
} from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * Choosing an event's zones in the desktop editor (DESIGN-event-time-zone.md,
 * Stufe 2, E2 and E9; for a series DESIGN-series-time-zone.md, "Die
 * Wochentag-Frage (15a)", 138a).
 *
 * A button after each edge's time, named with the zone in effect there, opens
 * the picker; a zone picked at the start takes the end along until that is
 * chosen by itself. A zone picked moves the fields, the rule and the
 * exceptions as the core answers; where it asks, the weekday question opens
 * once the picker has closed, with the focus on "Zeitzone nicht ändern".
 * Afterwards the focus is on the button and one announcement says what
 * happened. The whole-series
 * save is measured against the series as the answer leaves it, so the answer
 * is applied once; and a save that changed the zone offers the carry to the
 * group's copies with the zone and each copy's verdict (143a), or none where
 * every copy already stands as the series does.
 *
 * The device is Berlin here, whatever clock the machine runs on.
 */

const { invokeMock, onFile, answers, announced, announce, openEventGroupCarry } = vi.hoisted(() => {
  const announced: string[] = [];
  const announce = (message: string) => {
    announced.push(message);
  };
  const onFile: {
    groups: unknown[];
    seriesRows: unknown[];
    events: Record<string, unknown>;
    /** Holds every `get_event_by_id` answer back until it settles. */
    eventGate: Promise<void> | null;
    /** The rows `list_event_local_reminders` answers, once `privateGate`
     *  settles. */
    privateRows: unknown[];
    privateGate: Promise<void> | null;
    /** What `create_event` answers besides the request, where a provider
     *  hands the new event back changed. */
    createdOver: Record<string, unknown> | null;
  } = {
    groups: [],
    seriesRows: [],
    events: {},
    eventGate: null,
    privateRows: [],
    privateGate: null,
    createdOver: null,
  };
  /** What each `update_event` answers, in order; then the event as sent. */
  const answers: Array<(event: unknown) => Promise<unknown>> = [];
  const openEventGroupCarry = vi.fn();
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      const event = (payload as { event: unknown }).event;
      const next = answers.shift();
      return next ? next(event) : Promise.resolve(event);
    }
    if (command === 'create_event') {
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: 'created-1', ...(onFile.createdOver ?? {}) });
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: onFile.seriesRows, reach: { kind: 'complete' } });
    }
    if (command === 'event_groups_for_events') {
      return Promise.resolve(onFile.groups);
    }
    if (command === 'get_event_by_id') {
      const found = onFile.events[(payload as { id: string }).id] ?? null;
      return onFile.eventGate ? onFile.eventGate.then(() => found) : Promise.resolve(found);
    }
    if (command === 'list_event_local_reminders') {
      const rows = onFile.privateRows;
      return onFile.privateGate ? onFile.privateGate.then(() => rows) : Promise.resolve(rows);
    }
    if (command === 'calendar_current_user_email' || command === 'get_user_pref') {
      return Promise.resolve(null);
    }
    return Promise.resolve([]);
  });
  return { invokeMock, onFile, answers, announced, announce, openEventGroupCarry };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS: Calendar[] = [
  {
    id: 'cal-work',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-caldav',
    recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
  } as unknown as Calendar,
];

/** Sunday 22 November 2026, 23:30 UTC: Monday 00:30 in Berlin. */
const SUNDAY_LATE = '2026-11-22T23:30:00.000Z';

/** A series without a zone, Sundays and Wednesdays at 23:30 UTC: on Berlin's
 *  clock its start falls on Monday, and the core asks. */
const UTC_SERIES: CalendarEvent = {
  id: 'ev-utc',
  calendar_id: 'cal-work',
  title: 'Abendrunde',
  description: null,
  location: null,
  start: SUNDAY_LATE,
  end: '2026-11-23T00:30:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', exceptions: [] },
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

const withRule = (rrule: string, exceptions: string[] = []): CalendarEvent =>
  ({ ...UTC_SERIES, recurrence: { rrule, exceptions } }) as unknown as CalendarEvent;

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry };
const REMINDERS = { getDefaultsFor: () => [] };

vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => VIEW_STATE }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => DIALOG_STATE }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));
vi.mock('../state/useCalendarDefaultReminders', () => ({
  useCalendarDefaultReminders: () => REMINDERS,
}));
vi.mock('../state/useTitleSuggestions', async () => {
  const actual = await vi.importActual<typeof import('../state/useTitleSuggestions')>(
    '../state/useTitleSuggestions',
  );
  return { ...actual, useTitleSuggestions: () => [] };
});

afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
  invokeMock.mockClear();
  openEventGroupCarry.mockClear();
  onFile.groups = [];
  onFile.seriesRows = [];
  onFile.events = {};
  onFile.eventGate = null;
  onFile.privateRows = [];
  onFile.privateGate = null;
  onFile.createdOver = null;
  answers.length = 0;
  announced.length = 0;
  vi.restoreAllMocks();
});

/** Pretend the device is in Berlin, whatever zone the test machine is in. */
function deviceInBerlin() {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
    ...real,
    timeZone: 'Europe/Berlin',
  });
}

const calls = (command: string) => invokeMock.mock.calls.filter((call) => call[0] === command);
const updatesSent = () =>
  calls('update_event').map((call) => (call[1] as { event: CalendarEvent }).event);

async function open(event: CalendarEvent | null) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
}

const input = (label: RegExp) => screen.getByLabelText(label) as HTMLInputElement;
const zoneButton = () => screen.getByRole('button', { name: /^zeitzone beginn: /i });
const save = (name = /^speichern$/i) => fireEvent.click(screen.getByRole('button', { name }));

/** Opens the picker from the zone button and picks the first row whose text
 *  starts with `row`, after searching for `query` (none: the rows above the
 *  list). */
async function pick(row: string, query = '') {
  // As a key or a click would, the button has the focus first: the picker
  // gives it back there when it closes.
  zoneButton().focus();
  fireEvent.click(zoneButton());
  const picker = await screen.findByRole('dialog', { name: /^zeitzone beginn$/i });
  if (query !== '') {
    fireEvent.change(within(picker).getByRole('combobox', { name: /^zeitzone suchen$/i }), {
      target: { value: query },
    });
  }
  const option = within(picker)
    .getAllByRole('option')
    .find((candidate) => candidate.textContent?.startsWith(row));
  if (!option) throw new Error(`no row ${row}`);
  await act(async () => {
    fireEvent.mouseDown(option);
  });
}

/** The weekday question, once it opened with the focus on "Zeitzone nicht
 *  ändern". */
async function question() {
  const dialog = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
  const keep = within(dialog).getByRole('button', { name: 'Zeitzone nicht ändern' });
  await waitFor(() => expect(document.activeElement).toBe(keep));
  return { dialog, keep };
}

/** The question's own buttons, without the header's close button. */
const answerButtons = (dialog: HTMLElement) =>
  within(dialog)
    .getAllByRole('button')
    .filter((button) => !button.classList.contains('modal__close'));

/** Settles the focus moves the dialogs make in microtasks. */
const settle = () => act(async () => {});

describe('EventDialog → the zone button', () => {
  it('names the zone in effect and opens a dialog', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    const button = zoneButton();
    expect(button).toHaveAccessibleName('Zeitzone Beginn: UTC (ohne Sommerzeit)');
    expect(button.getAttribute('aria-haspopup')).toBe('dialog');
    fireEvent.click(button);
    expect(await screen.findByRole('dialog', { name: /^zeitzone beginn$/i })).toBeTruthy();
  });

  it('is there for a single event too, at each edge (E2)', async () => {
    deviceInBerlin();
    await open({ ...UTC_SERIES, recurrence: null } as unknown as CalendarEvent);
    expect(zoneButton().getAttribute('aria-haspopup')).toBe('dialog');
    const end = screen.getByRole('button', { name: /^zeitzone ende: /i });
    fireEvent.click(end);
    expect(await screen.findByRole('dialog', { name: /^zeitzone ende$/i })).toBeTruthy();
  });

  it('is not there for an all-day event', async () => {
    deviceInBerlin();
    await open({ ...UTC_SERIES, all_day: true } as unknown as CalendarEvent);
    expect(screen.queryByRole('button', { name: /^zeitzone (beginn|ende): /i })).toBeNull();
  });
});

describe('EventDialog → the weekday question (138a)', () => {
  it('opens after the picker with the focus on "Zeitzone nicht ändern", the answers after it', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog, keep } = await question();
    expect(document.activeElement).not.toBe(document.body);
    // The picker is gone; only the question is asked.
    expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
    expect(answerButtons(dialog).map((button) => button.textContent)).toEqual([
      'Zeitzone nicht ändern',
      'Jeden Mittwoch und Sonntag, wie die Regel sagt (Termine rücken einen Tag vor)',
      'Jeden Montag und Donnerstag, wo die Termine jetzt liegen',
    ]);
    // The message is read with whichever button has the focus.
    for (const button of answerButtons(dialog)) {
      expect(button).toHaveAccessibleDescription(
        'In Berlin fällt der Beginn auf Montag, 23. November, 00:30; die Regel sagt jeden Mittwoch und Sonntag.',
      );
    }
    expect(keep.className).not.toMatch(/danger|primary/);
    expect(announced).toEqual([]);
  });

  it('takes an answer, leaves the focus on the zone button and says it once', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(zoneButton()).toHaveAccessibleName('Zeitzone Beginn: Berlin, Europa, UTC+01:00');
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(
      /^Zeitzone Beginn: Berlin\. Zeitzone Ende ebenfalls Berlin\. Die Serie beginnt zum selben Zeitpunkt: Montag, 23\. November, 00:30 .*auf dieser Uhr\. Wiederholt sich jeden Montag und Donnerstag\.$/,
    );
    // The fields stand on Berlin's clock, the device's: plain labels.
    expect(input(/^startdatum$/i).value).toBe('2026-11-23');
    expect(input(/^startzeit$/i).value).toBe('00:30');
  });

  it('moves the start where the rule says, and says so', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(announced).toEqual([
      'Zeitzone Beginn: Berlin. Zeitzone Ende ebenfalls Berlin. Die Serie beginnt jetzt am Sonntag, 22. November, 00:30 auf dieser Uhr.',
    ]);
    expect(input(/^startdatum$/i).value).toBe('2026-11-22');
    expect(input(/^startzeit$/i).value).toBe('00:30');
  });

  it.each([
    ['the keep button', (keep: HTMLElement) => fireEvent.click(keep)],
    ['Escape', (keep: HTMLElement) => fireEvent.keyDown(keep, { key: 'Escape' })],
  ])('changes nothing with %s, and says so', async (_how, act_) => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { keep } = await question();
    act_(keep);
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(announced).toEqual(['Zeitzone Beginn nicht geändert: UTC (ohne Sommerzeit)']);
    expect(zoneButton()).toHaveAccessibleName('Zeitzone Beginn: UTC (ohne Sommerzeit)');
    expect(input(/^startzeit \(utc\)$/i).value).toBe('23:30');
  });

  it('has no button for an answer the core refuses, and says why', async () => {
    deviceInBerlin();
    // The fourth Sunday: where the events fall now cannot be named on
    // Berlin's clock (ordinal_weekday).
    await open(withRule('FREQ=MONTHLY;BYDAY=4SU'));
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    const buttons = answerButtons(dialog).map((button) => button.textContent);
    expect(buttons).toHaveLength(2);
    expect(buttons[0]).toBe('Zeitzone nicht ändern');
    expect(buttons[1]).toMatch(/wie die Regel sagt/);
    expect(dialog.textContent).toMatch(/Die Tage, wo die Termine jetzt liegen, gehen nicht: /);
  });

  it('refuses a change no answer can carry out, says why, and keeps the zone', async () => {
    deviceInBerlin();
    // A rule with its own hours (time_of_day): neither answer can be written.
    await open(withRule('FREQ=DAILY;BYHOUR=23'));
    await pick('Berlin', 'Berlin');
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(announced).toEqual([
      'Zeitzone Beginn nicht geändert, denn die Serie lässt sich so nicht verschieben: ihre Regel legt eigene Uhrzeiten fest.',
    ]);
    expect(zoneButton()).toHaveAccessibleName('Zeitzone Beginn: UTC (ohne Sommerzeit)');
    expect(input(/^startzeit \(utc\)$/i).value).toBe('23:30');
  });
});

describe('EventDialog → the zone in effect chosen again', () => {
  it('changes nothing, says so, and saves a stored Europe/Kiev as it is spelled', async () => {
    deviceInBerlin();
    await open({
      ...UTC_SERIES,
      start: '2026-11-23T07:00:00.000Z',
      end: '2026-11-23T08:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: 'Europe/Kiev',
      end_tzid: 'Europe/Kiev',
    } as unknown as CalendarEvent);
    await pick('Aktuell');
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(announced).toEqual([
      'Zeitzone Beginn nicht geändert: Europe/Kiev (nicht in Aperios Liste)',
    ]);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updatesSent()[0].recurrence).toEqual({
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: [],
    });
    expect(updatesSent()[0].tzid).toBe('Europe/Kiev');
    expect(updatesSent()[0].end_tzid).toBe('Europe/Kiev');
  });
});

describe('EventDialog → the whole-series save after a zone answer (question 12)', () => {
  const DELETED = '2026-11-25T23:30:00.000Z';
  const coreAnswer = (which: 'asNow' | 'asRule') => {
    const change = seriesClockChange({
      rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
      start: SUNDAY_LATE,
      exceptions: [DELETED],
      fromTzid: null,
      toTzid: 'Europe/Berlin',
      endsByDate: false,
    });
    const answer = change?.[which];
    if (answer?.outcome !== 'changed') throw new Error('the core gave no answer');
    return answer;
  };

  async function answered(name: RegExp) {
    await open(withRule('FREQ=WEEKLY;BYDAY=SU,WE', [DELETED]));
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name }));
    await settle();
  }

  it('writes the new zone, the rewritten rule and the moved exceptions', async () => {
    deviceInBerlin();
    await answered(/wo die termine jetzt liegen$/i);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = coreAnswer('asNow');
    expect(Date.parse(sent.start)).toBe(Date.parse(SUNDAY_LATE));
    expect(sent.recurrence).toEqual({
      rrule: answer.rrule,
      exceptions: answer.exceptions,
    });
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/Berlin');
  });

  it('writes a start the rule moved once, with its exceptions', async () => {
    deviceInBerlin();
    await answered(/wie die regel sagt/i);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = coreAnswer('asRule');
    expect(Date.parse(sent.start)).toBe(Date.parse(answer.start));
    expect(Date.parse(sent.end) - Date.parse(sent.start)).toBe(3_600_000);
    expect(sent.recurrence).toEqual({
      rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
      exceptions: answer.exceptions,
    });
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/Berlin');
  });

  it('moves the rule from the answer, not from the stored start, when the date moves too', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    // A week later on Berlin's clock: Sunday 29 November, 00:30.
    expect(input(/^startdatum$/i).value).toBe('2026-11-22');
    fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-11-29' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    expect(sent.start).toBe('2026-11-28T23:30:00.000Z');
    // Moved again from the stored start, the rule would have moved by six
    // days on UTC's clock, to Saturdays and Tuesdays.
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=SU,WE');
    expect(sent.tzid).toBe('Europe/Berlin');
  });

  it('asks to save a start changed before the choice first, and opens nothing', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    fireEvent.change(input(/^startdatum \(utc\)$/i), { target: { value: '2026-11-29' } });
    zoneButton().focus();
    fireEvent.click(zoneButton());
    await settle();
    expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
    expect(announced).toContain(
      'Zeitzone Beginn nicht geändert: Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.',
    );
    expect(document.activeElement).toBe(zoneButton());
  });

  it('asks to save a series that opened all-day and got times first', async () => {
    deviceInBerlin();
    // Mondays all day from 23 November, on the device's days.
    const allDay = {
      ...UTC_SERIES,
      start: new Date(2026, 10, 23).toISOString(),
      end: new Date(2026, 10, 24).toISOString(),
      all_day: true,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [new Date(2026, 10, 30).toISOString()] },
    } as unknown as CalendarEvent;
    await open(allDay);
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig/i }));
    zoneButton().focus();
    fireEvent.click(zoneButton());
    await settle();
    expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
    expect(announced).toContain(
      'Zeitzone Beginn nicht geändert: Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.',
    );
  });

  it('keeps the deletions where all-day is switched on after an answer', async () => {
    deviceInBerlin();
    // Mondays at 09:00 in Berlin, two of them deleted, one in winter and one
    // in summer.
    const berlin = {
      ...UTC_SERIES,
      start: '2026-11-23T08:00:00.000Z',
      end: '2026-11-23T09:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: ['2026-12-07T08:00:00.000Z', '2027-07-05T07:00:00.000Z'],
      },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent;
    await open(berlin);
    await pick('New York', 'new york');
    await settle();
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig/i }));
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    expect(sent.all_day).toBe(true);
    // Both deleted Mondays stay deleted, as without the zone choice.
    expect(sent.recurrence?.exceptions).toHaveLength(2);
  });

  it('goes through the question about lost occurrences where the calendar would drop them', async () => {
    deviceInBerlin();
    answers.push(() =>
      Promise.reject(
        coreError(Facts.exceptionsWouldBeLost({ rewrite: 'slot', changed: 1, deleted: 0 })),
      ),
    );
    await answered(/wo die termine jetzt liegen$/i);
    save();
    const loss = await screen.findByRole('dialog', { name: /vorkommen gehen verloren/i });
    fireEvent.click(within(loss).getByRole('button', { name: /trotzdem speichern/i }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(2));
    const [first, second] = updatesSent();
    expect(first.accepts_exception_loss).toBeFalsy();
    expect(second.accepts_exception_loss).toBe(true);
    expect(second.tzid).toBe('Europe/Berlin');
  });
});

describe('EventDialog → the changed occurrences move with the zone (95a)', () => {
  it.each([
    ['as they fall now', /wo die termine jetzt liegen$/i, 'asNow' as const],
    ['as the rule says', /wie die regel sagt/i, 'asRule' as const],
  ])('sends how far the answer moved the occurrences, %s', async (_how, name, which) => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name }));
    await settle();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const answer = seriesClockChange({
      rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
      start: SUNDAY_LATE,
      exceptions: [],
      fromTzid: null,
      toTzid: 'Europe/Berlin',
      endsByDate: false,
    })?.[which];
    if (answer?.outcome !== 'changed') throw new Error('the core gave no answer');
    expect(updatesSent()[0].occurrence_shift_minutes).toBe(answer.movedMinutes);
    expect(answer.movedMinutes).toBe(which === 'asNow' ? 60 : -1380);
  });

  it('sends the sum of two choices', async () => {
    deviceInBerlin();
    // Mondays 09:00 in Berlin: New York (03:00 there) and on to Chicago
    // (02:00), on the same Monday each time, so nothing asks.
    const start = '2026-11-23T08:00:00.000Z';
    await open({
      ...UTC_SERIES,
      start,
      end: '2026-11-23T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent);
    await pick('New York', 'new york');
    await settle();
    await pick('Chicago', 'chicago');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const first = seriesClockChange({
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      start,
      exceptions: [],
      fromTzid: 'Europe/Berlin',
      toTzid: 'America/New_York',
      endsByDate: false,
    });
    const second = seriesClockChange({
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      start,
      exceptions: [],
      fromTzid: 'America/New_York',
      toTzid: 'America/Chicago',
      endsByDate: false,
    });
    expect(first?.asks).toBe(false);
    expect(second?.asks).toBe(false);
    if (first?.asNow.outcome !== 'changed' || second?.asNow.outcome !== 'changed') {
      throw new Error('the core gave no answer');
    }
    expect(updatesSent()[0].occurrence_shift_minutes).toBe(
      first.asNow.movedMinutes + second.asNow.movedMinutes,
    );
    expect(updatesSent()[0].occurrence_shift_minutes).toBe(-420);
    expect(updatesSent()[0].tzid).toBe('America/Chicago');
  });

  it('sends none without a zone change', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Abendrunde neu' },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updatesSent()[0]).not.toHaveProperty('occurrence_shift_minutes');
  });

  it('sends none where all-day is switched on after the zone', async () => {
    deviceInBerlin();
    await open({
      ...UTC_SERIES,
      start: '2026-11-23T08:00:00.000Z',
      end: '2026-11-23T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent);
    await pick('New York', 'new york');
    await settle();
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig/i }));
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updatesSent()[0].all_day).toBe(true);
    expect(updatesSent()[0]).not.toHaveProperty('occurrence_shift_minutes');
  });

  it('reads a changed occurrence at its new slot when the date moves after the zone', async () => {
    deviceInBerlin();
    // The Wednesday 9 December occurrence was changed, and its slot is listed
    // among the exceptions, as Exchange lists it.
    const changedSlot = '2026-12-09T23:30:00.000Z';
    await open(withRule('FREQ=WEEKLY;BYDAY=SU,WE', [changedSlot]));
    onFile.seriesRows = [
      {
        ...UTC_SERIES,
        id: 'ev-utc::rid::2026-12-09T23:30:00Z',
        start: '2026-12-10T08:00:00.000Z',
        end: '2026-12-10T09:00:00.000Z',
        recurrence: null,
      },
    ];
    // Berlin as the rule says: every occurrence 1380 wall minutes back, onto
    // 00:30 Berlin on the rule's own days.
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    expect(input(/^startdatum$/i).value).toBe('2026-11-22');
    // Then a week later.
    fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-11-29' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(calls('get_series_rows')).toHaveLength(1);
    const sent = updatesSent()[0];
    expect(sent.start).toBe('2026-11-28T23:30:00.000Z');
    // The changed occurrence's slot on Berlin's clock, Wednesday 9 December
    // 00:30, stays an exception the row stands in for. Read at its old slot,
    // it was a deletion and moved with the date.
    expect((sent.recurrence?.exceptions ?? []).map((x) => Date.parse(x))).toEqual([
      Date.parse('2026-12-08T23:30:00Z'),
    ]);
    // The zone part of the move rides along; the date part does not (TODO.md).
    expect(sent.occurrence_shift_minutes).toBe(-1380);
  });
});

describe('EventDialog → the carry to the group after a zone change (143a)', () => {
  const inGroup = (copy: CalendarEvent = { ...UTC_SERIES, id: 'ev-copy' } as CalendarEvent) => {
    onFile.groups = [
      {
        id: 'g1',
        created_at: '2026-06-01T00:00:00Z',
        updated_at: '2026-06-01T00:00:00Z',
        members: [
          { calendar_id: 'cal-work', event_id: 'ev-utc', title: 'Abendrunde', starts_at: SUNDAY_LATE, added_at: '2026-06-01T00:00:00Z' },
          { calendar_id: 'cal-work', event_id: 'ev-copy', title: 'Abendrunde', starts_at: SUNDAY_LATE, added_at: '2026-06-01T00:00:01Z' },
        ],
      },
    ];
    onFile.events = { 'ev-copy': copy };
  };
  const payload = () =>
    openEventGroupCarry.mock.calls[0][0] as {
      before: CarryableFields;
      after: CarryableFields;
      zoneMove: ZoneMove | null;
      zoneVerdicts: Record<string, ZoneCarry> | null;
      copyZones: CopyZonesAsked | null;
    };
  const COPY_KEY = carryTargetKey({ calendar_id: 'cal-work', event_id: 'ev-copy' });

  it('offers the carry for a moved start without a zone change', async () => {
    deviceInBerlin();
    inGroup();
    await open(UTC_SERIES);
    fireEvent.change(input(/^startzeit \(utc\)$/i), { target: { value: '22:30' } });
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    expect(payload().zoneMove ?? null).toBeNull();
    // The series' zones ride along as they are (3.9a); unchanged, no copy is
    // asked of them.
    expect(payload().before.zone).toEqual({ tzid: null, end_tzid: null });
    expect(payload().after.zone).toEqual({ tzid: null, end_tzid: null });
    expect(payload().copyZones ?? null).toBeNull();
  });

  it('offers it for a series the save handed back under a new id, anchored there', async () => {
    // Exchange folds its ChangeKey into the id, and the host moves the member
    // onto the id the save came back with (Toni's manual round, 2026-11-28).
    deviceInBerlin();
    inGroup();
    const group = onFile.groups[0] as { members: Array<{ event_id: string }> };
    group.members[0].event_id = 'ev-utc|ck2';
    answers.push((event) => Promise.resolve({ ...(event as CalendarEvent), id: 'ev-utc|ck2' }));
    await open(UTC_SERIES);
    fireEvent.change(input(/^startzeit \(utc\)$/i), { target: { value: '22:30' } });
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { anchor } = openEventGroupCarry.mock.calls[0][0] as { anchor: unknown };
    expect(anchor).toEqual({ calendar_id: 'cal-work', event_id: 'ev-utc|ck2' });
  });

  it('offers it with the zone and not the start where the answer moved the start', async () => {
    deviceInBerlin();
    inGroup();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { before, after, zoneMove, zoneVerdicts } = payload();
    expect(before.zone).toEqual({ tzid: null, end_tzid: null });
    expect(after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    // Measured against the series as the answer left it: the start the
    // answer moved is no change of the user's.
    expect(Date.parse(before.start)).toBe(Date.parse(after.start));
    expect(zoneMove?.movedMinutes).toBe(-1380);
    expect(zoneVerdicts?.[COPY_KEY]?.outcome).toBe('changed');
  });

  it('names the start too where a time was moved after the zone', async () => {
    deviceInBerlin();
    inGroup();
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    // On the device's own zone the field names no clock.
    fireEvent.change(input(/^startzeit( \(berlin\))?$/i), { target: { value: '01:30' } });
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { before, after, zoneVerdicts } = payload();
    expect(Date.parse(after.start) - Date.parse(before.start)).toBe(60 * 60_000);
    const verdict = zoneVerdicts?.[COPY_KEY];
    expect(verdict?.outcome).toBe('changed');
    if (verdict?.outcome === 'changed') expect(verdict.shiftMinutes).toBe(-1380 + 60);
  });

  // PR 4 review round 1: the gate before stage 13 counted a zone chosen and
  // then left behind (repeat off) as a zone change, and offered nothing.
  it('offers the plain carry where the repeat was turned off after a zone choice', async () => {
    deviceInBerlin();
    inGroup();
    // Stored on New York: the old gate read "no zone now" against it as a
    // zone change.
    await open({
      ...UTC_SERIES,
      recurrence: { ...UTC_SERIES.recurrence! },
      tzid: 'America/New_York',
      // Its end on its start's zone, as the readers give it.
      end_tzid: 'America/New_York',
    } as CalendarEvent);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'NONE' },
    });
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Abendrunde neu' },
    });
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { before, after, zoneMove, zoneVerdicts, copyZones } = payload();
    expect(zoneMove ?? null).toBeNull();
    expect(zoneVerdicts ?? null).toBeNull();
    expect(after.title).toBe('Abendrunde neu');
    // A single now, on the zone chosen: its zones go to the copies as a
    // single's do (3.9a, E12), and the copy that is a series is named (K4).
    expect(before.zone).toEqual({ tzid: 'America/New_York', end_tzid: 'America/New_York' });
    expect(after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(copyZones?.question).toEqual({ repeats: false, becameSeries: false });
    expect(copyZones?.verdicts[COPY_KEY]).toEqual({ outcome: 'refused', reason: 'a_series' });
  });

  // 3.9a (E12): a single's zones go to each copy as its own editor takes a
  // pick of them, each copy asked before the dialog opens.
  it("hands a single's zone change over with each copy's verdict", async () => {
    deviceInBerlin();
    const single = {
      ...UTC_SERIES,
      recurrence: null,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    inGroup({ ...single, id: 'ev-copy' } as CalendarEvent);
    await open(single);
    await pick('Berlin', 'Berlin');
    await settle();
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { before, after, zoneMove, copyZones } = payload();
    expect(zoneMove ?? null).toBeNull();
    expect(before.zone).toEqual({ tzid: 'America/New_York', end_tzid: 'America/New_York' });
    expect(after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(copyZones?.question).toEqual({ repeats: false, becameSeries: false });
    expect(copyZones?.verdicts[COPY_KEY]).toEqual({
      outcome: 'changed',
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
  });

  it("opens no carry where every copy already stands on a single's new zones", async () => {
    deviceInBerlin();
    const single = {
      ...UTC_SERIES,
      recurrence: null,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    // Its end on its start's zone, as the readers give it.
    inGroup({ ...single, id: 'ev-copy', tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' } as CalendarEvent);
    await open(single);
    await pick('Berlin', 'Berlin');
    await settle();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(0));
    await waitFor(() => expect(announced.at(-1)).toMatch(/Abendrunde.*wurde aktualisiert\.$/));
    expect(openEventGroupCarry).not.toHaveBeenCalled();
  });

  // 3.9a, review round 1: the zone the save gives a single without one
  // that becomes a series (H2) is the device's clock it stood on already.
  it('opens no carry where a single without a zone only became a series (H2)', async () => {
    deviceInBerlin();
    const single = { ...UTC_SERIES, recurrence: null, tzid: null, end_tzid: null } as unknown as CalendarEvent;
    inGroup({ ...single, id: 'ev-copy' } as CalendarEvent);
    await open(single);
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'WEEKLY' },
    });
    await settle();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updatesSent()[0].tzid).toBe('Europe/Berlin');
    await waitFor(() => expect(calls('event_groups_for_events').length).toBeGreaterThan(0));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    expect(openEventGroupCarry).not.toHaveBeenCalled();
  });

  it('names a series copy where a single became a series on a zone picked (K4)', async () => {
    deviceInBerlin();
    // Monday 07:00 in New York, Monday 13:00 in Berlin: no weekday moves.
    const at = { start: '2026-11-23T12:00:00.000Z', end: '2026-11-23T13:00:00.000Z' };
    const single = {
      ...UTC_SERIES,
      ...at,
      recurrence: null,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent;
    inGroup({
      ...single,
      id: 'ev-copy',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    } as CalendarEvent);
    await open(single);
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'WEEKLY' },
    });
    await pick('Berlin', 'Berlin');
    await settle();
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { after, copyZones } = payload();
    expect(after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(copyZones?.question).toEqual({ repeats: true, becameSeries: true });
    expect(copyZones?.verdicts[COPY_KEY]).toEqual({ outcome: 'refused', reason: 'a_series' });
  });

  // Review round 3: a single without a zone stood on the device's clock
  // (E10); a series on UTC stands on another, so it is a change too.
  it('names a series copy where a single without a zone became a series on UTC (E10, K4)', async () => {
    deviceInBerlin();
    // Monday 13:00 in Berlin, Monday 12:00 in UTC: no weekday moves.
    const at = { start: '2026-11-23T12:00:00.000Z', end: '2026-11-23T13:00:00.000Z' };
    const single = { ...UTC_SERIES, ...at, recurrence: null, tzid: null, end_tzid: null } as unknown as CalendarEvent;
    inGroup({
      ...single,
      id: 'ev-copy',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    } as CalendarEvent);
    await open(single);
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'WEEKLY' },
    });
    await pick('UTC (');
    await settle();
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { before, after, copyZones } = payload();
    expect(before.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(after.zone?.tzid ?? null).toBeNull();
    expect(copyZones?.question).toEqual({ repeats: true, becameSeries: true });
    expect(copyZones?.verdicts[COPY_KEY]).toEqual({ outcome: 'refused', reason: 'a_series' });
  });

  // Review round 4: where the calendar cannot store the device's zone, the
  // save itself leaves the new series on UTC (22a); nobody picked that.
  it("opens no carry where the calendar left a new series on UTC by itself (22a, H2)", async () => {
    deviceInBerlin();
    const calendar = CALENDARS[0] as unknown as { time_zones?: unknown };
    calendar.time_zones = ['America/New_York'];
    try {
      const at = { start: '2026-11-23T12:00:00.000Z', end: '2026-11-23T13:00:00.000Z' };
      const single = { ...UTC_SERIES, ...at, recurrence: null, tzid: null, end_tzid: null } as unknown as CalendarEvent;
      inGroup({ ...single, id: 'ev-copy' } as CalendarEvent);
      await open(single);
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'WEEKLY' },
      });
      await settle();
      save();
      const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
      fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem speichern' }));
      await waitFor(() => expect(calls('update_event')).toHaveLength(1));
      expect(updatesSent()[0].tzid ?? null).toBeNull();
      await waitFor(() => expect(calls('event_groups_for_events').length).toBeGreaterThan(0));
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 100));
      });
      expect(openEventGroupCarry).not.toHaveBeenCalled();
    } finally {
      delete calendar.time_zones;
    }
  });

  it('opens no carry where a single whose zones are only read became a series (H4, H2)', async () => {
    deviceInBerlin();
    const at = { start: '2026-11-23T12:00:00.000Z', end: '2026-11-23T13:00:00.000Z' };
    const single = {
      ...UTC_SERIES,
      ...at,
      recurrence: null,
      tzid: null,
      end_tzid: null,
      zones_read_only: true,
    } as unknown as CalendarEvent;
    inGroup({ ...single, id: 'ev-copy', zones_read_only: false } as CalendarEvent);
    await open(single);
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'WEEKLY' },
    });
    await settle();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updatesSent()[0].tzid ?? null).toBeNull();
    await waitFor(() => expect(calls('event_groups_for_events').length).toBeGreaterThan(0));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
    });
    expect(openEventGroupCarry).not.toHaveBeenCalled();
  });

  it('asks each copy of the zones where an all-day single got times of day (T10)', async () => {
    deviceInBerlin();
    const allDay = {
      ...UTC_SERIES,
      recurrence: null,
      all_day: true,
      start: '2026-11-25T00:00:00.000Z',
      end: '2026-11-26T00:00:00.000Z',
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent;
    inGroup({ ...allDay, id: 'ev-copy' } as CalendarEvent);
    await open(allDay);
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    await settle();
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { before, after, copyZones } = payload();
    expect(before.zone ?? null).toBeNull();
    expect(after.all_day).toBe(false);
    expect(after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
    expect(copyZones?.question).toEqual({ repeats: false, becameSeries: false });
    expect(copyZones?.verdicts[COPY_KEY]).toEqual({
      outcome: 'changed',
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
  });

  it('offers none where every copy already stands as the series does and nothing else changed', async () => {
    deviceInBerlin();
    const change = seriesClockChange({
      rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
      start: SUNDAY_LATE,
      exceptions: [],
      fromTzid: null,
      toTzid: 'Europe/Berlin',
      endsByDate: false,
    });
    const answer = change?.asRule;
    if (answer?.outcome !== 'changed') throw new Error('the core refused the test series');
    inGroup({
      ...zoneAppliedSeries(UTC_SERIES, answer, { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' }),
      id: 'ev-copy',
    } as CalendarEvent);
    await open(UTC_SERIES);
    await pick('Berlin', 'Berlin');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    await waitFor(() => expect(announced.at(-1)).toMatch(/Abendrunde.*wurde aktualisiert\.$/));
    await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(0));
    expect(openEventGroupCarry).not.toHaveBeenCalled();
  });

  // 3.9b (K9 to K11): "Nur diesen Termin" asks each copy before the offer
  // what writing its own occurrence would do, and hands the answers over
  // with whether the changed occurrence's series is all-day.
  it('hands each copy\'s occurrence over for "Nur diesen Termin"', async () => {
    deviceInBerlin();
    const TUESDAYS = {
      ...UTC_SERIES,
      id: 'ev-tue',
      start: '2026-11-24T10:00:00.000Z',
      end: '2026-11-24T11:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=TU', exceptions: [] },
    } as unknown as CalendarEvent;
    const member = (event_id: string, added_at: string) => ({
      calendar_id: 'cal-work',
      event_id,
      title: 'Abendrunde',
      starts_at: SUNDAY_LATE,
      added_at,
    });
    onFile.groups = [
      {
        id: 'g1',
        created_at: '2026-06-01T00:00:00Z',
        updated_at: '2026-06-01T00:00:00Z',
        members: [
          member('ev-utc', '2026-06-01T00:00:00Z'),
          member('ev-copy', '2026-06-01T00:00:01Z'),
          member('ev-tue', '2026-06-01T00:00:02Z'),
        ],
      },
    ];
    onFile.events = {
      'ev-utc': UTC_SERIES,
      'ev-copy': { ...UTC_SERIES, id: 'ev-copy' },
      'ev-tue': TUESDAYS,
    };
    /** Wednesday 25 November, 23:30 UTC. */
    const WEDNESDAY = '2026-11-25T23:30:00.000Z';
    await open(occurrenceOfSeries(UTC_SERIES, WEDNESDAY) as unknown as CalendarEvent);
    await settle();
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Abendrunde neu' },
    });
    // Made all-day: the slot is still where the timed series put it, so
    // the series as opened says how it pairs, not the occurrence as saved.
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    save();
    await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    const { scope, occurrence, occurrences } = openEventGroupCarry.mock.calls[0][0] as {
      scope: string;
      occurrence: string | null;
      occurrences: { slotAllDay: boolean; kinds: Record<string, string> } | null;
    };
    expect(scope).toBe('occurrence');
    expect(Date.parse(occurrence ?? '')).toBe(Date.parse(WEDNESDAY));
    // The copy's own Wednesday is carved out of its series (its calendar
    // keeps no changed occurrence); the Tuesday series has none there.
    expect(occurrences).toEqual({
      slotAllDay: false,
      kinds: {
        [carryTargetKey({ calendar_id: 'cal-work', event_id: 'ev-copy' })]: 'carve-out',
        [carryTargetKey({ calendar_id: 'cal-work', event_id: 'ev-tue' })]: 'no_occurrence',
      },
      // No zone changed: the copy's occurrence stands as it is (3.9c).
      verdicts: {
        [carryTargetKey({ calendar_id: 'cal-work', event_id: 'ev-copy' })]: { outcome: 'unchanged' },
      },
    });
  });

  // 3.9c (K5, E11, K12): a zone picked for "Nur diesen Termin" travels, and
  // each copy's occurrence is asked of it before the offer.
  it.each([
    [
      'kept inside its series, on a zone of its own (E11)',
      { stores_occurrence_exceptions: true, occurrence_zone: true },
      { outcome: 'changed', tzid: 'Europe/London', end_tzid: 'Europe/London' },
    ],
    [
      // Its calendar takes a zone picked for one occurrence, and carves it
      // out to keep it.
      'carved out of it (K9)',
      { stores_occurrence_exceptions: false, occurrence_zone: true },
      { outcome: 'refused', reason: 'carved_out' },
    ],
  ])('hands over the zone picked for "Nur diesen Termin" and each copy\'s verdict, %s', async (_how, keeps, verdict) => {
    deviceInBerlin();
    const calendar = CALENDARS[0] as unknown as Record<string, unknown>;
    Object.assign(calendar, keeps);
    try {
      inGroup();
      onFile.events['ev-utc'] = UTC_SERIES;
      const WEDNESDAY = '2026-11-25T23:30:00.000Z';
      await open(occurrenceOfSeries(UTC_SERIES, WEDNESDAY) as unknown as CalendarEvent);
      await settle();
      await pick('London', 'London');
      await settle();
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const { scope, before, after, occurrences } = openEventGroupCarry.mock.calls[0][0] as {
        scope: string;
        before: CarryableFields;
        after: CarryableFields;
        occurrences: { verdicts: Record<string, unknown> } | null;
      };
      expect(scope).toBe('occurrence');
      expect(before.zone).toEqual({ tzid: null, end_tzid: null });
      expect(after.zone).toEqual({ tzid: 'Europe/London', end_tzid: 'Europe/London' });
      expect(occurrences?.verdicts).toEqual({ [COPY_KEY]: verdict });
    } finally {
      delete calendar.stores_occurrence_exceptions;
      delete calendar.occurrence_zone;
    }
  });

  it.each([
    ['kept inside', true],
    ['carved out', false],
  ])('names no end zone for "Nur diesen Termin" where the series stores none at its end, %s', async (_how, inside) => {
    deviceInBerlin();
    const calendar = CALENDARS[0] as unknown as Record<string, unknown>;
    Object.assign(calendar, { stores_occurrence_exceptions: inside, occurrence_zone: true });
    try {
      const LONDON_SERIES = { ...UTC_SERIES, tzid: 'Europe/London', end_tzid: '' } as unknown as CalendarEvent;
      inGroup({ ...LONDON_SERIES, id: 'ev-copy' } as CalendarEvent);
      // A provider that hands the carved-out event back without its zones:
      // measured by the zones written, not by its answer.
      if (!inside) onFile.createdOver = { tzid: null, end_tzid: null };
      onFile.events['ev-utc'] = LONDON_SERIES;
      const WEDNESDAY = '2026-11-25T23:30:00.000Z';
      await open(occurrenceOfSeries(LONDON_SERIES, WEDNESDAY) as unknown as CalendarEvent);
      await settle();
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
        target: { value: 'Abendrunde neu' },
      });
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const { before, after, group, anchor } = openEventGroupCarry.mock.calls[0][0] as {
        before: CarryableFields;
        after: CarryableFields;
        group: Parameters<typeof planCarry>[0];
        anchor: Parameters<typeof planCarry>[1];
      };
      // Only the title changed: no zone, at either edge.
      expect(planCarry(group, anchor, before, after, () => true, (_cal, ev) => ev).changed).toEqual(['title']);
    } finally {
      delete calendar.stores_occurrence_exceptions;
      delete calendar.occurrence_zone;
    }
  });

  it('opens no carry for "Nur diesen Termin" where every copy stands on the zone picked already', async () => {
    deviceInBerlin();
    const calendar = CALENDARS[0] as unknown as Record<string, unknown>;
    Object.assign(calendar, { stores_occurrence_exceptions: true, occurrence_zone: true });
    try {
      const WEDNESDAY = '2026-11-25T23:30:00.000Z';
      inGroup();
      onFile.events['ev-utc'] = UTC_SERIES;
      // The copy's Wednesday stands on London's clock already.
      onFile.seriesRows = [
        {
          ...(occurrenceOfSeries({ ...UTC_SERIES, id: 'ev-copy' } as CalendarEvent, WEDNESDAY) as object),
          id: overrideIdFor('ev-copy', WEDNESDAY),
          recurrence: null,
          tzid: 'Europe/London',
          end_tzid: 'Europe/London',
        },
      ];
      await open(occurrenceOfSeries(UTC_SERIES, WEDNESDAY) as unknown as CalendarEvent);
      await settle();
      await pick('London', 'London');
      await settle();
      save();
      await waitFor(() => expect(calls('update_event')).toHaveLength(1));
      await waitFor(() => expect(calls('get_series_rows').length).toBeGreaterThan(0));
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 100));
      });
      expect(openEventGroupCarry).not.toHaveBeenCalled();
    } finally {
      delete calendar.stores_occurrence_exceptions;
      delete calendar.occurrence_zone;
    }
  });
});

describe('EventDialog → a new series keeps its typed times on the new clock', () => {
  it('says the typed times, and creates the series on the zone chosen', async () => {
    deviceInBerlin();
    await open(null);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Neu' },
    });
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'WEEKLY' },
    });
    const typed = {
      date: input(/^startdatum$/i).value,
      time: input(/^startzeit$/i).value,
    };
    await pick('New York', 'New York');
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(
      /^Zeitzone Beginn: New York\. Zeitzone Ende ebenfalls New York\. Die Uhrzeiten bleiben wie getippt und gelten jetzt auf dieser Uhr: /,
    );
    expect(input(/^startdatum \(new york\)$/i).value).toBe(typed.date);
    expect(input(/^startzeit \(new york\)$/i).value).toBe(typed.time);
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();

    save(/^anlegen$/i);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    const request = (calls('create_event')[0][1] as {
      request: { start: string; recurrence: Record<string, unknown>; tzid?: string | null; end_tzid?: string | null };
    }).request;
    const expected = fieldInstant(
      { ...typed, at: null },
      { kind: 'zone', tzid: 'America/New_York' },
    );
    expect(expected.kind).toBe('at');
    expect(Date.parse(request.start)).toBe(Date.parse((expected as { at: string }).at));
    expect(request.tzid).toBe('America/New_York');
    expect(request.end_tzid).toBe('America/New_York');
  });
});

describe('EventDialog → the whole series opened from one of its occurrences (2g-2c, 2d-2)', () => {
  /** Mondays and Thursdays at 21:00 in Berlin since 2 November: in Tokyo the
   *  series starts on a Tuesday, 05:00, and the weekday question is asked. */
  const MO_TH = {
    ...UTC_SERIES,
    id: 'ev-mt',
    start: '2026-11-02T20:00:00.000Z',
    end: '2026-11-02T21:00:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TH', exceptions: [] },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
  } as unknown as CalendarEvent;
  /** Its Monday, 7 December: Tuesday, 05:00 in Tokyo. */
  const MO_TH_DECEMBER = '2026-12-07T20:00:00.000Z';
  /** Mondays at 16:30 in Berlin since 6 July: 23:30 the same Monday in
   *  Tokyo, so nothing is asked; its winter occurrences stand an hour later
   *  there until they move with the series. */
  const MONDAYS = {
    ...UTC_SERIES,
    id: 'ev-mo',
    start: '2026-07-06T14:30:00.000Z',
    end: '2026-07-06T15:30:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
  } as unknown as CalendarEvent;

  /** The core's answers for moving `series` from Berlin onto Tokyo's clock. */
  const toTokyo = (series: CalendarEvent) => {
    const change = seriesClockChange({
      rrule: series.recurrence!.rrule,
      start: series.start,
      exceptions: series.recurrence!.exceptions ?? [],
      fromTzid: 'Europe/Berlin',
      toTzid: 'Asia/Tokyo',
      endsByDate: false,
    });
    if (change === null) throw new Error('the core gave no answer');
    return change;
  };
  const changed = (answer: ReturnType<typeof toTokyo>['asNow']) => {
    if (answer.outcome !== 'changed') throw new Error(answer.outcome);
    return answer;
  };

  /** Opens `row`, one occurrence of `series`, as the whole series, once the
   *  series' load has been asked for. */
  async function openAsWholeSeries(series: CalendarEvent, row: CalendarEvent) {
    onFile.events[series.id] = series;
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={row} initialScope="series" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(0));
    await settle();
  }
  const occurrence = (series: CalendarEvent, slot: string) =>
    occurrenceOfSeries(series, slot) as unknown as CalendarEvent;

  const tokyo = (field: 'startdatum' | 'startzeit') =>
    input(new RegExp(`^${field} \\((tokyo|tokio)\\)$`, 'i'));
  const weekday = (name: string) =>
    (screen.getByRole('checkbox', { name }) as HTMLInputElement).checked;
  /** A pick at the end, as `pick` makes one at the start. */
  async function pickAtTheEnd(row: string, query: string) {
    const button = screen.getByRole('button', { name: /^zeitzone ende: /i });
    button.focus();
    fireEvent.click(button);
    const picker = await screen.findByRole('dialog', { name: /^zeitzone ende$/i });
    fireEvent.change(within(picker).getByRole('combobox', { name: /^zeitzone suchen$/i }), {
      target: { value: query },
    });
    const option = within(picker)
      .getAllByRole('option')
      .find((candidate) => candidate.textContent?.startsWith(row));
    if (!option) throw new Error(`no row ${row}`);
    await act(async () => {
      fireEvent.mouseDown(option);
    });
    await settle();
  }

  it("opens the list at once: the occurrence's own start is no changed start", async () => {
    deviceInBerlin();
    await openAsWholeSeries(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
    expect(zoneButton()).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
    expect(screen.getByRole('button', { name: /^zeitzone ende: /i })).toBeTruthy();
    zoneButton().focus();
    fireEvent.click(zoneButton());
    expect(await screen.findByRole('dialog', { name: /^zeitzone beginn$/i })).toBeTruthy();
    expect(announced.filter((said) => /Speichere zuerst/.test(said))).toEqual([]);
  });

  it("moves the occurrence as the series moves, says it of the event, and saves the series' own start", async () => {
    deviceInBerlin();
    await openAsWholeSeries(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
    await pick('Tokyo', 'Tokyo');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    // Every Monday stands at 23:30 in Tokyo now, this one too.
    expect(tokyo('startdatum').value).toBe('2026-12-07');
    expect(tokyo('startzeit').value).toBe('23:30');
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/Der Termin beginnt jetzt am Montag, 7\. Dezember, 23:30 auf dieser Uhr\.$/);
    expect(announced[0]).not.toMatch(/Die Serie beginnt/);

    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = changed(toTokyo(MONDAYS).asNow);
    expect(sent.id).toBe('ev-mo');
    // Measured against the occurrence's first place, the series would start
    // an hour earlier.
    expect(sent.start).toBe('2026-07-06T14:30:00.000Z');
    expect(sent.end).toBe('2026-07-06T15:30:00.000Z');
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
    expect(sent.tzid).toBe('Asia/Tokyo');
    expect(sent.end_tzid).toBe('Asia/Tokyo');
    expect(sent.occurrence_shift_minutes).toBe(answer.movedMinutes);
  });

  it("asks the weekday question about the series' own start, not the occurrence's", async () => {
    deviceInBerlin();
    await openAsWholeSeries(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
    await pick('Tokyo', 'Tokyo');
    const { dialog } = await question();
    // The fields show 8 December: the start asked about is the series',
    // and says so, with its year.
    expect(dialog.textContent).toMatch(/fällt der Beginn der Serie auf Dienstag, 3\. November 2026, 05:00/);
    expect(dialog.textContent).not.toMatch(/8\. Dezember/);
  });

  it('"wie die Regel sagt" moves the occurrence to its Monday, and the save writes the answer once', async () => {
    deviceInBerlin();
    await openAsWholeSeries(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
    await pick('Tokyo', 'Tokyo');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton()));
    expect(tokyo('startdatum').value).toBe('2026-12-07');
    expect(tokyo('startzeit').value).toBe('05:00');
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/Der Termin beginnt jetzt am Montag, 7\. Dezember, 05:00 auf dieser Uhr\./);
    // The repeat field still says Mondays and Thursdays: the occurrence's
    // move is the answer's, not a new date.
    expect([weekday('Mo'), weekday('Do'), weekday('So'), weekday('Mi')]).toEqual([
      true,
      true,
      false,
      false,
    ]);

    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = changed(toTokyo(MO_TH).asRule);
    expect(Date.parse(sent.start)).toBe(Date.parse(answer.start));
    expect(Date.parse(sent.end) - Date.parse(sent.start)).toBe(3_600_000);
    expect(sent.recurrence).toEqual({ rrule: answer.rrule, exceptions: answer.exceptions });
    expect(sent.tzid).toBe('Asia/Tokyo');
    expect(sent.end_tzid).toBe('Asia/Tokyo');
    expect(sent.occurrence_shift_minutes).toBe(answer.movedMinutes);
  });

  it('"wo die Termine jetzt liegen" leaves the occurrence where it is and rewrites the rule', async () => {
    deviceInBerlin();
    await openAsWholeSeries(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
    await pick('Tokyo', 'Tokyo');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
    await settle();
    expect(tokyo('startdatum').value).toBe('2026-12-08');
    expect(tokyo('startzeit').value).toBe('05:00');
    expect(announced).toHaveLength(1);
    expect(announced[0]).not.toMatch(/beginnt jetzt/);

    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = changed(toTokyo(MO_TH).asNow);
    expect(sent.start).toBe(MO_TH.start);
    expect(sent.recurrence?.rrule).toBe(answer.rrule);
    expect(answer.rrule).toBe('FREQ=WEEKLY;BYDAY=TU,FR');
    expect(sent.tzid).toBe('Asia/Tokyo');
  });

  it('shows the rule the answer leaves, read where it put the series and the occurrence', async () => {
    deviceInBerlin();
    // Mondays and Thursdays at 17:30 in Berlin since 6 July: Tuesday,
    // 00:30 in Tokyo. Its winter occurrences stand an hour later there
    // until they move with the series; read against where the occurrence
    // stood, the series would start on a Monday in Tokyo, and the field
    // would move the rule back a day.
    const late = {
      ...MONDAYS,
      id: 'ev-late',
      start: '2026-07-06T15:30:00.000Z',
      end: '2026-07-06T16:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TH', exceptions: [] },
    } as unknown as CalendarEvent;
    await openAsWholeSeries(late, occurrence(late, '2026-12-07T16:30:00.000Z'));
    await pick('Tokyo', 'Tokyo');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
    await settle();
    expect(tokyo('startdatum').value).toBe('2026-12-08');
    expect(tokyo('startzeit').value).toBe('00:30');
    expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([false, true, false, true]);

    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    expect(sent.start).toBe(late.start);
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU,FR');
    expect(sent.tzid).toBe('Asia/Tokyo');
  });

  it("moves the series' rule with a changed occurrence's date after an answer (197)", async () => {
    deviceInBerlin();
    // The provider gave the Monday of 7 December a row of its own, without
    // a rule.
    const own = {
      ...MONDAYS,
      id: 'ev-mo::rid::2026-12-07T15:30:00Z',
      recurrence: null,
      start: '2026-12-07T15:30:00.000Z',
      end: '2026-12-07T16:30:00.000Z',
    } as unknown as CalendarEvent;
    await openAsWholeSeries(MONDAYS, own);
    await pick('London', 'London');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect([weekday('Mo'), weekday('Di')]).toEqual([true, false]);
    // A day later on London's clock: the series moves with it.
    fireEvent.change(input(/^startdatum \(london\)$/i), { target: { value: '2026-12-08' } });
    await settle();
    expect([weekday('Mo'), weekday('Di')]).toEqual([false, true]);

    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    expect(sent.id).toBe('ev-mo');
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
    expect(sent.tzid).toBe('Europe/London');
  });

  it("names no repeat the answer kept for a changed occurrence's series", async () => {
    deviceInBerlin();
    // Weekly from Monday, 6 July, the day taken from its start, as Apple
    // writes it; the provider moved the Monday of 7 December to Wednesday.
    const weekly = {
      ...MONDAYS,
      id: 'ev-wk',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    } as unknown as CalendarEvent;
    const moved = {
      ...weekly,
      id: 'ev-wk::rid::2026-12-07T15:30:00Z',
      recurrence: null,
      start: '2026-12-09T15:30:00.000Z',
      end: '2026-12-09T16:30:00.000Z',
    } as unknown as CalendarEvent;
    await openAsWholeSeries(weekly, moved);
    await pick('London', 'London');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(announced).toHaveLength(1);
    expect(announced[0]).not.toMatch(/Wiederholt sich/);
  });

  it("says the days an answer gives a changed occurrence's series", async () => {
    deviceInBerlin();
    // The provider moved the Monday of 7 December to Wednesday, 9 December.
    const moved = {
      ...MO_TH,
      id: 'ev-mt::rid::2026-12-07T20:00:00Z',
      recurrence: null,
      start: '2026-12-09T20:00:00.000Z',
      end: '2026-12-09T21:00:00.000Z',
    } as unknown as CalendarEvent;
    await openAsWholeSeries(MO_TH, moved);
    await pick('Tokyo', 'Tokyo');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
    await settle();
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/Wiederholt sich jeden Dienstag und Freitag\.$/);
  });

  it("names the series' start at the save's question too, and saves the answer once (H9)", async () => {
    deviceInBerlin();
    await openAsWholeSeries(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
    // A single asks nothing; repeating again on Mondays and Thursdays, the
    // save asks (H8, H9).
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'NONE' },
    });
    await pick('Tokyo', 'Tokyo');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
      target: { value: 'WEEKLY' },
    });
    for (const day of ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So']) {
      if (weekday(day) !== (day === 'Mo' || day === 'Do')) {
        fireEvent.click(screen.getByRole('checkbox', { name: day }));
      }
    }
    save();
    const dialog = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
    expect(dialog.textContent).toMatch(/fällt der Beginn der Serie auf Dienstag, 3\. November 2026, 05:00/);
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = changed(toTokyo(MO_TH).asRule);
    expect(sent.id).toBe('ev-mt');
    expect(Date.parse(sent.start)).toBe(Date.parse(answer.start));
    expect(sent.recurrence?.rrule).toBe(answer.rrule);
    expect(sent.tzid).toBe('Asia/Tokyo');
  });

  it("reads the days of a rewritten rule from the series' start, not from a changed occurrence's date", async () => {
    deviceInBerlin();
    // Mondays at 21:00 in Berlin until 1 March, the day taken from the
    // start: Tuesdays, 05:00 in Tokyo, so nothing is asked, and the answer
    // spells the end anew. The provider moved the Monday of 7 December to
    // Wednesday, 9 December: Thursday in Tokyo.
    const until = {
      ...MO_TH,
      id: 'ev-un',
      recurrence: { rrule: 'FREQ=WEEKLY;UNTIL=20270301T225959Z', exceptions: [] },
    } as unknown as CalendarEvent;
    const moved = {
      ...until,
      id: 'ev-un::rid::2026-12-07T20:00:00Z',
      recurrence: null,
      start: '2026-12-09T20:00:00.000Z',
      end: '2026-12-09T21:00:00.000Z',
    } as unknown as CalendarEvent;
    await openAsWholeSeries(until, moved);
    await pick('Tokyo', 'Tokyo');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/Wiederholt sich jeden Dienstag\.$/);
  });

  it('opens the list again after an answer, and a date moved afterwards moves the series from the answer, once', async () => {
    deviceInBerlin();
    await openAsWholeSeries(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
    await pick('Tokyo', 'Tokyo');
    const { dialog } = await question();
    fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
    await settle();
    zoneButton().focus();
    fireEvent.click(zoneButton());
    const picker = await screen.findByRole('dialog', { name: /^zeitzone beginn$/i });
    fireEvent.keyDown(within(picker).getByRole('combobox', { name: /^zeitzone suchen$/i }), {
      key: 'Escape',
    });
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull());
    expect(announced.filter((said) => /Speichere zuerst/.test(said))).toEqual([]);
    // A week later on Tokyo's clock.
    fireEvent.change(tokyo('startdatum'), { target: { value: '2026-12-14' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = changed(toTokyo(MO_TH).asRule);
    expect(Date.parse(sent.start)).toBe(Date.parse(answer.start) + 7 * 86_400_000);
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO,TH');
    expect(sent.tzid).toBe('Asia/Tokyo');
    expect(sent.end_tzid).toBe('Asia/Tokyo');
  });

  it('writes an end chosen by itself where a new time rewrites the series from its start (E9, 198)', async () => {
    deviceInBerlin();
    await openAsWholeSeries(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
    // The end alone on London: a pick there takes the start along, a pick
    // at the start then leaves it (E9). Mondays on both clocks: nothing is
    // asked.
    await pickAtTheEnd('London', 'London');
    await pick('Berlin', 'Berlin');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(input(/^endzeit \(london\)$/i)).toBeTruthy();
    fireEvent.change(input(/^startzeit$/i), { target: { value: '17:00' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    expect(sent.start).toBe('2026-07-06T15:00:00.000Z');
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/London');
  });

  it("opens the edges as the series reads them, not as a changed occurrence carries them (E9, T9)", async () => {
    deviceInBerlin();
    // Mondays at 16:30 in Berlin, ending on New York's clock (E7); the
    // provider gave the occurrence of 7 December Tokyo on both edges.
    const flight = { ...MONDAYS, end_tzid: 'America/New_York' } as unknown as CalendarEvent;
    const own = {
      ...flight,
      id: 'ev-mo::rid::2026-12-07T15:30:00Z',
      recurrence: null,
      start: '2026-12-07T15:30:00.000Z',
      end: '2026-12-07T16:30:00.000Z',
      tzid: 'Asia/Tokyo',
      end_tzid: 'Asia/Tokyo',
    } as unknown as CalendarEvent;
    await openAsWholeSeries(flight, own);
    expect(screen.getByRole('button', { name: /^zeitzone ende: /i })).toHaveAccessibleName(
      /^Zeitzone Ende: New York/,
    );
    // The series' end stands by itself: a pick at the start leaves it.
    await pick('London', 'London');
    await settle();
    expect(input(/^endzeit \(new york\)$/i)).toBeTruthy();
    // The series' rule stays as it is: nothing about it is said.
    expect(announced.join(' ')).not.toMatch(/Wiederholt sich/);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updatesSent()[0].tzid).toBe('Europe/London');
    expect(updatesSent()[0].end_tzid).toBe('America/New_York');
  });

  it("opens the series' own edges and still takes the private reminders landing after them", async () => {
    deviceInBerlin();
    // The flight series ends on New York's clock (E7); the provider gave the
    // occurrence of 7 December Tokyo on both edges, linked.
    const flight = { ...MONDAYS, end_tzid: 'America/New_York' } as unknown as CalendarEvent;
    const own = {
      ...flight,
      id: 'ev-mo::rid::2026-12-07T15:30:00Z',
      recurrence: null,
      start: '2026-12-07T15:30:00.000Z',
      end: '2026-12-07T16:30:00.000Z',
      tzid: 'Asia/Tokyo',
      end_tzid: 'Asia/Tokyo',
    } as unknown as CalendarEvent;
    // Aperio's own reminder for the series, read after the series is loaded.
    let letPrivateIn = () => {};
    onFile.privateGate = new Promise<void>((resolve) => {
      letPrivateIn = resolve;
    });
    onFile.privateRows = [
      {
        calendar_id: 'cal-work',
        event_id: 'ev-mo',
        reminders: [{ kind: { type: 'relative', minutes_before: 1440 }, sound: null }],
        title: 'Abendrunde',
        starts_at: MONDAYS.start,
        updated_at: '2026-11-01T10:00:00.000Z',
      },
    ];
    await openAsWholeSeries(flight, own);
    const end = () => screen.getByRole('button', { name: /^zeitzone ende: /i });
    expect(end()).toHaveAccessibleName(/^Zeitzone Ende: New York/);
    await act(async () => letPrivateIn());
    await settle();
    expect(screen.queryAllByRole('group', { name: /Erinnerung \d/i })).toHaveLength(1);
    expect(end()).toHaveAccessibleName(/^Zeitzone Ende: New York/);
  });

  it("asks to save a start changed before the choice first: the occurrence's own start counts", async () => {
    deviceInBerlin();
    await openAsWholeSeries(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
    fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-14' } });
    zoneButton().focus();
    fireEvent.click(zoneButton());
    await settle();
    expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
    expect(announced).toContain(
      'Zeitzone Beginn nicht geändert: Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.',
    );
  });

  it("gives a series of days that gets times from an occurrence this device's zone (E1)", async () => {
    deviceInBerlin();
    // Mondays all day from 2 November, on the device's days.
    const days = {
      ...UTC_SERIES,
      id: 'ev-days',
      start: new Date(2026, 10, 2).toISOString(),
      end: new Date(2026, 10, 3).toISOString(),
      all_day: true,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent;
    await openAsWholeSeries(days, occurrence(days, new Date(2026, 11, 7).toISOString()));
    fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig/i }));
    fireEvent.change(input(/^startzeit$/i), { target: { value: '09:00' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    expect(sent.id).toBe('ev-days');
    expect(sent.all_day).toBe(false);
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/Berlin');
  });

  it('keeps the times of an occurrence the provider changed, and moves the series by the answer (95a)', async () => {
    deviceInBerlin();
    // Daily at 10:00 in Berlin since July, 8 December deleted: 17:00 in
    // Tokyo. The provider moved the occurrence of 7 December to 10:30; it
    // carries no rule, and none of the series' deletions.
    const daily = {
      ...MONDAYS,
      id: 'ev-daily',
      start: '2026-07-01T08:00:00.000Z',
      end: '2026-07-01T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: ['2026-12-08T09:00:00.000Z'] },
    } as unknown as CalendarEvent;
    const moved = {
      ...daily,
      id: 'ev-daily::rid::2026-12-07T09:00:00Z',
      start: '2026-12-07T09:30:00.000Z',
      end: '2026-12-07T10:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    await openAsWholeSeries(daily, moved);
    await pick('Tokyo', 'Tokyo');
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    // Its own times, now read in Tokyo.
    expect(tokyo('startzeit').value).toBe('18:30');
    expect(announced).toHaveLength(1);
    expect(announced[0]).not.toMatch(/beginnt jetzt/);
    expect(announced[0]).not.toMatch(/Wiederholt sich/);

    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = updatesSent()[0];
    const answer = changed(toTokyo(daily).asNow);
    expect(sent.id).toBe('ev-daily');
    expect(sent.start).toBe(daily.start);
    expect(sent.recurrence?.rrule).toBe('FREQ=DAILY');
    // The deletion moves with the series, as the series' own form moves it.
    expect(answer.exceptions).toHaveLength(1);
    expect(sent.recurrence?.exceptions).toEqual(answer.exceptions);
    expect(sent.tzid).toBe('Asia/Tokyo');
    expect(sent.occurrence_shift_minutes).toBe(answer.movedMinutes);
  });

  describe('the scope chosen in the form is a switch (2g-2d, H8, H11, H12)', () => {
    /** Opens `row` as from a reminder: the scope is chosen in the form, "Nur
     *  diesen Termin" first. */
    async function openFromReminder(series: CalendarEvent, row: CalendarEvent) {
      onFile.events[series.id] = series;
      await open(row);
      await settle();
    }
    const WHOLE = /^ganze serie$/i;
    const TAIL = /^diesen und alle folgenden$/i;
    const ONLY = /^nur diesen termin$/i;
    /** Chooses `name` under "Anwenden auf"; for the series or its tail once
     *  the series has loaded again. */
    async function scope(name: RegExp) {
      const loads = name !== ONLY;
      const before = calls('get_event_by_id').length;
      fireEvent.click(screen.getByRole('radio', { name }));
      await settle();
      if (loads) await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(before));
      await settle();
    }
    /** Every Monday from 7 December on Tokyo's clock, picked for the whole
     *  series and written without a question. */
    async function mondaysOnTokyo() {
      await openFromReminder(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
      await scope(WHOLE);
      await pick('Tokyo', 'Tokyo');
      await settle();
      expect([tokyo('startdatum').value, tokyo('startzeit').value]).toEqual(['2026-12-07', '23:30']);
      announced.length = 0;
    }
    /** Mondays and Thursdays on Tokyo's clock, answered "wo die Termine
     *  jetzt liegen": Tuesdays and Fridays. */
    async function moThOnTokyo() {
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      await scope(WHOLE);
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
      await settle();
      expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([false, true, false, true]);
      announced.length = 0;
    }

    it('takes the answers back for "Diesen und alle folgenden", keeps the pick there, and says so once (H11, H12, K8)', async () => {
      deviceInBerlin();
      await mondaysOnTokyo();
      await scope(TAIL);
      // The tail picks as a series of its own (K8): the pick applies there,
      // and the times before the answer stand on its clock. The zone stays,
      // so only the answers are named.
      expect(zoneButton()).toHaveAccessibleName(/^Zeitzone Beginn: (Tokyo|Tokio)/);
      expect([tokyo('startdatum').value, tokyo('startzeit').value]).toEqual(['2026-12-08', '00:30']);
      expect(announced).toEqual([
        'Die Antworten zur Zeitzone gelten hier nicht; ' +
          'die Zeiten stehen wieder wie vorher: Dienstag, 8. Dezember, 00:30 bis 01:30.',
      ]);
    });

    it('keeps the pick through the tail and back at the whole series, and the save answers it once (H11, K8)', async () => {
      deviceInBerlin();
      await mondaysOnTokyo();
      await scope(TAIL);
      announced.length = 0;
      await scope(WHOLE);
      expect(zoneButton()).toHaveAccessibleName(/^Zeitzone Beginn: (Tokyo|Tokio)/);
      // The occurrence where it stands, on Tokyo's clock: the answer that
      // moved it is gone. The tail answered nothing, and the clock stays:
      // nothing is said.
      expect([tokyo('startdatum').value, tokyo('startzeit').value]).toEqual(['2026-12-08', '00:30']);
      expect(announced).toEqual([]);

      save();
      await waitFor(() => expect(calls('update_event')).toHaveLength(1));
      // No "Ohne neue Zeitzone speichern?": the save answers the pick again.
      expect(screen.queryByRole('dialog', { name: /ohne neue zeitzone/i })).toBeNull();
      const sent = updatesSent()[0];
      expect(sent.start).toBe('2026-07-06T14:30:00.000Z');
      expect(sent.tzid).toBe('Asia/Tokyo');
      // The answer counts once, not twice.
      expect(sent.occurrence_shift_minutes).toBe(changed(toTokyo(MONDAYS).asNow).movedMinutes);
    });

    it('takes the answers back for "Nur diesen Termin", and says why the pick does not apply (H11, H13)', async () => {
      deviceInBerlin();
      await mondaysOnTokyo();
      await scope(ONLY);
      expect([input(/^startdatum$/i).value, input(/^startzeit$/i).value]).toEqual(['2026-12-07', '16:30']);
      expect(announced).toEqual([
        'Zeitzone Beginn und Ende: Berlin. Die Antworten zur Zeitzone gelten hier nicht; ' +
          'die Zeiten stehen wieder wie vorher: Montag, 7. Dezember, 16:30 bis 17:30. ' +
          'Die gewählte Zeitzone Tokyo gilt hier nicht. ' +
          'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
      ]);
    });

    it('puts the rule back, and the save asks the weekday question again (H11)', async () => {
      deviceInBerlin();
      await moThOnTokyo();
      await scope(TAIL);
      expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([true, false, true, false]);
      await scope(WHOLE);
      expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([true, false, true, false]);
      save();
      // Asked about the series' own start as stored: the answer is gone.
      const dialog = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
      expect(dialog.textContent).toMatch(/fällt der Beginn der Serie auf Dienstag, 3\. November 2026, 05:00/);
      expect(calls('update_event')).toHaveLength(0);
    });

    it('gives an all-day form its days back, as shown before the answer (H11)', async () => {
      deviceInBerlin();
      await moThOnTokyo();
      fireEvent.click(screen.getByRole('checkbox', { name: /ganztägig/i }));
      await settle();
      expect(input(/^startdatum$/i).value).toBe('2026-12-08');
      announced.length = 0;
      await scope(TAIL);
      expect(input(/^startdatum$/i).value).toBe('2026-12-07');
      expect(announced).toHaveLength(1);
      expect(announced[0]).toMatch(
        /^Die Antworten zur Zeitzone gelten hier nicht; die Tage stehen wieder wie vorher: Montag, 7\. Dezember\.$/,
      );
    });

    // That the switch leaves an untouched form untouched shows where
    // something still lands in it after the switch: the private reminders
    // below. Here the edges only, which a touched form shows the same.
    it('stands an untouched form on the edges of the scope chosen, and on the occurrence\'s again', async () => {
      deviceInBerlin();
      // Drawn before the series moved to Berlin: the row still says New York.
      const stale = {
        ...occurrence(MO_TH, MO_TH_DECEMBER),
        tzid: 'America/New_York',
        end_tzid: 'America/New_York',
      } as unknown as CalendarEvent;
      await openFromReminder(MO_TH, stale);
      expect(input(/^startzeit \(new york\)$/i).value).toBe('15:00');
      await scope(WHOLE);
      expect(zoneButton()).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
      expect(input(/^startzeit$/i).value).toBe('21:00');
      await scope(ONLY);
      expect(input(/^startzeit \(new york\)$/i).value).toBe('15:00');
      expect(screen.queryByRole('button', { name: /^zeitzone beginn: /i })).toBeNull();
    });

    it('puts the deletions back, and the save moves them once (H11)', async () => {
      deviceInBerlin();
      // 14 December deleted: on Tokyo's clock the answer moves it with its
      // Monday.
      const deleted = {
        ...MONDAYS,
        recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-12-14T15:30:00.000Z'] },
      } as unknown as CalendarEvent;
      await openFromReminder(deleted, occurrence(deleted, '2026-12-07T15:30:00.000Z'));
      await scope(WHOLE);
      await pick('Tokyo', 'Tokyo');
      await settle();
      await scope(TAIL);
      await scope(WHOLE);
      save();
      await waitFor(() => expect(calls('update_event')).toHaveLength(1));
      const answer = changed(toTokyo(deleted).asNow);
      const moved = answer.exceptions.map((at) => new Date(at).toISOString());
      expect(moved).toEqual(['2026-12-14T14:30:00.000Z']);
      expect(updatesSent()[0].recurrence?.exceptions).toEqual(answer.exceptions);
    });

    it('puts the start the rule was set at back: the tail keeps its days (H11)', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      await scope(WHOLE);
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      // The series' start stays a Monday in Tokyo: Sunday evening in Berlin.
      fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
      await settle();
      await scope(TAIL);
      expect([weekday('So'), weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([
        false,
        true,
        false,
        true,
        false,
      ]);
    });

    /** Its Thursday, 10 December: five weeks and three days after the
     *  series' first Monday. */
    const MO_TH_THURSDAY = '2026-12-10T20:00:00.000Z';
    const fiveDays = () => ['So', 'Mo', 'Di', 'Do', 'Fr'].map(weekday);

    it('keeps the days of a rule set for the whole series at "Diesen und alle folgenden", and writes them', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      fireEvent.click(screen.getByRole('checkbox', { name: 'Fr' }));
      await settle();
      expect(fiveDays()).toEqual([false, true, false, true, true]);
      // Read from the occurrence, not moved by the days between the series'
      // start and it.
      await scope(TAIL);
      expect(fiveDays()).toEqual([false, true, false, true, true]);
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { recurrence: { rrule: string } };
      }).request;
      expect(request.recurrence.rrule).toMatch(/BYDAY=MO,TH,FR(;|$)/);
    });

    it('keeps the days of a rule set at "Diesen und alle folgenden" for the whole series, and writes them', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(TAIL);
      fireEvent.click(screen.getByRole('checkbox', { name: 'Fr' }));
      await settle();
      expect(fiveDays()).toEqual([false, true, false, true, true]);
      await scope(WHOLE);
      expect(fiveDays()).toEqual([false, true, false, true, true]);
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].recurrence?.rrule).toMatch(/BYDAY=MO,TH,FR(;|$)/);
    });

    const sevenDays = () => ['So', 'Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa'].map(weekday);
    const MO_TH_FR = [false, true, false, false, true, true, false];

    /** The repeat under "Nur diesen Termin": a line to read (H14). */
    const repeatLine = () => screen.queryByRole('textbox', { name: /^wiederholung$/i }) as HTMLTextAreaElement | null;
    const WAY_OUT = 'Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.';

    it('shows the series\' rule under "Nur diesen Termin" as a line with the way to change it (H14, H19)', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      // "Nur diesen Termin" first: no controls, the rule this scope keeps.
      expect(screen.queryByRole('checkbox', { name: 'Fr' })).toBeNull();
      expect(screen.queryByRole('combobox', { name: /^wiederholung$/i })).toBeNull();
      const line = repeatLine();
      expect(line?.value).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
      expect(line?.getAttribute('aria-readonly')).toBe('true');
      // The scopes it names give the controls.
      await scope(WHOLE);
      expect(repeatLine()).toBeNull();
      expect(sevenDays()).toEqual([false, true, false, false, true, false, false]);
      await scope(ONLY);
      expect(repeatLine()?.value).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
    });

    it('moves the series\' rule with a date moved under "Nur diesen Termin" at "Diesen und alle folgenden"', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      // The date moved to Friday: "Nur diesen Termin" names the rule as
      // stored, which its save keeps.
      fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-11' } });
      await settle();
      expect(repeatLine()?.value).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
      // "Diesen und alle folgenden" moves it with the date: Tuesdays and
      // Fridays.
      await scope(TAIL);
      expect(sevenDays()).toEqual([false, false, true, false, false, true, false]);
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { recurrence: { rrule: string } };
      }).request;
      expect(request.recurrence.rrule).toMatch(/BYDAY=TU,FR(;|$)/);
    });

    it('says once that a rule changed elsewhere does not apply under "Nur diesen Termin", and keeps it for the way back (H17)', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(TAIL);
      // A day later, the rule moves with the date: Tuesdays and Fridays.
      // Wednesdays added there are set at Friday 11 December.
      fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-11' } });
      await settle();
      expect(sevenDays()).toEqual([false, false, true, false, false, true, false]);
      fireEvent.click(screen.getByRole('checkbox', { name: 'Mi' }));
      await settle();
      announced.length = 0;
      // "Nur diesen Termin" names the series' rule, which its save keeps, and
      // says the changed one does not apply here.
      await scope(ONLY);
      expect(repeatLine()?.value).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
      expect(announced).toEqual(['Die geänderte Wiederholung gilt hier nicht.']);
      fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-12' } });
      await settle();
      // Back at "Diesen und alle folgenden", it moves the one day the date
      // moved since: Wednesdays, Thursdays and Saturdays.
      announced.length = 0;
      await scope(TAIL);
      expect(announced).toEqual([]);
      expect(sevenDays()).toEqual([false, false, false, true, true, false, true]);
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { recurrence: { rrule: string } };
      }).request;
      // The days in the order they were ticked, each a day later.
      expect(request.recurrence.rrule).toMatch(/BYDAY=WE,SA,TH(;|$)/);
    });

    it('says the rule changed elsewhere does not apply also where the start is half typed (H17)', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(TAIL);
      fireEvent.click(screen.getByRole('checkbox', { name: 'Mi' }));
      await settle();
      fireEvent.change(input(/^startzeit$/i), { target: { value: '' } });
      await settle();
      announced.length = 0;
      await scope(ONLY);
      expect(announced).toEqual(['Die geänderte Wiederholung gilt hier nicht.']);
    });

    it('says nothing of the repeat where the rule the form carries is the series\'', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(TAIL);
      // Ticked and unticked: the rule as stored.
      fireEvent.click(screen.getByRole('checkbox', { name: 'Mi' }));
      await settle();
      fireEvent.click(screen.getByRole('checkbox', { name: 'Mi' }));
      await settle();
      announced.length = 0;
      await scope(ONLY);
      expect(announced).toEqual([]);
    });

    it('says nothing of the repeat where only a zone\'s answer moved the rule, taken back for "Nur diesen Termin" (H11, H17)', async () => {
      deviceInBerlin();
      // The answer wrote Tuesdays and Fridays; the rule itself was left
      // alone, and the switch takes the answer back with it.
      await moThOnTokyo();
      await scope(ONLY);
      expect(repeatLine()?.value).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
      expect(announced).toHaveLength(1);
      expect(announced[0]).toMatch(/Die Antworten zur Zeitzone gelten hier nicht; /);
      expect(announced[0]).not.toMatch(/Die geänderte Wiederholung gilt hier nicht\./);
    });

    it("joins the repeat's sentence to the zones' sentence, as one (H12, H17)", async () => {
      deviceInBerlin();
      await openFromReminder(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
      await scope(WHOLE);
      // Tuesdays added before the answer: taking the answer back keeps them.
      fireEvent.click(screen.getByRole('checkbox', { name: 'Di' }));
      await settle();
      await pick('Tokyo', 'Tokyo');
      await settle();
      expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
      announced.length = 0;
      await scope(ONLY);
      expect(repeatLine()?.value).toBe(`jeden Montag. ${WAY_OUT}`);
      expect(announced).toHaveLength(1);
      expect(announced[0]).toMatch(
        /^Zeitzone Beginn und Ende: Berlin\. Die Antworten zur Zeitzone gelten hier nicht; /,
      );
      expect(announced[0]).toMatch(
        / Die gewählte Zeitzone Tokyo gilt hier nicht\. .* Die geänderte Wiederholung gilt hier nicht\.$/,
      );
    });

    it('notes a rule changed while the start time is half typed at the start it was noted at', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(TAIL);
      fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-11' } });
      await settle();
      expect(sevenDays()).toEqual([false, false, true, false, false, true, false]);
      // Without a time the field cannot move the rule: it shows it as it
      // is, and Saturdays added there count from the start the row opened.
      fireEvent.change(input(/^startzeit$/i), { target: { value: '' } });
      await settle();
      expect(sevenDays()).toEqual([false, true, false, false, true, false, false]);
      fireEvent.click(screen.getByRole('checkbox', { name: 'Sa' }));
      await settle();
      // The time typed again, the whole rule moves the day the date moved:
      // Tuesdays, Fridays and Sundays.
      fireEvent.change(input(/^startzeit$/i), { target: { value: '21:00' } });
      await settle();
      expect(sevenDays()).toEqual([true, false, true, false, false, true, false]);
    });

    it('moves a month day the rule leaves to its start with a date moved under "Nur diesen Termin"', async () => {
      deviceInBerlin();
      // Every month on its start's day, the 2nd, naming no day.
      const monthly = {
        ...MO_TH,
        id: 'ev-mm',
        recurrence: { rrule: 'FREQ=MONTHLY', exceptions: [] },
      } as unknown as CalendarEvent;
      await openFromReminder(monthly, occurrence(monthly, '2026-12-02T20:00:00.000Z'));
      // "Nur diesen Termin", the date a day later: the line still names the
      // rule as stored, on the 2nd.
      fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-03' } });
      await settle();
      expect(repeatLine()?.value).toBe(`jeden Monat am 2. ${WAY_OUT}`);
      // "Diesen und alle folgenden" moves it the day the date moved, and
      // every two months is set there: the 3rd. (The choice's words come
      // from the start date there, so only the save shows the day.)
      await scope(TAIL);
      fireEvent.change(screen.getByRole('spinbutton', { name: /^alle wie viele monate$/i }), {
        target: { value: '2' },
      });
      await settle();
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { recurrence: { rrule: string } };
      }).request;
      expect(request.recurrence.rrule).toMatch(/(^|;)INTERVAL=2(;|$)/);
      expect(request.recurrence.rrule).toMatch(/(^|;)BYMONTHDAY=3(;|$)/);
    });

    it('names a month day the rule leaves to its start on the series\' clock, not the occurrence\'s', async () => {
      deviceInBerlin();
      // A series without a zone, every month at 23:30 UTC on the 2nd: on
      // this device's clock, where one occurrence's fields stand, it can be
      // the 3rd. (That clock is the machine's in a test: east of UTC, as in
      // Auckland or Berlin, it is the 3rd; elsewhere the test cannot tell.)
      const monthly = {
        ...UTC_SERIES,
        id: 'ev-mu',
        start: '2026-11-02T23:30:00.000Z',
        end: '2026-11-03T00:30:00.000Z',
        recurrence: { rrule: 'FREQ=MONTHLY', exceptions: [] },
      } as unknown as CalendarEvent;
      await openFromReminder(monthly, occurrence(monthly, '2026-12-02T23:30:00.000Z'));
      expect(repeatLine()?.value).toBe(`jeden Monat am 2. ${WAY_OUT}`);
      // The date never moved: the tail repeats on the 2nd.
      await scope(TAIL);
      fireEvent.change(screen.getByRole('spinbutton', { name: /^alle wie viele monate$/i }), {
        target: { value: '2' },
      });
      await settle();
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { recurrence: { rrule: string } };
      }).request;
      expect(request.recurrence.rrule).toMatch(/(^|;)INTERVAL=2(;|$)/);
      expect(request.recurrence.rrule).toMatch(/(^|;)BYMONTHDAY=2(;|$)/);
    });

    it('shows no repeat under "Nur diesen Termin" for an occurrence its calendar changed (H18)', async () => {
      deviceInBerlin();
      // Its 12 November occurrence, moved by its calendar: the row carries no
      // rule of its own, and the series is not read for it. It opens as "Nur
      // diesen Termin", without the scope in the form.
      const moved = {
        ...MO_TH,
        id: 'ev-mt::rid::2026-11-12T20:00:00Z',
        start: '2026-11-12T23:30:00.000Z',
        end: '2026-11-13T00:30:00.000Z',
        recurrence: null,
      } as unknown as CalendarEvent;
      onFile.events[MO_TH.id] = MO_TH;
      const { EventDialog } = await import('./EventDialog');
      render(
        <StrictMode>
          <EventDialog isOpen onClose={() => {}} event={moved} initialScope="occurrence" />
        </StrictMode>,
      );
      await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
      await settle();
      expect(repeatLine()).toBeNull();
      expect(screen.queryByRole('combobox', { name: /^wiederholung$/i })).toBeNull();
      expect(screen.queryByLabelText(/^wiederholung$/i)).toBeNull();
    });

    it('writes a rule set at a first occurrence moved to another day from the series\' own start', async () => {
      deviceInBerlin();
      // The series' first Monday, moved by its calendar to Tuesday 3 November.
      const first = {
        ...MO_TH,
        id: 'ev-mt::rid::2026-11-02T20:00:00Z',
        start: '2026-11-03T20:00:00.000Z',
        end: '2026-11-03T21:00:00.000Z',
        recurrence: null,
      } as unknown as CalendarEvent;
      await openFromReminder(MO_TH, first);
      await scope(TAIL);
      // A changed occurrence carries no rule of its own: weekly, on Fridays.
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'WEEKLY' },
      });
      await settle();
      fireEvent.click(screen.getByRole('checkbox', { name: 'Fr' }));
      await settle();
      const shown = sevenDays();
      expect(shown).toEqual([false, false, false, false, false, true, false]);
      // Nothing before it: the whole series is rewritten from its own Monday,
      // with the days the field showed.
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      const days = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'].filter((_, i) => shown[i]).join(',');
      expect(updatesSent()[0].recurrence?.rrule).toMatch(new RegExp(`BYDAY=${days}(;|$)`));
      expect(updatesSent()[0].start).toBe(MO_TH.start);
    });

    it('reads a month day the rule leaves to its start at the series\' start for the whole series', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      // Monthly from Thursday 10 December, for the whole series: it starts
      // on Monday 2 November, so it repeats on the 2nd.
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'MONTHLY' },
      });
      await settle();
      const on = () =>
        (screen.getByRole('combobox', { name: /^wiederholen am$/i }) as HTMLSelectElement)
          .selectedOptions[0].textContent;
      expect(on()).toBe('am 2.');
      fireEvent.change(screen.getByRole('spinbutton', { name: /^alle wie viele monate$/i }), {
        target: { value: '2' },
      });
      await settle();
      expect(on()).toBe('am 2.');
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].start).toBe(MO_TH.start);
      expect(updatesSent()[0].recurrence?.rrule).toMatch(/(^|;)BYMONTHDAY=2(;|$)/);
    });

    it('reads a month day set for the whole series at its start while the start time is half typed', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'MONTHLY' },
      });
      await settle();
      const on = () =>
        (screen.getByRole('combobox', { name: /^wiederholen am$/i }) as HTMLSelectElement)
          .selectedOptions[0].textContent;
      // Without a time the field shows the rule as set: on the 2nd, where
      // the series starts; every two months is set there too.
      fireEvent.change(input(/^startzeit$/i), { target: { value: '' } });
      await settle();
      expect(on()).toBe('am 2.');
      fireEvent.change(screen.getByRole('spinbutton', { name: /^alle wie viele monate$/i }), {
        target: { value: '2' },
      });
      await settle();
      fireEvent.change(input(/^startzeit$/i), { target: { value: '21:00' } });
      await settle();
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].start).toBe(MO_TH.start);
      expect(updatesSent()[0].recurrence?.rrule).toMatch(/(^|;)BYMONTHDAY=2(;|$)/);
    });

    it('reads a month day at the series\' start for the whole series also where nothing was set there', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      // The time cleared first: the rule is the series', read where it starts.
      fireEvent.change(input(/^startzeit$/i), { target: { value: '' } });
      await settle();
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'MONTHLY' },
      });
      await settle();
      const on = () =>
        (screen.getByRole('combobox', { name: /^wiederholen am$/i }) as HTMLSelectElement)
          .selectedOptions[0].textContent;
      expect(on()).toBe('am 2.');
      fireEvent.change(screen.getByRole('spinbutton', { name: /^alle wie viele monate$/i }), {
        target: { value: '2' },
      });
      await settle();
      fireEvent.change(input(/^startzeit$/i), { target: { value: '21:00' } });
      await settle();
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].recurrence?.rrule).toMatch(/(^|;)BYMONTHDAY=2(;|$)/);
    });

    it('reads a month day set for the whole series at the occurrence under "Diesen und alle folgenden", also with the time half typed', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'MONTHLY' },
      });
      await settle();
      const on = () =>
        (screen.getByRole('combobox', { name: /^wiederholen am$/i }) as HTMLSelectElement)
          .selectedOptions[0].textContent;
      expect(on()).toBe('am 2.');
      // The tail reads the rule from the occurrence, the 10th; so does the
      // field while the time is cleared.
      await scope(TAIL);
      expect(on()).toBe('am 10.');
      fireEvent.change(input(/^startzeit$/i), { target: { value: '' } });
      await settle();
      expect(on()).toBe('am 10.');
      fireEvent.change(screen.getByRole('spinbutton', { name: /^alle wie viele monate$/i }), {
        target: { value: '2' },
      });
      await settle();
      fireEvent.change(input(/^startzeit$/i), { target: { value: '21:00' } });
      await settle();
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { recurrence: { rrule: string } };
      }).request;
      expect(request.recurrence.rrule).toMatch(/(^|;)BYMONTHDAY=10(;|$)/);
    });

    it('reads a month day for the whole series at its start while the end time is half typed', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      // Only the start decides the days: the series' frame stays.
      fireEvent.change(input(/^endzeit$/i), { target: { value: '' } });
      await settle();
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), {
        target: { value: 'MONTHLY' },
      });
      await settle();
      expect(
        (screen.getByRole('combobox', { name: /^wiederholen am$/i }) as HTMLSelectElement)
          .selectedOptions[0].textContent,
      ).toBe('am 2.');
    });

    it('keeps the days of a rule changed while the series loads, and writes them', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      let release = () => {};
      onFile.eventGate = new Promise<void>((resolve) => {
        release = resolve;
      });
      fireEvent.click(screen.getByRole('radio', { name: WHOLE }));
      await settle();
      fireEvent.click(screen.getByRole('checkbox', { name: 'Fr' }));
      await settle();
      expect(sevenDays()).toEqual(MO_TH_FR);
      // Loaded, the field reads the series' start: the days stay.
      await act(async () => release());
      await settle();
      expect(sevenDays()).toEqual(MO_TH_FR);
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].recurrence?.rrule).toMatch(/BYDAY=MO,TH,FR(;|$)/);
    });

    it('moves a rule by the days the date moved since it was set, also after a switch', async () => {
      deviceInBerlin();
      await openFromReminder(MO_TH, occurrence(MO_TH, MO_TH_THURSDAY));
      await scope(WHOLE);
      fireEvent.click(screen.getByRole('checkbox', { name: 'Fr' }));
      await settle();
      // A day later: Tuesdays, Fridays and Saturdays.
      fireEvent.change(input(/^startdatum$/i), { target: { value: '2026-12-11' } });
      await settle();
      const moved = [false, false, true, false, false, true, true];
      expect(sevenDays()).toEqual(moved);
      await scope(TAIL);
      expect(sevenDays()).toEqual(moved);
      await scope(WHOLE);
      expect(sevenDays()).toEqual(moved);
    });

    it("saves the tail on the zone picked for the series where this device cannot use the series' own (26a, H11, K8)", async () => {
      deviceInBerlin();
      // This device cannot use US/Arizona: a save there that changed the
      // times would be refused (26a). The pick stays at the tail and applies
      // there, so nothing is refused. (Since K8 every scope that takes the
      // answers back keeps a usable pick, so measuring against the form
      // before the answers no longer shows in a refusal.)
      const Real = Intl.DateTimeFormat;
      vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (
        locales?: string | string[],
        options?: Intl.DateTimeFormatOptions,
      ) {
        if (options?.timeZone === 'US/Arizona') throw new RangeError('Invalid time zone specified: US/Arizona');
        return new Real(locales, options);
      } as unknown as typeof Intl.DateTimeFormat);
      // Mondays at 06:00 in Arizona since 6 July, 15:00 in Berlin then.
      const arizona = {
        ...MONDAYS,
        id: 'ev-az',
        start: '2026-07-06T13:00:00.000Z',
        end: '2026-07-06T14:00:00.000Z',
        tzid: 'US/Arizona',
        end_tzid: 'US/Arizona',
      } as unknown as CalendarEvent;
      await openFromReminder(arizona, occurrence(arizona, '2026-12-07T13:00:00.000Z'));
      await scope(WHOLE);
      // Every Monday at 15:00 in Berlin: this one an hour later.
      await pick('Berlin', 'Berlin');
      await settle();
      expect(input(/^startzeit$/i).value).toBe('15:00');
      // The tail keeps the pick (K8): the time before the answer, on Berlin's
      // clock.
      await scope(TAIL);
      expect(input(/^startzeit$/i).value).toBe('14:00');
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      expect(screen.queryByRole('alert')).toBeNull();
      expect((calls('create_event')[0][1] as { request: CalendarEvent }).request.tzid).toBe('Europe/Berlin');
    });

    it('says the times back on the clock the rule brought back puts them on (H11, H12, K8)', async () => {
      deviceInBerlin();
      // A series without a zone stands on UTC; with its repeat switched off
      // after the answer, the rule comes back, and the tail stands on the
      // zone picked for the series as a series of its own.
      await openFromReminder(UTC_SERIES, occurrence(UTC_SERIES, '2026-11-25T23:30:00.000Z'));
      await scope(WHOLE);
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
      await settle();
      fireEvent.change(screen.getByRole('combobox', { name: /^wiederholung$/i }), { target: { value: 'NONE' } });
      await settle();
      announced.length = 0;
      await scope(TAIL);
      expect(tokyo('startzeit').value).toBe('08:30');
      expect(announced).toEqual([
        'Die Antworten zur Zeitzone gelten hier nicht; ' +
          'die Zeiten stehen wieder wie vorher: Donnerstag, 26. November, 08:30 bis 09:30.',
      ]);
    });

    it('takes back every answer, to the form before the first (H11)', async () => {
      deviceInBerlin();
      await mondaysOnTokyo();
      // A second answer: every Monday at the series' time on New York's
      // clock, still a Monday.
      await pick('New York', 'New York');
      await settle();
      expect(input(/^startzeit \(new york\)$/i).value).toBe('10:30');
      // The form before the first answer, on the clock picked last (K8):
      // Monday 16:30 in Berlin.
      await scope(TAIL);
      expect([input(/^startdatum \(new york\)$/i).value, input(/^startzeit \(new york\)$/i).value]).toEqual([
        '2026-12-07',
        '10:30',
      ]);
    });

    it("puts a touched form back on the occurrence's own edges", async () => {
      deviceInBerlin();
      const stale = {
        ...occurrence(MO_TH, MO_TH_DECEMBER),
        tzid: 'America/New_York',
        end_tzid: 'America/New_York',
      } as unknown as CalendarEvent;
      await openFromReminder(MO_TH, stale);
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), { target: { value: 'Neu' } });
      await scope(WHOLE);
      expect(zoneButton()).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
      announced.length = 0;
      await scope(ONLY);
      expect(input(/^startzeit \(new york\)$/i).value).toBe('15:00');
      // The switch itself moves the fields onto the occurrence's clock.
      expect(announced).toEqual([
        'Zeitzone Beginn und Ende: New York. Die Zeiten stehen jetzt auf dieser Uhr: Montag, 7. Dezember, 15:00 bis 16:00.',
      ]);
    });

    it('cancels a save waiting for the series where the scope switches', async () => {
      deviceInBerlin();
      await openFromReminder(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
      let release = () => {};
      onFile.eventGate = new Promise<void>((resolve) => {
        release = resolve;
      });
      fireEvent.click(screen.getByRole('radio', { name: WHOLE }));
      await settle();
      save();
      await settle();
      fireEvent.click(screen.getByRole('radio', { name: TAIL }));
      await settle();
      await act(async () => release());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 200));
      });
      expect(calls('update_event')).toHaveLength(0);
      expect(calls('create_event')).toHaveLength(0);
      // Saved again, under the scope chosen.
      save();
      await waitFor(() => expect(calls('update_event').length + calls('create_event').length).toBeGreaterThan(0));
    });

    it('cancels a list of zones waiting for the series where the scope switches', async () => {
      deviceInBerlin();
      await openFromReminder(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
      let release = () => {};
      onFile.eventGate = new Promise<void>((resolve) => {
        release = resolve;
      });
      fireEvent.click(screen.getByRole('radio', { name: WHOLE }));
      await settle();
      zoneButton().focus();
      fireEvent.click(zoneButton());
      await settle();
      fireEvent.click(screen.getByRole('radio', { name: TAIL }));
      await settle();
      fireEvent.click(screen.getByRole('radio', { name: WHOLE }));
      await settle();
      await act(async () => release());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 200));
      });
      expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
    });

    it('takes the private reminders landing after a switch, the form untouched', async () => {
      deviceInBerlin();
      let letPrivateIn = () => {};
      onFile.privateGate = new Promise<void>((resolve) => {
        letPrivateIn = resolve;
      });
      onFile.privateRows = [
        {
          calendar_id: 'cal-work',
          event_id: 'ev-mo',
          reminders: [{ kind: { type: 'relative', minutes_before: 1440 }, sound: null }],
          title: 'Abendrunde',
          starts_at: MONDAYS.start,
          updated_at: '2026-11-01T10:00:00.000Z',
        },
      ];
      await openFromReminder(MONDAYS, occurrence(MONDAYS, '2026-12-07T15:30:00.000Z'));
      await scope(WHOLE);
      expect(zoneButton()).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
      await act(async () => letPrivateIn());
      await settle();
      expect(screen.queryAllByRole('group', { name: /Erinnerung \d/i })).toHaveLength(1);
    });
  });

  describe('"Diesen und alle folgenden" picks its zones as a series of its own (K8)', () => {
    /** Opens `row`, one occurrence of `series`, as its tail, once the
     *  series has loaded. */
    async function openAsTail(series: CalendarEvent, row: CalendarEvent) {
      onFile.events[series.id] = series;
      const { EventDialog } = await import('./EventDialog');
      render(
        <StrictMode>
          <EventDialog isOpen onClose={() => {}} event={row} initialScope="this_and_future" />
        </StrictMode>,
      );
      await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
      await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(0));
      await settle();
    }
    const created = () => (calls('create_event')[0][1] as { request: CalendarEvent }).request;
    const AS_NOW = /wo die termine jetzt liegen$/i;

    it("asks about the tail's first occurrence, and writes the tail as a new series on the clock picked", async () => {
      deviceInBerlin();
      // Monday 14 December deleted: Tuesday, 05:00 in Tokyo. Where the
      // occurrences stand now, the deletion stays at its instant; carried by
      // its day under the new rule it would fall on no Tuesday, and the
      // occurrence would come back.
      const deleted = {
        ...MO_TH,
        recurrence: { ...MO_TH.recurrence!, exceptions: ['2026-12-14T20:00:00.000Z'] },
      } as unknown as CalendarEvent;
      await openAsTail(deleted, occurrence(deleted, MO_TH_DECEMBER));
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      // The tail's own start in the plain sentence, not the series' first.
      expect(dialog.textContent).toMatch(/fällt der Beginn auf Dienstag, 8\. Dezember, 05:00/);
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([false, true, false, true]);
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const tail = created();
      expect(tail.start).toBe(MO_TH_DECEMBER);
      expect(tail.tzid).toBe('Asia/Tokyo');
      expect(tail.end_tzid).toBe('Asia/Tokyo');
      expect(tail.recurrence?.rrule).toMatch(/BYDAY=TU,FR(;|$)/);
      expect(tail.recurrence?.exceptions.map((at) => Date.parse(at))).toEqual([Date.parse('2026-12-14T20:00:00.000Z')]);
      // The head keeps its clock and its days, and ends before the cut.
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      const head = updatesSent()[0];
      expect(head.tzid).toBe('Europe/Berlin');
      expect(head.recurrence?.rrule).toMatch(/BYDAY=MO,TH/);
      expect(head.recurrence?.rrule).toMatch(/UNTIL=202612/);
    });

    it('writes a tail the rule moves before the cut from where the answer puts it, the head ending at the cut (K8)', async () => {
      deviceInBerlin();
      // Monday 14 December deleted: it moves with the rest.
      const deleted = {
        ...MO_TH,
        recurrence: { ...MO_TH.recurrence!, exceptions: ['2026-12-14T20:00:00.000Z'] },
      } as unknown as CalendarEvent;
      await openAsTail(deleted, occurrence(deleted, MO_TH_DECEMBER));
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
      await settle();
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const tail = created();
      // Mondays and Thursdays at 05:00 in Tokyo: the first one Monday 7
      // December, Sunday evening in Berlin.
      expect(tail.start).toBe('2026-12-06T20:00:00.000Z');
      expect(tail.tzid).toBe('Asia/Tokyo');
      expect(tail.recurrence?.rrule).toMatch(/BYDAY=MO,TH(;|$)/);
      // Monday 14 December, 05:00 in Tokyo.
      expect(tail.recurrence?.exceptions.map((at) => Date.parse(at))).toEqual([Date.parse('2026-12-13T20:00:00.000Z')]);
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(updatesSent()[0].recurrence?.rrule).toMatch(/UNTIL=202612/);
    });

    it('counts a tail of a series with a number of occurrences from the cut, once (K8)', async () => {
      deviceInBerlin();
      // Twenty from Monday 2 November: ten before Monday 7 December.
      const counted = {
        ...MO_TH,
        recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TH;COUNT=20', exceptions: [] },
      } as unknown as CalendarEvent;
      await openAsTail(counted, occurrence(counted, MO_TH_DECEMBER));
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      save();
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const tail = created();
      expect(tail.recurrence?.rrule).toMatch(/BYDAY=TU,FR(;|$)/);
      expect(tail.recurrence?.rrule).toMatch(/COUNT=10(;|$)/);
    });

    it.each([
      { spelling: 'Google', listed: [] as string[] },
      { spelling: 'Exchange', listed: ['2026-12-07T20:00:00.000Z'] },
    ])(
      'writes the tail of an occurrence its calendar changed as the scope prompt opens it, at its place in the series ($spelling, 126, K8)',
      async ({ listed }) => {
        deviceInBerlin();
        // Monday 7 December, moved an hour later by its calendar: a row of
        // its own. "Diesen und alle folgenden" opens the series at that
        // place (126), so the tail is an occurrence of the series, at the
        // series' time; the row is one of the series' rows. Exchange also
        // lists its place among the exceptions. Monday 14 December deleted.
        const series = {
          ...MO_TH,
          recurrence: { ...MO_TH.recurrence!, exceptions: [...listed, '2026-12-14T20:00:00.000Z'] },
        } as unknown as CalendarEvent;
        onFile.seriesRows = [
          {
            ...MO_TH,
            id: 'ev-mt::rid::2026-12-07T20:00:00Z',
            start: '2026-12-07T21:00:00.000Z',
            end: '2026-12-07T22:00:00.000Z',
            recurrence: null,
          },
        ];
        await openAsTail(series, occurrence(series, MO_TH_DECEMBER));
        expect(input(/^startzeit$/i).value).toBe('21:00');
        await pick('Tokyo', 'Tokyo');
        const { dialog } = await question();
        expect(dialog.textContent).toMatch(/fällt der Beginn auf Dienstag, 8\. Dezember, 05:00/);
        fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
        await settle();
        save();
        await waitFor(() => expect(calls('create_event')).toHaveLength(1));
        const tail = created();
        expect(tail.start).toBe(MO_TH_DECEMBER);
        expect(tail.tzid).toBe('Asia/Tokyo');
        expect(tail.recurrence?.rrule).toMatch(/BYDAY=TU,FR(;|$)/);
        // Only the real deletion goes along: the place the row stands in for
        // is the tail's own first occurrence, never deleted with it.
        expect(tail.recurrence?.exceptions.map((at) => Date.parse(at))).toEqual([Date.parse('2026-12-14T20:00:00.000Z')]);
        // The head ends before the cut, and the row goes with the cut.
        await waitFor(() => expect(updatesSent()).toHaveLength(1));
        expect(updatesSent()[0].recurrence?.rrule).toMatch(/UNTIL=20261207T195959Z/);
        expect(updatesSent()[0]).toMatchObject({ truncate_tail_overrides: true });
      },
    );

    it("stands a tail on its series' edges where the row carries others (E9, T9)", async () => {
      deviceInBerlin();
      // The series ends on London's clock; the row, drawn before that, on
      // Berlin's at both edges. A pick at the start leaves the series' end.
      const ends = { ...MO_TH, end_tzid: 'Europe/London' } as unknown as CalendarEvent;
      await openAsTail(ends, occurrence(MO_TH, MO_TH_DECEMBER));
      expect(screen.getByRole('button', { name: /^zeitzone ende: /i })).toHaveAccessibleName(/^Zeitzone Ende: London/);
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      expect(screen.getByRole('button', { name: /^zeitzone ende: /i })).toHaveAccessibleName(/^Zeitzone Ende: London/);
    });

    /** MO_TH and a copy of it in a group, so a save may offer the carry. */
    function withCopy() {
      onFile.groups = [
        {
          id: 'g1',
          created_at: '2026-06-01T00:00:00Z',
          updated_at: '2026-06-01T00:00:00Z',
          members: [
            { calendar_id: 'cal-work', event_id: MO_TH.id, title: MO_TH.title, starts_at: MO_TH.start, added_at: '2026-06-01T00:00:00Z' },
            { calendar_id: 'cal-work', event_id: 'ev-copy', title: MO_TH.title, starts_at: MO_TH.start, added_at: '2026-06-01T00:00:01Z' },
          ],
        },
      ];
      onFile.events['ev-copy'] = { ...MO_TH, id: 'ev-copy' };
    }

    /** What the tail's save handed the carry (3.9d). */
    const tailCarried = () =>
      openEventGroupCarry.mock.calls[0][0] as {
        scope: string;
        before: CarryableFields;
        after: CarryableFields;
        future: FutureCopiesAsked | null;
        zoneMove: ZoneMove | null;
        zoneVerdicts: Record<string, unknown> | null;
      };
    const TAIL_COPY = carryTargetKey({ calendar_id: 'cal-work', event_id: 'ev-copy' });

    it("offers the copies the carry after a zone picked for the tail, asked from each copy's cut (K5, K8, 3.9d-2)", async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), { target: { value: 'Neu' } });
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const sent = tailCarried();
      expect(sent.scope).toBe('future');
      expect(sent.zoneMove?.anchorBefore.tzid).toBe('Europe/Berlin');
      expect(sent.zoneMove?.anchorAfter.tzid).toBe('Asia/Tokyo');
      expect(sent.before.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
      expect(sent.after.zone).toEqual({ tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' });
      // The copy is asked of the core from its own cut, as a series' copy is
      // (143a): it is cut there and moves onto Tokyo's clock.
      expect(sent.future?.kinds).toEqual({ [TAIL_COPY]: 'split' });
      expect(sent.future?.verdicts[TAIL_COPY]).toMatchObject({ outcome: 'changed', tzid: 'Asia/Tokyo' });
      // Not as a whole series: no copy is asked from the series' start.
      expect(sent.zoneVerdicts).toBeNull();
    });

    it('offers the carry after a zone picked where the tail starts at the first occurrence (K5, 3.9d-2)', async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH.start));
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const sent = tailCarried();
      expect(sent.scope).toBe('future');
      expect(sent.zoneMove?.anchorAfter.tzid).toBe('Asia/Tokyo');
      // Nothing of the copy comes before the cut: it is rewritten whole, on
      // the new clock.
      expect(sent.future?.kinds).toEqual({ [TAIL_COPY]: 'whole' });
      expect(sent.future?.verdicts[TAIL_COPY]).toMatchObject({ outcome: 'changed', tzid: 'Asia/Tokyo' });
      expect(sent.zoneVerdicts).toBeNull();
    });

    it("measures the tail's edit from where the zone's answer put it, so the answer's move is no change of yours (143a, K13)", async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), { target: { value: 'Neu' } });
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
      await settle();
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const sent = tailCarried();
      // The answer moved the tail's start off the opened occurrence ...
      expect(Date.parse(sent.zoneMove!.appliedStart)).not.toBe(Date.parse(MO_TH_DECEMBER));
      // ... and the carry measures from there: no start or end of the user's
      // to offer, only the title and the zone.
      expect(Date.parse(sent.before.start)).toBe(Date.parse(sent.zoneMove!.appliedStart));
      expect(Date.parse(sent.after.start)).toBe(Date.parse(sent.before.start));
      expect(Date.parse(sent.after.end)).toBe(Date.parse(sent.before.end));
      expect(sent.before.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
      expect(sent.after.title).toBe('Neu');
    });

    it("offers the copies the carry where the tail ends on the series' own zone again (137a)", async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), { target: { value: 'Neu' } });
      await pick('Tokyo', 'Tokyo');
      let { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      // Back on Berlin: answered, but on the zone the copies already have.
      await pick('Berlin', 'Berlin');
      ({ dialog } = await question());
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([true, false, true, false]);
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
    });

    it("hands the tail's zones and what the cut does to each copy to the carry (3.9d)", async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), { target: { value: 'Neu' } });
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const sent = tailCarried();
      expect(sent.scope).toBe('future');
      expect(sent.before.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
      expect(sent.after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
      expect(sent.future).toEqual({
        repeats: true,
        kinds: { [TAIL_COPY]: 'split' },
        verdicts: { [TAIL_COPY]: { outcome: 'unchanged' } },
        rules: {},
      });
    });

    it("carries an end's zone changed alone in the tail to each copy's tail (E7, 3.9d)", async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH_DECEMBER));
      // The end picked on its own: a pick at the end moves the start along,
      // and the start goes back to Berlin.
      await pickAtTheEnd('London', 'London');
      await pick('Berlin', 'Berlin');
      await settle();
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      expect(created()).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/London' });
      const sent = tailCarried();
      expect(sent.after.zone).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'Europe/London' });
      expect(sent.future?.verdicts[TAIL_COPY]).toEqual({
        outcome: 'changed',
        tzid: 'Europe/Berlin',
        end_tzid: 'Europe/London',
      });
    });

    it('asks each copy from the cut where the tail starts at the first occurrence (3.9d)', async () => {
      deviceInBerlin();
      withCopy();
      await openAsTail(MO_TH, occurrence(MO_TH, MO_TH.start));
      fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), { target: { value: 'Neu' } });
      save();
      await waitFor(() => expect(openEventGroupCarry).toHaveBeenCalledTimes(1));
      const sent = tailCarried();
      expect(sent.scope).toBe('future');
      // Nothing of the copy comes before the cut: it is rewritten whole.
      expect(sent.future?.kinds).toEqual({ [TAIL_COPY]: 'whole' });
    });

    /** MO_TH with Monday 14 December deleted. */
    const DELETED = {
      ...MO_TH,
      recurrence: { ...MO_TH.recurrence!, exceptions: ['2026-12-14T20:00:00.000Z'] },
    } as unknown as CalendarEvent;

    it('rewrites the series from its first occurrence on the clock picked, its occurrences moved along (95a)', async () => {
      deviceInBerlin();
      await openAsTail(DELETED, occurrence(DELETED, DELETED.start));
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: /wie die regel sagt/i }));
      await settle();
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      expect(calls('create_event')).toHaveLength(0);
      const sent = updatesSent()[0];
      const answer = changed(toTokyo(DELETED).asRule);
      expect(sent.id).toBe(DELETED.id);
      expect(Date.parse(sent.start)).toBe(Date.parse(answer.start));
      expect(sent.recurrence?.rrule).toBe(answer.rrule);
      expect(sent.recurrence?.exceptions.map((at) => Date.parse(at))).toEqual(answer.exceptions.map((at) => Date.parse(at)));
      expect(sent.tzid).toBe('Asia/Tokyo');
      expect(sent.occurrence_shift_minutes).toBe(answer.movedMinutes);
    });

    it('keeps a deletion at its instant where the series from its first occurrence stays where it stands', async () => {
      deviceInBerlin();
      await openAsTail(DELETED, occurrence(DELETED, DELETED.start));
      await pick('Tokyo', 'Tokyo');
      const { dialog } = await question();
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      save();
      await waitFor(() => expect(updatesSent()).toHaveLength(1));
      const sent = updatesSent()[0];
      expect(sent.recurrence?.rrule).toMatch(/BYDAY=TU,FR(;|$)/);
      // Tuesday, 05:00 in Tokyo: the deleted Monday evening in Berlin.
      expect(sent.recurrence?.exceptions.map((at) => Date.parse(at))).toEqual([Date.parse('2026-12-14T20:00:00.000Z')]);
    });

    it("asks again at the tail's save once the whole series' answer was taken back (H8, H11)", async () => {
      deviceInBerlin();
      onFile.events[MO_TH.id] = MO_TH;
      await open(occurrence(MO_TH, MO_TH_DECEMBER));
      await settle();
      fireEvent.click(screen.getByRole('radio', { name: /^ganze serie$/i }));
      await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(0));
      await settle();
      await pick('Tokyo', 'Tokyo');
      const first = await question();
      fireEvent.click(within(first.dialog).getByRole('button', { name: AS_NOW }));
      await settle();
      const loads = calls('get_event_by_id').length;
      fireEvent.click(screen.getByRole('radio', { name: /^diesen und alle folgenden$/i }));
      await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(loads));
      await settle();
      // The answer is gone, the pick stays: the series' own days again.
      expect([weekday('Mo'), weekday('Di'), weekday('Do'), weekday('Fr')]).toEqual([true, false, true, false]);
      save();
      const dialog = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
      expect(dialog.textContent).toMatch(/fällt der Beginn auf Dienstag, 8\. Dezember, 05:00/);
      expect(calls('create_event')).toHaveLength(0);
      fireEvent.click(within(dialog).getByRole('button', { name: AS_NOW }));
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      expect(created().tzid).toBe('Asia/Tokyo');
      expect(created().recurrence?.rrule).toMatch(/BYDAY=TU,FR(;|$)/);
    });
  });
});

describe.each([
  ['the whole series', 'series' as const],
  ['"this and all following"', 'this_and_future' as const],
])('EventDialog → %s from an occurrence waits for its series (2g-2c)', (_scope, scope) => {
  /** Mondays and Thursdays at 21:00 in Berlin since 2 November. */
  const SERIES = {
    ...UTC_SERIES,
    id: 'ev-mt',
    start: '2026-11-02T20:00:00.000Z',
    end: '2026-11-02T21:00:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TH', exceptions: [] },
    tzid: 'Europe/Berlin',
    end_tzid: 'Europe/Berlin',
  } as unknown as CalendarEvent;
  /** Its Monday, 7 December, drawn before the series moved to Berlin: the
   *  row still says New York. */
  const STALE = {
    ...(occurrenceOfSeries(SERIES, '2026-12-07T20:00:00.000Z') as unknown as CalendarEvent),
    tzid: 'America/New_York',
    end_tzid: 'America/New_York',
  } as unknown as CalendarEvent;

  /** Opens the stale row with the series' load held back; returns what lets
   *  it through, and what closes the editor. `series` is what the load
   *  finds: `null` for none. */
  async function openHeld(series: CalendarEvent | null = SERIES) {
    let release = () => {};
    onFile.eventGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    if (series !== null) onFile.events[SERIES.id] = series;
    const { EventDialog } = await import('./EventDialog');
    const editor = (isOpen: boolean) => (
      <StrictMode>
        <EventDialog isOpen={isOpen} onClose={() => {}} event={STALE} initialScope={scope} />
      </StrictMode>
    );
    const { rerender } = render(editor(true));
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(0));
    await settle();
    return {
      release: () => act(async () => release()),
      close: () => rerender(editor(false)),
    };
  }

  it("saves only once the series is loaded, with the series' zone, not the row's", async () => {
    deviceInBerlin();
    const { release } = await openHeld();
    save();
    await settle();
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
    await release();
    if (scope === 'series') {
      await waitFor(() => expect(calls('update_event')).toHaveLength(1));
      expect(updatesSent()[0].tzid).toBe('Europe/Berlin');
      expect(updatesSent()[0].end_tzid).toBe('Europe/Berlin');
      expect(updatesSent()[0].start).toBe(SERIES.start);
    } else {
      await waitFor(() => expect(calls('create_event')).toHaveLength(1));
      const request = (calls('create_event')[0][1] as {
        request: { tzid?: string | null; end_tzid?: string | null };
      }).request;
      expect(request.tzid).toBe('Europe/Berlin');
      expect(request.end_tzid).toBe('Europe/Berlin');
    }
  });

  it('saves nothing where the editor closed while the series loaded', async () => {
    deviceInBerlin();
    const { release, close } = await openHeld();
    save();
    await settle();
    close();
    await release();
    // The frames the wait goes through, and a few more.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 200));
    });
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  it('saves once where Save is pressed twice while the series loads', async () => {
    deviceInBerlin();
    const { release } = await openHeld();
    save();
    save();
    await settle();
    await release();
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 200));
    });
    expect(calls(scope === 'series' ? 'update_event' : 'create_event')).toHaveLength(1);
  });

  it('says why, once, and writes nothing where a waiting save finds no series', async () => {
    deviceInBerlin();
    const { release } = await openHeld(null);
    save();
    await settle();
    await release();
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Die Serie konnte nicht geladen werden. Versuche es noch einmal, oder bearbeite nur diesen Termin.',
    );
    // The alert says it; the load's own announcement does not say it again.
    expect(announced.filter((said) => /konnte nicht geladen werden/.test(said))).toEqual([]);
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  it('says why and writes nothing where a waiting save finds the series no longer repeating', async () => {
    deviceInBerlin();
    const { release } = await openHeld({ ...SERIES, recurrence: null } as unknown as CalendarEvent);
    save();
    await settle();
    await release();
    expect((await screen.findByRole('alert')).textContent).toMatch(/wiederholt sich nicht mehr/);
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  if (scope === 'series') {
    it('keeps the focus in the dialog where the zone button it is on gives way to the 135a line', async () => {
      deviceInBerlin();
      const { release } = await openHeld(null);
      screen.getByRole('button', { name: /^zeitzone ende: /i }).focus();
      await release();
      await settle();
      const line = screen.getByDisplayValue(
        'Die Serie konnte nicht geladen werden. Versuche es noch einmal, oder bearbeite nur diesen Termin.',
      );
      expect(document.activeElement).toBe(line);
    });

    it("keeps the focus in the dialog where a line to read becomes the series' zone button", async () => {
      deviceInBerlin();
      // A Microsoft 365 occurrence: its row's zones are read-only (H4), the
      // series' are not.
      let release = () => {};
      onFile.eventGate = new Promise<void>((resolve) => {
        release = resolve;
      });
      onFile.events[SERIES.id] = SERIES;
      const { EventDialog } = await import('./EventDialog');
      render(
        <StrictMode>
          <EventDialog
            isOpen
            onClose={() => {}}
            event={{ ...STALE, zones_read_only: true } as unknown as CalendarEvent}
            initialScope="series"
          />
        </StrictMode>,
      );
      await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
      await settle();
      expect(screen.queryByRole('button', { name: /^zeitzone beginn: /i })).toBeNull();
      screen.getByRole('textbox', { name: /^zeitzone beginn/i }).focus();
      await act(async () => release());
      await settle();
      expect(document.activeElement).toBe(zoneButton());
    });

    it("opens the zone list only once the series is loaded, on the series' clock", async () => {
      deviceInBerlin();
      const { release } = await openHeld();
      zoneButton().focus();
      fireEvent.click(zoneButton());
      await settle();
      expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
      expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
      await release();
      expect(await screen.findByRole('dialog', { name: /^zeitzone beginn$/i })).toBeTruthy();
    });
  }
});
