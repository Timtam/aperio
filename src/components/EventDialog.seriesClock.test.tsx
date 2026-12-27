import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_RECURRENCE_CAPABILITIES, wallOf } from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';

/**
 * Times typed on the series' clock (DESIGN-series-time-zone.md, stage 12).
 *
 * A series' start and end are typed and shown on the clock it repeats on: its
 * zone, or UTC. Where that is not the device's clock, the labels name it and
 * the times on this device follow the end time as a read-only field. The
 * repeat field keeps the fields on their clock (E6); where it does move them
 * (H2), silently, it says so once when it is left (134a). A time the series'
 * clock skips is said under its field and refuses the save; a new series is
 * created with the zone the form gives it, never with a device stamp; and
 * "this and all following" loads its series when it opens and never falls
 * back to the device's clock (21a, 135a).
 *
 * The device is Berlin here, whatever clock the machine runs on.
 */

const { invokeMock, onFile, announced, announce } = vi.hoisted(() => {
  const announced: string[] = [];
  const announce = (message: string) => {
    announced.push(message);
  };
  /** What `get_event_by_id` answers: the series, or a failure. */
  const onFile: { series: unknown; fails: boolean } = { series: null, fails: false };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: unknown }).event);
    }
    if (command === 'create_event') {
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: 'created-1' });
    }
    if (command === 'get_event_by_id') {
      return onFile.fails
        ? Promise.reject({ code: 'network', message: 'offline' })
        : Promise.resolve(onFile.series);
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    if (command === 'get_whole_series') {
      return Promise.resolve({ series: onFile.series, rows: [] });
    }
    if (command === 'calendar_current_user_email' || command === 'get_user_pref') {
      return Promise.resolve(null);
    }
    return Promise.resolve([]);
  });
  return { invokeMock, onFile, announced, announce };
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

/** Mondays at 09:00 in New York from 15 June: 15:00 in Berlin. */
const NEW_YORK: CalendarEvent = {
  id: 'ev-ny',
  calendar_id: 'cal-work',
  title: 'Standup',
  description: null,
  location: null,
  start: '2026-06-15T13:00:00.000Z',
  end: '2026-06-15T14:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
  tzid: 'America/New_York',
  end_tzid: 'America/New_York',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

const STORE = {
  calendars: CALENDARS as Calendar[],
  colorLabels: [],
  selectedCalendarIds: new Set(['cal-work']),
};
const VIEW_STATE = { showHiddenCalendarTargets: false, anchor: new Date() };
const DIALOG_STATE = { openEventGroupCarry: () => {} };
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
  onFile.series = null;
  onFile.fails = false;
  announced.length = 0;
  (CALENDARS[0] as { recurrence_capabilities?: unknown }).recurrence_capabilities = {
    ...DEFAULT_RECURRENCE_CAPABILITIES,
  };
  delete (CALENDARS[0] as { time_zones?: unknown }).time_zones;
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

/**
 * A series zone whose clock moves against the test machine's between `from`
 * and `to`. The machine's zone is behind the device's old reading of a time,
 * which a series' time must not go by; CI runs this in UTC, New York and
 * Auckland, so no single zone would do: New York changes its clocks in March
 * 2026 where the machine does not, Tokyo never does.
 */
function zoneMovingAgainstMachine(from: string, to: string): string {
  const machine = (iso: string) => -new Date(iso).getTimezoneOffset();
  const on = (iso: string, zone: string) => {
    const wall = wallOf(iso, zone);
    if (!wall?.date || !wall.time) throw new Error(`no reading of ${iso} in ${zone}`);
    return (Date.parse(`${wall.date}T${wall.time}:00Z`) - Date.parse(iso)) / 60_000;
  };
  const moved = machine(to) - machine(from);
  const zone = ['America/New_York', 'Asia/Tokyo'].find(
    (candidate) => on(to, candidate) - on(from, candidate) !== moved,
  );
  if (zone === undefined) throw new Error('no zone moves against this machine');
  return zone;
}

async function open(
  event: CalendarEvent | null,
  initialScope?: 'series' | 'this_and_future' | 'occurrence',
) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} initialScope={initialScope} />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
}

const input = (label: RegExp) => screen.getByLabelText(label) as HTMLInputElement;
const repeatSelect = () =>
  screen.getByRole('combobox', { name: /^wiederholung$/i }) as HTMLSelectElement;
const save = (name = /^speichern$/i) => fireEvent.click(screen.getByRole('button', { name }));

describe('EventDialog → the labels name the series clock', () => {
  it('reads a series without a zone as "Startzeit (UTC)"', async () => {
    deviceInBerlin();
    await open({
      ...NEW_YORK,
      start: '2026-06-15T22:30:00.000Z',
      end: '2026-06-15T23:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent);
    expect(input(/^startzeit \(utc\)$/i).value).toBe('22:30');
    expect(input(/^startdatum \(utc\)$/i).value).toBe('2026-06-15');
    expect(input(/^endzeit \(utc\)$/i).value).toBe('23:30');
  });

  it('says the times on this device after the end time, as a read-only text field', async () => {
    deviceInBerlin();
    await open(NEW_YORK);
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    const hint = screen.getByRole('textbox', { name: /^auf diesem gerät \(berlin\)$/i });
    // A field with its own tab stop, never role=note (NVDA reads only
    // "Anmerkung" there).
    expect(hint.tagName).toBe('TEXTAREA');
    expect(hint.getAttribute('aria-readonly')).toBe('true');
    expect((hint as HTMLTextAreaElement).value).toBe('Montag, 15. Juni, 15:00 bis 16:00');
  });

  it('keeps the plain labels and no hint where the series runs on the device clock', async () => {
    deviceInBerlin();
    await open({
      ...NEW_YORK,
      start: '2026-06-15T07:00:00.000Z',
      end: '2026-06-15T08:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent);
    expect(input(/^startzeit$/i).value).toBe('09:00');
    expect(screen.queryByRole('textbox', { name: /auf diesem gerät/i })).toBeNull();
  });

  it('saves an untouched series with its stored instants and zone', async () => {
    deviceInBerlin();
    await open(NEW_YORK);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = (calls('update_event')[0][1] as { event: CalendarEvent }).event;
    expect(sent.start).toBe(NEW_YORK.start);
    expect(sent.end).toBe(NEW_YORK.end);
    expect(sent.recurrence).toEqual(NEW_YORK.recurrence);
    expect(sent.tzid).toBe(NEW_YORK.tzid);
  });

  it('reads a typed time on the series clock', async () => {
    deviceInBerlin();
    await open(NEW_YORK);
    fireEvent.change(input(/^startzeit \(new york\)$/i), { target: { value: '10:30' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = (calls('update_event')[0][1] as { event: CalendarEvent }).event;
    // 10:30 in New York (EDT) on 15 June, an hour and a half on, the end along.
    expect(sent.start).toBe('2026-06-15T14:30:00.000Z');
    expect(sent.end).toBe('2026-06-15T15:30:00.000Z');
    expect(sent.tzid).toBe('America/New_York');
  });
});

describe('EventDialog → the repeat field keeps the clock, and says it once where it moves (E6, H2, 134a)', () => {
  it('keeps a series on its zone when it stops repeating, and says nothing', async () => {
    deviceInBerlin();
    await open(NEW_YORK);
    const select = repeatSelect();
    select.focus();
    fireEvent.change(select, { target: { value: 'NONE' } });
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    repeatSelect().blur();
    expect(announced).toEqual([]);
  });

  it('moves a series on UTC to the device clock, silently while arrowing, and says it once when left', async () => {
    deviceInBerlin();
    await open({ ...NEW_YORK, tzid: null, end_tzid: null } as unknown as CalendarEvent);
    vi.useFakeTimers();
    const select = repeatSelect();
    select.focus();
    // Each arrow in the native select is a change.
    fireEvent.change(select, { target: { value: 'NONE' } });
    // On the device's clock at once: the labels lose their clock.
    expect(input(/^startzeit$/i).value).toBe(
      new Intl.DateTimeFormat('de', { hour: '2-digit', minute: '2-digit' }).format(
        new Date(NEW_YORK.start),
      ),
    );
    fireEvent.change(repeatSelect(), { target: { value: 'DAILY' } });
    expect(input(/^startzeit \(utc\)$/i).value).toBe('13:00');
    fireEvent.change(repeatSelect(), { target: { value: 'NONE' } });
    vi.advanceTimersByTime(5000);
    expect(announced).toEqual([]);

    repeatSelect().blur();
    // The times as the fields show them, on this machine's clock: the one
    // the device's fields stand on.
    const day = new Intl.DateTimeFormat('de', { weekday: 'long', day: 'numeric', month: 'long' });
    const time = new Intl.DateTimeFormat('de', { hour: '2-digit', minute: '2-digit' });
    const at = (iso: string) => new Date(iso);
    expect(announced).toEqual([
      `Keine Wiederholung. Die Zeiten stehen jetzt auf der Uhr dieses Geräts: ${day.format(at(NEW_YORK.start))}, ${time.format(at(NEW_YORK.start))} bis ${time.format(at(NEW_YORK.end))}.`,
    ]);
    vi.advanceTimersByTime(5000);
    expect(announced).toHaveLength(1);
  });

  it('says nothing when the field is left on the clock it was entered on', async () => {
    deviceInBerlin();
    await open(NEW_YORK);
    const select = repeatSelect();
    select.focus();
    fireEvent.change(select, { target: { value: 'NONE' } });
    fireEvent.change(repeatSelect(), { target: { value: 'WEEKLY' } });
    repeatSelect().blur();
    expect(announced).toEqual([]);
    // Back on the stored clock, holding the stored instant.
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
  });
});

describe('EventDialog → a time the series clock skips', () => {
  it('is said under the time field, marks it invalid and refuses the save', async () => {
    deviceInBerlin();
    // Sundays at 09:00 in New York, from 8 March 2026: the clocks go forward
    // at 02:00 that night.
    await open({
      ...NEW_YORK,
      start: '2026-03-08T13:00:00.000Z',
      end: '2026-03-08T14:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    const time = input(/^startzeit \(new york\)$/i);
    fireEvent.change(time, { target: { value: '02:30' } });

    const message = /^02:30 gibt es am 8\. März 2026 in New York nicht: Die Uhren werden vorgestellt\. Wähle eine andere Uhrzeit\.$/;
    const shown = screen.getByText(message);
    const field = input(/^startzeit \(new york\)$/i);
    expect(field.getAttribute('aria-invalid')).toBe('true');
    expect(field.getAttribute('aria-describedby')).toBe(shown.id);

    save();
    expect((await screen.findByRole('alert')).textContent).toMatch(message);
    expect(calls('update_event')).toHaveLength(0);
  });

  it('moves the rule to the day a skipped start shows, and notes a rule set there on it', async () => {
    deviceInBerlin();
    // Saturdays at 02:30 in New York from 28 February 2026.
    await open({
      ...NEW_YORK,
      start: '2026-02-28T07:30:00.000Z',
      end: '2026-02-28T08:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SA', exceptions: [] },
    } as unknown as CalendarEvent);
    const day = (name: string) => screen.getByRole('checkbox', { name }) as HTMLInputElement;
    const days = () => ['So', 'Mo', 'Di', 'Sa'].map((name) => day(name).checked);
    // Sunday 8 March, 02:30, a time the clock skips there: the field moves
    // the rule to Sundays all the same, and the user adds Mondays.
    fireEvent.change(input(/^startdatum \(new york\)$/i), { target: { value: '2026-03-08' } });
    await act(async () => {});
    screen.getByText(/^02:30 gibt es am 8\. März 2026 in New York nicht/);
    expect(days()).toEqual([true, false, false, false]);
    fireEvent.click(day('Mo'));
    await act(async () => {});
    // Given a time that exists, the rule stays on the days chosen.
    fireEvent.change(input(/^startzeit \(new york\)$/i), { target: { value: '03:30' } });
    await act(async () => {});
    expect(days()).toEqual([true, true, false, false]);
    // Set there: a day later, Mondays and Tuesdays.
    fireEvent.change(input(/^startdatum \(new york\)$/i), { target: { value: '2026-03-09' } });
    await act(async () => {});
    expect(days()).toEqual([false, true, true, false]);
  });

  it('notes a rule set while the start is skipped at midnight on the day the field shows', async () => {
    deviceInBerlin();
    // Thursdays at 23:30 in Nuuk from 4 March 2027. On Saturday 27 March
    // its clocks skip from 23:00 to Sunday's midnight.
    await open({
      ...NEW_YORK,
      start: '2027-03-05T01:30:00.000Z',
      end: '2027-03-05T02:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=TH', exceptions: [] },
      tzid: 'America/Nuuk',
      end_tzid: 'America/Nuuk',
    } as unknown as CalendarEvent);
    const day = (name: string) => screen.getByRole('checkbox', { name }) as HTMLInputElement;
    const days = () => ['Do', 'Fr', 'Sa', 'So'].map((name) => day(name).checked);
    fireEvent.change(input(/^startdatum \(nuuk\)$/i), { target: { value: '2027-03-27' } });
    await act(async () => {});
    screen.getByText(/^23:30 gibt es am 27\. März 2027 in Nuuk nicht/);
    // Saturday, the day the field shows, not the Sunday its old offset
    // would read: Saturdays, and Sundays added there.
    expect(days()).toEqual([false, false, true, false]);
    fireEvent.click(day('So'));
    await act(async () => {});
    fireEvent.change(input(/^startzeit \(nuuk\)$/i), { target: { value: '22:30' } });
    await act(async () => {});
    expect(days()).toEqual([false, false, true, true]);
  });
});

describe('EventDialog → a reminder the calendar does not keep', () => {
  // The calendar keeps no reminder after the start (no
  // reminder_capabilities): the save asks first, and the reminder sentence
  // names it (Toni, 2026-11-30: "Erinnerung kommt nicht an").
  it('asks before saving, and saves once the answer is yes', async () => {
    deviceInBerlin();
    await open({
      ...NEW_YORK,
      recurrence: null,
      reminders: [{ kind: { type: 'relative', minutes_before: -10 }, sound: null }],
    } as unknown as CalendarEvent);
    save();
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(
      /Eine Erinnerung nach Beginn käme in „Arbeit“ nicht an: Der Kalender speichert keine\./,
    );
    expect(calls('update_event')).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem speichern' }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
  });
});

describe('EventDialog → a new series', () => {
  it('is created with the zone the form gives it, never a device stamp', async () => {
    deviceInBerlin();
    // A calendar that cannot store Berlin: the new series starts on UTC
    // (22a), and the save asks first (Toni, 2026-11-30: "Serie auf UTC").
    // The calendar says so itself (T8).
    (CALENDARS[0] as { time_zones?: unknown }).time_zones = ['America/New_York'];
    await open(null);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Neu' },
    });
    fireEvent.change(repeatSelect(), { target: { value: 'WEEKLY' } });
    // No warning sentence after the end time any more.
    expect(screen.queryByDisplayValue(/die Serie steht auf UTC/)).toBeNull();
    save(/^anlegen$/i);
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(
      /kann die Zeitzone Berlin nicht speichern: Die Serie steht dann auf UTC/,
    );
    expect(calls('create_event')).toHaveLength(0);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem speichern' }));
    // Not in the same click: the save starts once the question has handed
    // the focus back, so a "please wait" never opens while it closes.
    expect(calls('create_event')).toHaveLength(0);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    // Yes does not send the focus to the zone: that is the way back after No.
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(document.activeElement).not.toBe(
      screen.queryByRole('button', { name: /^Zeitzone Beginn/ }),
    );
    const request = (calls('create_event')[0][1] as {
      request: { recurrence: Record<string, unknown>; tzid?: string | null; end_tzid?: string | null };
    }).request;
    expect(request.recurrence.rrule).toMatch(/^FREQ=WEEKLY/);
    // Stamped with the device's zone it would carry `tzid: Europe/Berlin`.
    expect(request.tzid ?? null).toBeNull();
  });

  it('writes nothing when the answer is no', async () => {
    deviceInBerlin();
    (CALENDARS[0] as { time_zones?: unknown }).time_zones = ['America/New_York'];
    await open(null);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Neu' },
    });
    fireEvent.change(repeatSelect(), { target: { value: 'WEEKLY' } });
    save(/^anlegen$/i);
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull(),
    );
    // No lands on the start's zone button, the way to a zone the calendar
    // stores — after the question's own focus restore, not before it.
    const zone = screen.getByRole('button', { name: /^Zeitzone Beginn/ });
    await waitFor(() => expect(document.activeElement).toBe(zone));
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(document.activeElement).toBe(zone);
    expect(calls('create_event')).toHaveLength(0);
  });

  it("gets the device's zone, written canonically, where the calendar stores it", async () => {
    deviceInBerlin();
    await open(null);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Neu' },
    });
    fireEvent.change(repeatSelect(), { target: { value: 'DAILY' } });
    save(/^anlegen$/i);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    const request = (calls('create_event')[0][1] as {
      request: { recurrence: Record<string, unknown>; tzid?: string | null; end_tzid?: string | null };
    }).request;
    expect(request.tzid).toBe('Europe/Berlin');
    // A series' end runs on its start's zone (DESIGN-event-time-zone.md, T1).
    expect(request.end_tzid).toBe('Europe/Berlin');
  });
});

describe('EventDialog → "this and all following" stands on the series clock (K8, 135a)', () => {
  /** An occurrence as the views expand it, carrying the series' rule. */
  const occurrence = (tzid: string | null) =>
    ({
      ...NEW_YORK,
      id: 'ev-ny@2026-07-06T13:00:00.000Z',
      series_id: 'ev-ny',
      occurrence_start: '2026-07-06T13:00:00.000Z',
      start: '2026-07-06T13:00:00.000Z',
      end: '2026-07-06T14:00:00.000Z',
      recurrence: { ...NEW_YORK.recurrence! },
      tzid,
      end_tzid: tzid,
    }) as unknown as CalendarEvent;

  const zoneButton = (edge: 'beginn' | 'ende') =>
    screen.getByRole('button', { name: new RegExp(`^zeitzone ${edge}: `, 'i') });

  it('loads the series when it opens, and stands on its clock with both pickers', async () => {
    deviceInBerlin();
    onFile.series = NEW_YORK;
    // The row says UTC; the series it belongs to says New York.
    await open(occurrence(null), 'this_and_future');
    expect(calls('get_event_by_id')).not.toHaveLength(0);
    await screen.findByLabelText(/^startzeit \(new york\)$/i);
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    // A series of its own from here on (K8): its zones can be picked.
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: New York/);
    expect(zoneButton('ende')).toHaveAccessibleName(/^Zeitzone Ende: New York/);
    expect(screen.queryByRole('textbox', { name: /^zeitzone beginn$/i })).toBeNull();
  });

  it('takes the loaded series on UTC over the zone the row still carries', async () => {
    deviceInBerlin();
    // Switched to UTC on another device; the cached row still says New York.
    onFile.series = {
      ...NEW_YORK,
      recurrence: { ...NEW_YORK.recurrence! },
      tzid: null,
      end_tzid: null,
    };
    await open(occurrence('America/New_York'), 'this_and_future');
    await screen.findByLabelText(/^startzeit \(utc\)$/i);
    expect(input(/^startzeit \(utc\)$/i).value).toBe('13:00');
    expect(zoneButton('beginn')).toHaveAccessibleName('Zeitzone Beginn: UTC (ohne Sommerzeit)');
    expect(zoneButton('ende')).toHaveAccessibleName('Zeitzone Ende: UTC (ohne Sommerzeit)');
  });

  it('says a series that cannot be loaded, refuses the save, and never falls back to the device clock', async () => {
    deviceInBerlin();
    onFile.fails = true;
    await open(occurrence('America/New_York'), 'this_and_future');
    const failure = 'Die Serie konnte nicht geladen werden. Versuche es noch einmal, oder bearbeite nur diesen Termin.';
    const field = await screen.findByDisplayValue(failure);
    expect(field.getAttribute('aria-readonly')).toBe('true');
    expect(announced).toContain(failure);
    // Still on the clock the occurrence carries, not the device's.
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    expect(screen.queryByLabelText(/^startzeit$/i)).toBeNull();
    // All-day, it is still said where the zone would stand.
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    expect(screen.getByDisplayValue(failure).getAttribute('aria-readonly')).toBe('true');

    save();
    expect((await screen.findByRole('alert')).textContent).toBe(failure);
    expect(calls('create_event')).toHaveLength(0);
    expect(calls('update_event')).toHaveLength(0);
  });

  it('takes a time typed on the series clock from the first occurrence, though the device reads it as before', async () => {
    deviceInBerlin();
    // A weekly series from 3 March 2026, its first occurrence moved three
    // weeks on to the time the machine read before. The machine's clock is
    // the device's old reading, which this must not go by; the series' zone
    // is one whose clock moved against it meanwhile (`zoneMovingAgainstMachine`).
    const from = '2026-03-03T15:00:00.000Z';
    const to = (() => {
      const when = new Date(from);
      when.setDate(when.getDate() + 21);
      return when.toISOString();
    })();
    const zone = zoneMovingAgainstMachine(from, to);
    const first = {
      ...NEW_YORK,
      id: 'ev-mar',
      start: from,
      end: new Date(Date.parse(from) + 3_600_000).toISOString(),
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: zone,
      end_tzid: zone,
    } as unknown as CalendarEvent;
    onFile.series = first;
    await open(
      { ...first, id: `ev-mar@${from}`, series_id: 'ev-mar', occurrence_start: from } as unknown as CalendarEvent,
      'this_and_future',
    );
    const typed = wallOf(to, zone);
    await screen.findByLabelText(/^startzeit \(/i);
    fireEvent.change(input(/^startdatum \(/i), { target: { value: typed?.date } });
    fireEvent.change(input(/^startzeit \(/i), { target: { value: typed?.time } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = (calls('update_event')[0][1] as { event: CalendarEvent }).event;
    expect(sent.start).toBe(to);
  });

  it('opens a series that no longer repeats without the failure, and the save says why', async () => {
    deviceInBerlin();
    onFile.series = { ...NEW_YORK, recurrence: null };
    await open(occurrence('America/New_York'), 'this_and_future');
    await waitFor(() => expect(calls('get_event_by_id')).not.toHaveLength(0));
    expect(screen.queryByDisplayValue(/konnte nicht geladen werden/)).toBeNull();
    save();
    await screen.findByText(/wiederholt sich nicht mehr/i);
    expect(calls('create_event')).toHaveLength(0);
  });
});

describe('EventDialog → the whole series opened from an occurrence stands on the series clock (2g-2c, 135a)', () => {
  /** An occurrence as the views expand it, carrying the series' rule. */
  const occurrence = (tzid: string | null) =>
    ({
      ...NEW_YORK,
      id: 'ev-ny@2026-07-06T13:00:00.000Z',
      series_id: 'ev-ny',
      occurrence_start: '2026-07-06T13:00:00.000Z',
      start: '2026-07-06T13:00:00.000Z',
      end: '2026-07-06T14:00:00.000Z',
      recurrence: { ...NEW_YORK.recurrence! },
      tzid,
      end_tzid: tzid,
    }) as unknown as CalendarEvent;
  const zoneButton = (edge: 'beginn' | 'ende') =>
    screen.getByRole('button', { name: new RegExp(`^zeitzone ${edge}: `, 'i') });
  const updated = () => (calls('update_event')[0][1] as { event: CalendarEvent }).event;

  it("loads the series when it opens, and stands on its clock with both pickers", async () => {
    deviceInBerlin();
    onFile.series = NEW_YORK;
    // The row says UTC; the series it belongs to says New York.
    await open(occurrence(null), 'series');
    await screen.findByLabelText(/^startzeit \(new york\)$/i);
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: New York/);
    expect(zoneButton('ende')).toHaveAccessibleName(/^Zeitzone Ende: New York/);
  });

  it('takes the loaded series on UTC over the zone the row still carries, and writes none untouched', async () => {
    deviceInBerlin();
    // Switched to UTC on another device; the cached row still says New York.
    onFile.series = {
      ...NEW_YORK,
      recurrence: { ...NEW_YORK.recurrence! },
      tzid: null,
      end_tzid: null,
    };
    await open(occurrence('America/New_York'), 'series');
    await screen.findByLabelText(/^startzeit \(utc\)$/i);
    expect(input(/^startzeit \(utc\)$/i).value).toBe('13:00');
    expect(zoneButton('beginn')).toHaveAccessibleName('Zeitzone Beginn: UTC (ohne Sommerzeit)');
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe(NEW_YORK.start);
    expect(updated().tzid ?? null).toBeNull();
    expect(updated().end_tzid ?? null).toBeNull();
  });

  it('says a series that cannot be loaded at the start, at once, and writes nothing', async () => {
    deviceInBerlin();
    onFile.fails = true;
    await open(occurrence('America/New_York'), 'series');
    const failure = 'Die Serie konnte nicht geladen werden. Versuche es noch einmal, oder bearbeite nur diesen Termin.';
    const field = await screen.findByDisplayValue(failure);
    expect(field.getAttribute('aria-readonly')).toBe('true');
    expect(announced).toContain(failure);
    // Still on the clock the occurrence carries, not the device's, and
    // nothing to choose.
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    expect(screen.queryByRole('button', { name: /^zeitzone (beginn|ende): /i })).toBeNull();

    save();
    expect((await screen.findByRole('alert')).textContent).toBe(failure);
    expect(calls('update_event')).toHaveLength(0);
    expect(calls('create_event')).toHaveLength(0);
  });

  it('says why where the series no longer repeats, at a pick and at the save', async () => {
    deviceInBerlin();
    onFile.series = { ...NEW_YORK, recurrence: null };
    await open(occurrence('America/New_York'), 'series');
    await waitFor(() => expect(calls('get_event_by_id')).not.toHaveLength(0));
    await act(async () => {});
    expect(screen.queryByDisplayValue(/konnte nicht geladen werden/)).toBeNull();
    fireEvent.click(zoneButton('beginn'));
    await act(async () => {});
    expect(screen.queryByRole('dialog', { name: /^zeitzone beginn$/i })).toBeNull();
    expect(announced.some((said) => /wiederholt sich nicht mehr/.test(said))).toBe(true);
    save();
    await screen.findByText(/wiederholt sich nicht mehr/i);
    expect(calls('update_event')).toHaveLength(0);
  });
});

describe('EventDialog → the scope chosen in the form stands on the series as it was at opening (2g-2d, 135a)', () => {
  /** An occurrence as the views expand it, carrying the series' rule. */
  const occurrence = (tzid: string | null) =>
    ({
      ...NEW_YORK,
      id: 'ev-ny@2026-07-06T13:00:00.000Z',
      series_id: 'ev-ny',
      occurrence_start: '2026-07-06T13:00:00.000Z',
      start: '2026-07-06T13:00:00.000Z',
      end: '2026-07-06T14:00:00.000Z',
      recurrence: { ...NEW_YORK.recurrence! },
      tzid,
      end_tzid: tzid,
    }) as unknown as CalendarEvent;
  const failure = 'Die Serie konnte nicht geladen werden. Versuche es noch einmal, oder bearbeite nur diesen Termin.';
  const zoneButtons = () => screen.queryAllByRole('button', { name: /^zeitzone (beginn|ende): /i });
  /** Chooses `name` under "Anwenden auf"; with `again`, once the series that could
   *  not be read was asked for again. */
  async function scope(name: RegExp, again = false) {
    const before = calls('get_event_by_id').length;
    fireEvent.click(screen.getByRole('radio', { name }));
    await act(async () => {});
    if (again) await waitFor(() => expect(calls('get_event_by_id').length).toBeGreaterThan(before));
    await act(async () => {});
  }

  it('stands on the occurrence, then on the series, its tail and back, and says nothing where no clock changes', async () => {
    deviceInBerlin();
    onFile.series = NEW_YORK;
    await open(occurrence('America/New_York'));
    // "Nur diesen Termin": the occurrence's own clock, its zone to read with
    // the reason (H13).
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    expect(input(/^zeitzone beginn$/i).value).toMatch(
      /Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone; ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“\.$/,
    );
    // Every scope stands on the series as it was when the editor opened.
    const reads = calls('get_event_by_id').length;
    expect(reads).toBeGreaterThan(0);
    await scope(/^diesen und alle folgenden$/i);
    // The tail picks its zones as a series of its own (K8).
    expect(zoneButtons()).toHaveLength(2);
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    await scope(/^ganze serie$/i);
    expect(zoneButtons()).toHaveLength(2);
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    await scope(/^nur diesen termin$/i);
    expect(zoneButtons()).toHaveLength(0);
    expect(announced).toEqual([]);
    expect(calls('get_event_by_id')).toHaveLength(reads);
  });

  it('says a series that cannot be loaded at each switch to it, refuses the save, and lets go for one occurrence', async () => {
    deviceInBerlin();
    onFile.fails = true;
    await open(occurrence('America/New_York'));
    await scope(/^ganze serie$/i, true);
    expect(await screen.findByDisplayValue(failure)).toBeTruthy();
    expect(announced.filter((said) => said === failure)).toHaveLength(1);
    save();
    expect((await screen.findByRole('alert')).textContent).toBe(failure);
    expect(calls('update_event')).toHaveLength(0);
    // Chosen again: loaded again, and said again where it fails again.
    await scope(/^diesen und alle folgenden$/i, true);
    await waitFor(() => expect(announced.filter((said) => said === failure)).toHaveLength(2));
    await scope(/^nur diesen termin$/i);
    expect(screen.queryByDisplayValue(failure)).toBeNull();
  });

  it('puts the fields of a series without a zone on UTC for the whole series, and says so', async () => {
    deviceInBerlin();
    onFile.series = { ...NEW_YORK, recurrence: { ...NEW_YORK.recurrence! }, tzid: null, end_tzid: null };
    await open(occurrence(null));
    // One occurrence without a zone of its own: this device's clock, which
    // in a test is the machine's.
    const local = new Date('2026-07-06T13:00:00.000Z');
    const pad = (n: number) => String(n).padStart(2, '0');
    expect(input(/^startzeit$/i).value).toBe(`${pad(local.getHours())}:${pad(local.getMinutes())}`);
    await scope(/^ganze serie$/i);
    expect(input(/^startzeit \(utc\)$/i).value).toBe('13:00');
    expect(announced).toEqual([
      'Zeitzone Beginn und Ende: UTC. Die Zeiten stehen jetzt auf dieser Uhr: Montag, 6. Juli, 13:00 bis 14:00.',
    ]);
  });
});
