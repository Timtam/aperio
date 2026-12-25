import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { DEFAULT_RECURRENCE_CAPABILITIES } from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';
import { splitAsked, splitDone } from '../testing/seriesSplit';

/**
 * Each edge's zone in the desktop editor (DESIGN-event-time-zone.md, Stufe 2:
 * E1, E2, E4, E9, E10, H2 to H10; T4, T10).
 *
 * A button after the start time and one after the end time name the zone in
 * effect there and open the picker; a pick at the start takes the end along
 * until the end is chosen by itself. What a form shows and saves is the
 * core's answer: a new event on the device's zone, a stored one on its own
 * zones as read, a calendar's limits refused at the save. A switch of the
 * repeat goes through (H8); the save settles a series' clock change it left
 * with the weekday question (H9), or asks to save without the new zone where
 * the start changed first (H10).
 *
 * The device is Berlin here, whatever clock the machine runs on.
 */

const { invokeMock, onFile, announced, announce } = vi.hoisted(() => {
  const announced: string[] = [];
  const announce = (message: string) => {
    announced.push(message);
  };
  /** The series `get_event_by_id` finds. */
  const onFile: { series: unknown } = { series: null };
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'get_event_by_id') {
      return Promise.resolve(onFile.series);
    }
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: unknown }).event);
    }
    if (command === 'create_event') {
      const request = (payload as { request: Record<string, unknown> }).request;
      return Promise.resolve({ ...request, id: 'created-1' });
    }
    if (command === 'split_series') {
      return Promise.resolve(splitDone(payload, 'created-1'));
    }
    if (command === 'detach_occurrence') {
      const { event } = (payload as { detach: { event: Record<string, unknown> } }).detach;
      return Promise.resolve({ ...event, id: 'created-1' });
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    if (command === 'get_whole_series') {
      return Promise.resolve({ series: (payload as { event: unknown }).event, rows: [] });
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

const CALENDAR = {
  id: 'cal-work',
  name: 'Arbeit',
  read_only: false,
  account_id: 'acc-caldav',
  recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
} as unknown as Calendar;
/** A second calendar, which keeps New York's zone only. */
const NEW_YORK_ONLY = {
  id: 'cal-ny',
  name: 'New York',
  read_only: false,
  account_id: 'acc-caldav',
  recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
  time_zones: ['America/New_York'],
} as unknown as Calendar;
/** A calendar Aperio cannot write to: its appointments open to be read. */
const FEED = {
  id: 'cal-feed',
  name: 'Abo',
  read_only: true,
  account_id: 'acc-ical',
  recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
} as unknown as Calendar;
const CALENDARS: Calendar[] = [CALENDAR, NEW_YORK_ONLY, FEED];

/** What a calendar says of the zones it keeps (T8), for one test. */
function calendarKeeps(facts: {
  time_zones?: 'all' | 'none' | string[];
  end_zone?: boolean;
  clears_zone?: boolean;
  occurrence_zone?: boolean;
  stores_occurrence_exceptions?: boolean;
}) {
  Object.assign(CALENDAR, facts);
}

/** A stored single on Monday 23 November 2026, 09:00 to 10:00 in Berlin. */
const SINGLE: CalendarEvent = {
  id: 'ev-single',
  calendar_id: 'cal-work',
  title: 'Flug',
  description: null,
  location: null,
  start: '2026-11-23T08:00:00.000Z',
  end: '2026-11-23T09:00:00.000Z',
  all_day: false,
  recurrence: null,
  tzid: null,
  end_tzid: null,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;

/** Sunday 22 November 2026, 23:30 UTC: Monday 00:30 in Berlin. */
const SUNDAY_LATE = '2026-11-22T23:30:00.000Z';

/** A series without a zone, Sundays and Wednesdays at 23:30 UTC: on Berlin's
 *  clock its start falls on Monday. */
const UTC_SERIES: CalendarEvent = {
  ...SINGLE,
  id: 'ev-utc',
  title: 'Abendrunde',
  start: SUNDAY_LATE,
  end: '2026-11-23T00:30:00.000Z',
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', exceptions: [] },
} as unknown as CalendarEvent;

const STORE = {
  calendars: CALENDARS,
  colorLabels: [] as object[],
  selectedCalendarIds: new Set(['cal-work', 'cal-ny']),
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
  STORE.colorLabels = [];
  announced.length = 0;
  for (const key of [
    'time_zones',
    'end_zone',
    'clears_zone',
    'occurrence_zone',
    'stores_occurrence_exceptions',
  ]) {
    delete (CALENDAR as unknown as Record<string, unknown>)[key];
  }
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
interface Sent {
  start: string;
  end: string;
  recurrence?: { rrule: string; exceptions: string[] } | null;
  tzid?: string | null;
  end_tzid?: string | null;
}
const updated = () => (calls('update_event')[0][1] as { event: Sent }).event;
const created = () => (calls('create_event')[0][1] as { request: Sent }).request;
/** The event of its own an occurrence became. */
const detached = () =>
  (calls('detach_occurrence')[0][1] as { detach: { event: Sent & { calendar_id: string } } })
    .detach.event;

async function open(event: CalendarEvent | null) {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} />
    </StrictMode>,
  );
  await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
}

/** An appointment opened to be read: its calendar is a field to read. A
 *  series opens on the whole series, an occurrence the provider changed on
 *  itself (`DialogState`). */
async function openToRead(event: CalendarEvent, scope: 'series' | 'occurrence' = 'series') {
  const { EventDialog } = await import('./EventDialog');
  render(
    <StrictMode>
      <EventDialog isOpen onClose={() => {}} event={event} initialScope={scope} />
    </StrictMode>,
  );
  await screen.findByRole('textbox', { name: /^kalender$/i }, { timeout: 8000 });
}

const input = (label: RegExp) => screen.getByLabelText(label) as HTMLInputElement;
const zoneButton = (edge: 'beginn' | 'ende') =>
  screen.getByRole('button', { name: new RegExp(`^zeitzone ${edge}: `, 'i') });
const queryZoneButton = (edge: 'beginn' | 'ende') =>
  screen.queryByRole('button', { name: new RegExp(`^zeitzone ${edge}: `, 'i') });
const repeatSelect = () =>
  screen.getByRole('combobox', { name: /^wiederholung$/i }) as HTMLSelectElement;
/** Save, with the focus on it first, as a key or a click would: a dialog
 *  that opens gives it back there. */
const save = (name = /^speichern$/i) => {
  const button = screen.getByRole('button', { name });
  button.focus();
  fireEvent.click(button);
};
const settle = () => act(async () => {});
const NO_OWN_ZONE = 'Keine eigene Zeitzone (Uhr dieses Geräts)';

/** Opens the picker at `edge` and picks the first row whose text starts with
 *  `row`, after searching for `query` (none: the rows above the list). */
async function pick(edge: 'beginn' | 'ende', row: string, query = '') {
  // As a key or a click would, the button has the focus first: the picker
  // gives it back there when it closes.
  zoneButton(edge).focus();
  fireEvent.click(zoneButton(edge));
  const picker = await screen.findByRole('dialog', { name: new RegExp(`^zeitzone ${edge}$`, 'i') });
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
  await settle();
}

/** Whether `a` comes before `b` in the document, as the tab order reads it. */
const before = (a: Element, b: Element) =>
  (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;

/** The start's and the end's fields and zone buttons stand in this order. */
function expectEdgeOrder() {
  const order = [
    input(/^startdatum/i),
    input(/^startzeit/i),
    zoneButton('beginn'),
    input(/^enddatum/i),
    input(/^endzeit/i),
    zoneButton('ende'),
  ];
  for (let i = 1; i < order.length; i++) expect(before(order[i - 1], order[i])).toBe(true);
}

describe('EventDialog → a zone button after each time (E2)', () => {
  it('stands after the start time and after the end time, for a single and a series', async () => {
    deviceInBerlin();
    await open(SINGLE);
    expectEdgeOrder();
    // The repeat block comes after both, and toggling it moves nothing.
    expect(before(zoneButton('ende'), repeatSelect())).toBe(true);
    fireEvent.change(repeatSelect(), { target: { value: 'WEEKLY' } });
    expectEdgeOrder();
    fireEvent.change(repeatSelect(), { target: { value: 'NONE' } });
    expectEdgeOrder();
  });

  it('is not there while the event is all-day', async () => {
    deviceInBerlin();
    await open(SINGLE);
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    expect(queryZoneButton('beginn')).toBeNull();
    expect(queryZoneButton('ende')).toBeNull();
  });
});

describe('EventDialog → a new single (E1, E9, T10)', () => {
  async function openNew() {
    deviceInBerlin();
    await open(null);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Flug' },
    });
  }

  it("is created on the device's zone at both edges", async () => {
    await openNew();
    save(/^anlegen$/i);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(created().tzid).toBe('Europe/Berlin');
    expect(created().end_tzid).toBe('Europe/Berlin');
  });

  it("is created without a zone, and without a question, where the calendar cannot store the device's", async () => {
    calendarKeeps({ time_zones: ['America/New_York'] });
    await openNew();
    save(/^anlegen$/i);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull();
    expect(created().tzid ?? null).toBeNull();
    expect(created().end_tzid ?? null).toBeNull();
  });

  it('takes the end along with a pick at the start, says it once, and is created on it', async () => {
    await openNew();
    await pick('beginn', 'New York', 'New York');
    await waitFor(() => expect(document.activeElement).toBe(zoneButton('beginn')));
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(
      /^Zeitzone Beginn: New York\. Zeitzone Ende ebenfalls New York\. Die Uhrzeiten bleiben wie getippt /,
    );
    expect(input(/^endzeit \(new york\)$/i)).toBeTruthy();
    save(/^anlegen$/i);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(created().tzid).toBe('America/New_York');
    expect(created().end_tzid).toBe('America/New_York');
  });

  it('keeps an end chosen by itself when the start is picked again', async () => {
    await openNew();
    await pick('beginn', 'New York', 'New York');
    await pick('ende', 'London', 'London');
    await waitFor(() => expect(document.activeElement).toBe(zoneButton('ende')));
    expect(announced[1]).toMatch(/^Zeitzone Ende: London\. /);
    expect(announced[1]).not.toMatch(/ebenfalls/);
    await pick('beginn', 'Tokyo', 'Tokyo');
    expect(input(/^startzeit \(tokyo\)$/i)).toBeTruthy();
    expect(input(/^endzeit \(london\)$/i)).toBeTruthy();
    save(/^anlegen$/i);
    await waitFor(() => expect(calls('create_event')).toHaveLength(1));
    expect(created().tzid).toBe('Asia/Tokyo');
    expect(created().end_tzid).toBe('Europe/London');
  });

  it('says why an end of its own is refused where the calendar keeps none, and refuses the save (T4)', async () => {
    calendarKeeps({ end_zone: false });
    await openNew();
    // The end alone: a pick at the start, then one at the end (E9); the
    // typed times keep the end after the start.
    await pick('beginn', 'London', 'London');
    await pick('ende', 'New York', 'New York');
    const sentence = 'Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle für Beginn und Ende dieselbe Zeitzone oder einen anderen Kalender.';
    expect(screen.getByDisplayValue(sentence)).toBeTruthy();
    save(/^anlegen$/i);
    expect((await screen.findByRole('alert')).textContent).toBe(sentence);
    expect(calls('create_event')).toHaveLength(0);
  });
});

describe('EventDialog → a stored single', () => {
  it('stays without a zone when it had none (no E1 stamp)', async () => {
    deviceInBerlin();
    await open(SINGLE);
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Flug neu' },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().tzid ?? null).toBeNull();
    expect(updated().end_tzid ?? null).toBeNull();
  });

  it('shows a flight from Berlin to New York on both clocks and saves it untouched as read (3a)', async () => {
    deviceInBerlin();
    await open({
      ...SINGLE,
      end: '2026-11-23T17:00:00.000Z',
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    expect(input(/^startzeit$/i).value).toBe('09:00');
    expect(input(/^endzeit \(new york\)$/i).value).toBe('12:00');
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
    expect(zoneButton('ende')).toHaveAccessibleName(/^Zeitzone Ende: New York/);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe('2026-11-23T08:00:00.000Z');
    expect(updated().end).toBe('2026-11-23T17:00:00.000Z');
    expect(updated().tzid).toBe('Europe/Berlin');
    expect(updated().end_tzid).toBe('America/New_York');
  });

  it("goes without a zone at the row that has none, its fields on the device's clock (E10)", async () => {
    deviceInBerlin();
    await open({
      ...SINGLE,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    expect(input(/^startzeit \(new york\)$/i).value).toBe('03:00');
    await pick('beginn', NO_OWN_ZONE);
    expect(input(/^startzeit$/i).value).toBe(
      new Intl.DateTimeFormat('de', { hour: '2-digit', minute: '2-digit' }).format(
        new Date(SINGLE.start),
      ),
    );
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe(SINGLE.start);
    expect(updated().tzid ?? null).toBeNull();
    expect(updated().end_tzid ?? null).toBeNull();
  });

  it('marks the row without a zone, and does not let it be chosen, where the calendar cannot take a zone away (H3)', async () => {
    deviceInBerlin();
    calendarKeeps({ clears_zone: false });
    await open({
      ...SINGLE,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    zoneButton('beginn').focus();
    fireEvent.click(zoneButton('beginn'));
    const picker = await screen.findByRole('dialog', { name: /^zeitzone beginn$/i });
    const marked = `${NO_OWN_ZONE} (dieser Kalender kann einem Termin seine Zeitzone nicht nehmen)`;
    const row = within(picker)
      .getAllByRole('option')
      .find((option) => option.textContent === marked);
    expect(row).toHaveAttribute('aria-disabled', 'true');
    await act(async () => {
      fireEvent.mouseDown(row!);
    });
    expect(within(picker).getByRole('combobox', { name: /^zeitzone suchen$/i })).toBeTruthy();
    expect(input(/^startzeit \(new york\)$/i).value).toBe('03:00');
  });

  it('says a time its clock skips under the start time, and refuses the save (H5)', async () => {
    deviceInBerlin();
    await open({
      ...SINGLE,
      start: '2026-03-08T14:00:00.000Z',
      end: '2026-03-08T15:00:00.000Z',
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    fireEvent.change(input(/^startzeit \(new york\)$/i), { target: { value: '02:30' } });
    const message =
      '02:30 gibt es am 8. März 2026 in New York nicht: Die Uhren werden vorgestellt. Wähle eine andere Uhrzeit.';
    const shown = screen.getByText(message);
    expect(input(/^startzeit \(new york\)$/i).getAttribute('aria-describedby')).toBe(shown.id);
    save();
    expect((await screen.findByRole('alert')).textContent).toBe(message);
    expect(calls('update_event')).toHaveLength(0);
  });

  it('shows the zones of a row that keeps them only to read, with no button, and saves them as read (H4)', async () => {
    deviceInBerlin();
    await open({
      ...SINGLE,
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
      zones_read_only: true,
    } as unknown as CalendarEvent);
    expect(queryZoneButton('beginn')).toBeNull();
    expect(queryZoneButton('ende')).toBeNull();
    for (const name of [/^zeitzone beginn$/i, /^zeitzone ende$/i]) {
      const line = screen.getByRole('textbox', { name }) as HTMLTextAreaElement;
      expect(line.getAttribute('aria-readonly')).toBe('true');
      expect(line.value).toMatch(/^New York/);
    }
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().tzid).toBe('America/New_York');
    expect(updated().end_tzid).toBe('America/New_York');
  });
});

describe("EventDialog → a single without a zone that repeats where the calendar cannot store the device's (H2, 22a)", () => {
  it('goes on UTC, says so once the repeat is left, and asks at the save', async () => {
    deviceInBerlin();
    calendarKeeps({ time_zones: ['America/New_York'] });
    await open(SINGLE);
    const select = repeatSelect();
    select.focus();
    fireEvent.change(select, { target: { value: 'WEEKLY' } });
    expect(input(/^startzeit \(utc\)$/i).value).toBe('08:00');
    expect(announced).toEqual([]);
    repeatSelect().blur();
    expect(announced).toEqual([
      'Zeitzone Beginn: UTC. Die Zeiten stehen jetzt auf dieser Uhr: Montag, 23. November, 08:00 bis 09:00.',
    ]);
    save();
    const question = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(question.textContent).toMatch(/Die Serie steht dann auf UTC/);
    fireEvent.click(within(question).getByRole('button', { name: 'Trotzdem speichern' }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe(SINGLE.start);
    expect(updated().tzid ?? null).toBeNull();
    expect(updated().recurrence?.rrule).toMatch(/^FREQ=WEEKLY/);
  });
});

describe('EventDialog → a form only shown stands on the event\'s clocks (H1)', () => {
  it('names the clock in each label, each zone to read after its time, and the times on this device', async () => {
    deviceInBerlin();
    await openToRead({
      ...SINGLE,
      calendar_id: 'cal-feed',
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    // 08:00Z is 03:00 in New York in November.
    expect(input(/^startzeit \(new york\)$/i).value).toBe('03:00');
    expect(input(/^endzeit \(new york\)$/i).value).toBe('04:00');
    const start = screen.getByRole('textbox', { name: /^zeitzone beginn$/i }) as HTMLTextAreaElement;
    const end = screen.getByRole('textbox', { name: /^zeitzone ende$/i }) as HTMLTextAreaElement;
    // A form only shown gives no reason and no way out: nothing changes there.
    expect(start.value).toBe('New York, Amerika, UTC−05:00');
    expect(end.value).toBe(start.value);
    expect(queryZoneButton('beginn')).toBeNull();
    const device = screen.getByRole('textbox', { name: /^auf diesem gerät \(berlin\)$/i }) as HTMLTextAreaElement;
    expect(device.value).toBe('Montag, 23. November, 09:00 bis 10:00');
    // In the order the fields are read: the times on this device after the
    // end's zone.
    expect(before(input(/^startzeit/i), start)).toBe(true);
    expect(before(start, input(/^enddatum/i))).toBe(true);
    expect(before(input(/^endzeit/i), end)).toBe(true);
    expect(before(end, device)).toBe(true);
  });

  it('reads an occurrence the provider changed on its own zone, not on the device\'s clock (H1, H6)', async () => {
    deviceInBerlin();
    // A locked or read-only override opens on itself, as "Nur diesen Termin".
    await openToRead(
      {
        ...SINGLE,
        id: 'ev-feed::rid::2026-11-25T08:00:00Z',
        calendar_id: 'cal-feed',
        start: '2026-11-25T14:00:00.000Z',
        end: '2026-11-25T15:00:00.000Z',
        tzid: 'America/New_York',
        end_tzid: 'America/New_York',
      } as unknown as CalendarEvent,
      'occurrence',
    );
    // 14:00Z is 09:00 in New York in November.
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    expect((screen.getByRole('textbox', { name: /^zeitzone beginn$/i }) as HTMLTextAreaElement).value).toBe(
      'New York, Amerika, UTC−05:00',
    );
    expect(queryZoneButton('beginn')).toBeNull();
    expect(
      (screen.getByRole('textbox', { name: /^auf diesem gerät \(berlin\)$/i }) as HTMLTextAreaElement).value,
    ).toBe('Mittwoch, 25. November, 15:00 bis 16:00');
  });

  it('reads a series without a zone on UTC, as when it is edited (T2)', async () => {
    deviceInBerlin();
    await openToRead({ ...UTC_SERIES, calendar_id: 'cal-feed' } as unknown as CalendarEvent);
    expect(input(/^startzeit \(utc\)$/i).value).toBe('23:30');
    expect((screen.getByRole('textbox', { name: /^zeitzone beginn$/i }) as HTMLTextAreaElement).value).toMatch(
      /^UTC/,
    );
    expect(
      (screen.getByRole('textbox', { name: /^auf diesem gerät \(berlin\)$/i }) as HTMLTextAreaElement).value,
    ).toMatch(/^Montag, 23\. November, 00:30 bis 01:30/);
  });

  it('shows no zone of an all-day appointment', async () => {
    deviceInBerlin();
    await openToRead({
      ...SINGLE,
      calendar_id: 'cal-feed',
      all_day: true,
      start: '2026-11-23T00:00:00.000Z',
      end: '2026-11-24T00:00:00.000Z',
    } as unknown as CalendarEvent);
    expect(screen.queryByRole('textbox', { name: /^zeitzone beginn$/i })).toBeNull();
    expect(screen.queryByLabelText(/^startzeit/i)).toBeNull();
  });
});

describe('EventDialog → "Nur dieser Termin" on the occurrence\'s own row (E11, H6, H13, T9)', () => {
  /** Wednesday 25 November 2026, 09:00 to 10:00 in New York: one occurrence
   *  of a weekly series on New York's clock, as the view expands it. */
  const OCCURRENCE = {
    ...SINGLE,
    id: 'ev-ny@2026-11-25T14:00:00.000Z',
    series_id: 'ev-ny',
    occurrence_start: '2026-11-25T14:00:00.000Z',
    title: 'Abstimmung',
    start: '2026-11-25T14:00:00.000Z',
    end: '2026-11-25T15:00:00.000Z',
    // Through Wednesday 30 December in New York.
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=WE;UNTIL=20261231T045959Z', exceptions: [] },
    tzid: 'America/New_York',
    end_tzid: 'America/New_York',
  } as unknown as CalendarEvent;

  async function openOccurrence(event: CalendarEvent = OCCURRENCE) {
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={event} initialScope="occurrence" />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
  }

  it("has both pickers where the calendar keeps an occurrence's zone, and writes the one picked in place (E11)", async () => {
    deviceInBerlin();
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: true });
    await openOccurrence();
    // On the occurrence's own clock, not the device's (T9).
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: New York/);
    expect(zoneButton('ende')).toHaveAccessibleName(/^Zeitzone Ende: New York/);
    await pick('beginn', 'London', 'London');
    // The instant stays; the end goes along (E9).
    expect(input(/^startzeit \(london\)$/i).value).toBe('14:00');
    expect(zoneButton('ende')).toHaveAccessibleName(/^Zeitzone Ende: London/);
    // The series' rule, which this save keeps, is a line to read on the
    // series' clock (H14).
    expect(screen.queryByLabelText(/^ende-datum/i)).toBeNull();
    expect(input(/^wiederholung$/i).value).toBe(
      'jeden Mittwoch, letzter Termin am 30. Dezember 2026. ' +
        'Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.',
    );
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = calls('update_event')[0][1] as { event: Sent & { id: string } };
    expect(sent.event.id).toBe('ev-ny::rid::2026-11-25T14:00:00Z');
    expect(sent.event.start).toBe('2026-11-25T14:00:00.000Z');
    expect(sent.event.recurrence ?? null).toBeNull();
    expect(sent.event.tzid).toBe('Europe/London');
    expect(sent.event.end_tzid).toBe('Europe/London');
    // Made from the row as it was opened, which its provider knows as the series'.
    expect(calls('update_event')[0][1]).toMatchObject({
      before: { id: 'ev-ny', start: '2026-11-25T14:00:00.000Z', tzid: 'America/New_York' },
    });
  });

  it('carves it out with the zone picked where the calendar holds no changed occurrence (E6)', async () => {
    deviceInBerlin();
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: false });
    await openOccurrence();
    await pick('beginn', 'London', 'London');
    save();
    await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
    expect(detached().start).toBe('2026-11-25T14:00:00.000Z');
    expect(detached().tzid).toBe('Europe/London');
    expect(detached().end_tzid).toBe('Europe/London');
  });

  it.each([true, false])('keeps a colour no label here has, in place: %s', async (inPlace) => {
    const colour = { color_label: null, color_hex: '#123456' };
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: inPlace });
    await openOccurrence({ ...OCCURRENCE, ...colour } as CalendarEvent);
    save();
    const command = inPlace ? 'update_event' : 'detach_occurrence';
    await waitFor(() => expect(calls(command)).toHaveLength(1));
    expect(inPlace ? updated() : detached()).toMatchObject(colour);
  });

  it("takes an occurrence's colour away in place once \"none\" is chosen", async () => {
    STORE.colorLabels = [{ id: 'blue', name: 'Blau', hex: '#0000ff' }];
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: true });
    const colour = { color_label: 'blue', color_hex: '#0000ff' };
    await openOccurrence({ ...OCCURRENCE, ...colour } as CalendarEvent);
    fireEvent.change(screen.getByLabelText(/^(farbe|farb-label|colou?r)/i, { selector: 'select' }), {
      target: { value: '' },
    });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated()).toMatchObject({ color_label: null, color_hex: null });
  });

  it("opens a changed occurrence on its own zone, not the series', and writes a pick through its own id", async () => {
    deviceInBerlin();
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: true });
    // Moved to Tokyo's evening once: the provider's own row for that slot.
    await openOccurrence({
      ...SINGLE,
      id: 'ev-ny::rid::2026-11-25T14:00:00Z',
      title: 'Abstimmung',
      start: '2026-11-25T11:00:00.000Z',
      end: '2026-11-25T12:00:00.000Z',
      tzid: 'Asia/Tokyo',
      end_tzid: 'Asia/Tokyo',
    } as unknown as CalendarEvent);
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: (Tokio|Tokyo)/);
    expect(input(/^startzeit \((tokio|tokyo)\)$/i).value).toBe('20:00');
    await pick('beginn', 'London', 'London');
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    const sent = calls('update_event')[0][1] as { event: Sent & { id: string } };
    expect(sent.event.id).toBe('ev-ny::rid::2026-11-25T14:00:00Z');
    expect(sent.event.start).toBe('2026-11-25T11:00:00.000Z');
    expect(sent.event.tzid).toBe('Europe/London');
    expect(sent.event.end_tzid).toBe('Europe/London');
  });

  it('carves it out into another calendar with pickers, and refuses a zone that calendar cannot store', async () => {
    deviceInBerlin();
    await openOccurrence({
      ...OCCURRENCE,
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    } as unknown as CalendarEvent);
    expect(queryZoneButton('beginn')).toBeNull();
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-ny' },
    });
    await settle();
    // A single there: its zones can be chosen (H6 asks only the calendar it
    // stays in).
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
    save();
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Dieser Kalender kann die Zeitzone Berlin nicht speichern. Wähle eine andere Zeitzone oder einen anderen Kalender.',
    );
    expect(calls('detach_occurrence')).toHaveLength(0);
    await pick('beginn', 'New York', 'New York');
    save();
    await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
    expect(detached().calendar_id).toBe('cal-ny');
    expect(detached().start).toBe('2026-11-25T14:00:00.000Z');
    expect(detached().tzid).toBe('America/New_York');
    expect(detached().end_tzid).toBe('America/New_York');
  });

  it("shows the series' zone to read with the reason and the way out where the calendar keeps none of an occurrence (H6, H13)", async () => {
    deviceInBerlin();
    await openOccurrence();
    expect(queryZoneButton('beginn')).toBeNull();
    expect(queryZoneButton('ende')).toBeNull();
    expect(input(/^startzeit \(new york\)$/i).value).toBe('09:00');
    const reason =
      'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone; ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.';
    for (const name of [/^zeitzone beginn$/i, /^zeitzone ende$/i]) {
      const line = screen.getByRole('textbox', { name }) as HTMLTextAreaElement;
      expect(line.value).toBe(`New York, Amerika, UTC−05:00. ${reason}`);
    }
    // Carved out where the calendar holds no changed occurrence: the single
    // that takes its place keeps the zones it stood on (E6, T9).
    fireEvent.change(screen.getByRole('combobox', { name: /^titel$/i }), {
      target: { value: 'Abstimmung, verlegt' },
    });
    save();
    await waitFor(() => expect(calls('detach_occurrence')).toHaveLength(1));
    expect(detached().start).toBe('2026-11-25T14:00:00.000Z');
    expect(detached().recurrence ?? null).toBeNull();
    expect(detached().tzid).toBe('America/New_York');
    expect(detached().end_tzid).toBe('America/New_York');
  });

  it("takes this device's zone where an occurrence opened all-day is given times (E1)", async () => {
    deviceInBerlin();
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: true });
    await openOccurrence({
      ...OCCURRENCE,
      all_day: true,
      start: '2026-11-25T00:00:00.000Z',
      end: '2026-11-26T00:00:00.000Z',
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent);
    expect(queryZoneButton('beginn')).toBeNull();
    const line = input(/^wiederholung$/i).value;
    expect(line).toMatch(/^jeden Mittwoch, letzter Termin am 30\. Dezember 2026\. /);
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: Berlin/);
    // The line names the series' rule as the row opened it, whatever kind
    // the form takes (H14). This rule's words read the same on either kind;
    // the next test's do not.
    expect(input(/^wiederholung$/i).value).toBe(line);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().tzid).toBe('Europe/Berlin');
    expect(updated().end_tzid).toBe('Europe/Berlin');
  });

  it("keeps the line on the series' days where an occurrence opened all-day is given times (H14, 48a)", async () => {
    deviceInBerlin();
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: true });
    // Every month as days from 2 December, stored at this device's midnight
    // as all-day days are (48a). Read as times on UTC, the day would be the
    // 1st: a line that followed the form's kind would say so once
    // "Ganztägig" is off.
    await openOccurrence({
      ...OCCURRENCE,
      id: 'ev-ny@2026-12-01T23:00:00.000Z',
      occurrence_start: '2026-12-01T23:00:00.000Z',
      all_day: true,
      start: '2026-12-01T23:00:00.000Z',
      end: '2026-12-02T23:00:00.000Z',
      recurrence: { rrule: 'FREQ=MONTHLY', exceptions: [] },
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent);
    const line = 'jeden Monat am 2. Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.';
    expect(input(/^wiederholung$/i).value).toBe(line);
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    expect(screen.getByRole('checkbox', { name: /^ganztägig$/i })).not.toBeChecked();
    expect(input(/^wiederholung$/i).value).toBe(line);
  });

  it('takes a pick of one occurrence to its tail and back, where the scope is chosen in the form (2g-2d, H11, K8)', async () => {
    deviceInBerlin();
    calendarKeeps({ occurrence_zone: true, stores_occurrence_exceptions: true });
    onFile.series = {
      ...OCCURRENCE,
      id: 'ev-ny',
      series_id: undefined,
      occurrence_start: undefined,
      start: '2026-11-04T14:00:00.000Z',
      end: '2026-11-04T15:00:00.000Z',
    };
    // From a reminder: no scope asked first, "Nur diesen Termin" chosen.
    const { EventDialog } = await import('./EventDialog');
    render(
      <StrictMode>
        <EventDialog isOpen onClose={() => {}} event={OCCURRENCE} />
      </StrictMode>,
    );
    await screen.findByRole('combobox', { name: /kalender/i }, { timeout: 8000 });
    await pick('beginn', 'London', 'London');
    announced.length = 0;
    // The tail has pickers as a series of its own (K8): the pick applies
    // there too, and no clock changes, so nothing is said.
    fireEvent.click(screen.getByRole('radio', { name: /^diesen und alle folgenden$/i }));
    await waitFor(() => expect(calls('get_event_by_id')).not.toHaveLength(0));
    await act(async () => {});
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: London/);
    expect(input(/^startzeit \(london\)$/i).value).toBe('14:00');
    expect(announced).toEqual([]);
    fireEvent.click(screen.getByRole('radio', { name: /^nur diesen termin$/i }));
    await act(async () => {});
    expect(zoneButton('beginn')).toHaveAccessibleName(/^Zeitzone Beginn: London/);
    expect(input(/^startzeit \(london\)$/i).value).toBe('14:00');
    fireEvent.click(screen.getByRole('radio', { name: /^diesen und alle folgenden$/i }));
    await act(async () => {});
    // Wednesdays on both clocks: the save asks nothing, and the tail is a
    // new series on London from the opened Wednesday; the head keeps New
    // York and ends before it.
    save();
    await waitFor(() => expect(calls('split_series')).toHaveLength(1));
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    const { opened, head_rule, tail } = splitAsked(calls('split_series')[0][1]);
    expect(tail.start).toBe('2026-11-25T14:00:00.000Z');
    expect(tail.tzid).toBe('Europe/London');
    expect(tail.end_tzid).toBe('Europe/London');
    expect(tail.recurrence?.rrule).toMatch(/^FREQ=WEEKLY;BYDAY=WE;UNTIL=/);
    expect(opened.tzid).toBe('America/New_York');
    expect(head_rule).toMatch(/UNTIL=202611/);
  });
});

describe('EventDialog → an end pick on a series asks too (E9, 138a)', () => {
  it('takes the start along, asks the weekday question, and gives the focus back to the end button', async () => {
    deviceInBerlin();
    await open(UTC_SERIES);
    await pick('ende', 'Berlin', 'Berlin');
    const dialog = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
    fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
    await settle();
    await waitFor(() => expect(document.activeElement).toBe(zoneButton('ende')));
    expect(announced).toHaveLength(1);
    expect(announced[0]).toMatch(/^Zeitzone Ende: Berlin\. Zeitzone Beginn ebenfalls Berlin\. /);
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().tzid).toBe('Europe/Berlin');
    expect(updated().recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO,TH');
  });
});

describe('EventDialog → a whole series rewritten from its start keeps an end chosen by itself (E7, E9)', () => {
  it('writes the end zone picked here, not the one it stored', async () => {
    deviceInBerlin();
    // Mondays at 09:00 in New York.
    await open({
      ...UTC_SERIES,
      start: '2026-11-23T14:00:00.000Z',
      end: '2026-11-23T15:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    } as unknown as CalendarEvent);
    // The end alone on London: a pick there takes the start along, a pick
    // at the start then leaves it (E9). Mondays on every one of these
    // clocks: nothing is asked.
    await pick('ende', 'London', 'London');
    await pick('beginn', 'New York', 'New York');
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(input(/^endzeit \(london\)$/i).value).toBe('15:00');
    // A new time rewrites the series from its start (198).
    fireEvent.change(input(/^startzeit \(new york\)$/i), { target: { value: '10:00' } });
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe('2026-11-23T15:00:00.000Z');
    expect(updated().tzid).toBe('America/New_York');
    expect(updated().end_tzid).toBe('Europe/London');
  });
});

describe("EventDialog → the save settles a series' clock change a switch left (H8, H9, H10)", () => {
  /** The UTC series, made a single, its start picked on Berlin, repeating
   *  again on Sundays and Wednesdays: the switch goes through, the rule
   *  still on UTC. */
  async function pickedWhileSingle(changeStart?: string) {
    deviceInBerlin();
    await open(UTC_SERIES);
    fireEvent.change(repeatSelect(), { target: { value: 'NONE' } });
    await pick('beginn', 'Berlin', 'Berlin');
    // A single asks nothing.
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    if (changeStart !== undefined) {
      fireEvent.change(input(/^startzeit$/i), { target: { value: changeStart } });
    }
    fireEvent.change(repeatSelect(), { target: { value: 'WEEKLY' } });
    for (const day of ['So', 'Mi']) {
      fireEvent.click(screen.getByRole('checkbox', { name: day }));
    }
    announced.length = 0;
  }

  /** The weekday question as the save asks it, with "Abbrechen" first. */
  async function savedQuestion() {
    save();
    const dialog = await screen.findByRole('dialog', { name: 'Welcher Wochentag soll gelten?' });
    const cancel = within(dialog).getByRole('button', { name: 'Abbrechen' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    return dialog;
  }

  it('asks at the save, "Abbrechen" first, and writes nothing on Abbrechen or Escape', async () => {
    await pickedWhileSingle();
    // The switch went through: the start on Berlin, nothing asked.
    expect(input(/^startzeit$/i).value).toBe('00:30');
    let dialog = await savedQuestion();
    const buttons = within(dialog)
      .getAllByRole('button')
      .filter((button) => !button.classList.contains('modal__close'))
      .map((button) => button.textContent);
    expect(buttons[0]).toBe('Abbrechen');
    expect(buttons[1]).toBe('Zeitzone nicht ändern');
    expect(buttons.slice(2)).toHaveLength(2);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Abbrechen' }));
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    dialog = await savedQuestion();
    fireEvent.keyDown(within(dialog).getByRole('button', { name: 'Abbrechen' }), { key: 'Escape' });
    await settle();
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(calls('update_event')).toHaveLength(0);
  });

  it('saves the series moved onto the new zone with the answer', async () => {
    await pickedWhileSingle();
    const dialog = await savedQuestion();
    fireEvent.click(within(dialog).getByRole('button', { name: /wo die termine jetzt liegen$/i }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe(SUNDAY_LATE);
    expect(updated().tzid).toBe('Europe/Berlin');
    expect(updated().end_tzid).toBe('Europe/Berlin');
    expect(updated().recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO,TH');
  });

  it('puts the start back on the series\' zone with "Zeitzone nicht ändern", and saves', async () => {
    await pickedWhileSingle();
    const dialog = await savedQuestion();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Zeitzone nicht ändern' }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe(SUNDAY_LATE);
    expect(updated().tzid ?? null).toBeNull();
    expect(updated().recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=SU,WE');
  });

  it("refuses at the save where another calendar's default moves a series that opened all-day, and the old zone cannot stay", async () => {
    deviceInBerlin();
    // Mondays, all-day, in Berlin.
    await open({
      ...UTC_SERIES,
      start: '2026-11-22T23:00:00.000Z',
      end: '2026-11-23T23:00:00.000Z',
      all_day: true,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    } as unknown as CalendarEvent);
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-ny' },
    });
    // The switch went through, nothing asked: the times took the new
    // calendar's default, UTC, while the rule stands on Berlin's, the one
    // the series took where it opened (46a).
    expect(input(/^startzeit \(utc\)$/i)).toBeTruthy();
    expect(announced).toEqual([]);
    save();
    // The new zone can only follow a saved start, and Berlin cannot stay
    // in this calendar: refused, with the ways back (H10, 2e).
    expect((await screen.findByRole('alert')).textContent).toBe(
      'Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist. Auf Berlin lässt er sich nicht speichern: dieser Kalender kann diese Zeitzone nicht speichern. Schalte „Ganztägig“ wieder ein oder wähle einen anderen Kalender.',
    );
    expect(screen.queryByRole('dialog', { name: 'Welcher Wochentag soll gelten?' })).toBeNull();
    expect(screen.queryByRole('dialog', { name: 'Ohne neue Zeitzone speichern?' })).toBeNull();
    expect(calls('update_event')).toHaveLength(0);
  });

  describe('a start changed before the switch (H10)', () => {
    async function keepQuestion() {
      // 01:30 in Berlin: an hour later than it opened.
      await pickedWhileSingle('01:30');
      save();
      return screen.findByRole('dialog', { name: 'Ohne neue Zeitzone speichern?' });
    }

    it('asks to save without the new zone, and "Nein" goes back to "Zeitzone Beginn"', async () => {
      const dialog = await keepQuestion();
      expect(dialog.textContent).toMatch(/Ohne sie bleibt die Serie auf UTC/);
      fireEvent.click(within(dialog).getByRole('button', { name: 'Nein' }));
      await settle();
      await waitFor(() => expect(document.activeElement).toBe(zoneButton('beginn')));
      await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
      expect(document.activeElement).toBe(zoneButton('beginn'));
      expect(calls('update_event')).toHaveLength(0);
    });

    it('keeps the series on its zone with "Ja", and saves the changed start', async () => {
      const dialog = await keepQuestion();
      fireEvent.click(within(dialog).getByRole('button', { name: 'Ja' }));
      await waitFor(() => expect(calls('update_event')).toHaveLength(1));
      expect(updated().start).toBe('2026-11-23T00:30:00.000Z');
      expect(updated().tzid ?? null).toBeNull();
    });
  });

  it('says what helps where a series that opened all-day goes on UTC, "Abbrechen" leaves its waiting zone button alone, and the way it names writes the zone', async () => {
    deviceInBerlin();
    // Mondays, all-day, in the calendar that keeps New York's zone only.
    await open({
      ...UTC_SERIES,
      calendar_id: 'cal-ny',
      start: '2026-11-23T10:00:00.000Z',
      end: '2026-11-24T10:00:00.000Z',
      all_day: true,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    } as unknown as CalendarEvent);
    // Times here take UTC: Berlin cannot be stored (22a), and "Zeitzone
    // Beginn" waits for the save (138a).
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    save();
    const dialog = await screen.findByRole('dialog', { name: 'Trotzdem speichern?' });
    expect(dialog.textContent).toMatch(
      /Eine andere Zeitzone lässt sich unter „Zeitzone Beginn“ erst nach dem Speichern wählen\. Soll die Serie nicht auf UTC stehen, schalte „Ganztägig“ wieder ein, wähle einen anderen Kalender und schalte „Ganztägig“ dann aus\. Trotzdem so speichern\?/,
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trotzdem speichern?' })).toBeNull(),
    );
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    // Back where the save began, here on "Speichern".
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^speichern$/i }));
    expect(calls('update_event')).toHaveLength(0);
    // The way the question names. Another calendar alone would keep the rule
    // on the UTC the start took here, and ask again (46a, H8).
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-work' },
    });
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    save();
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().tzid).toBe('Europe/Berlin');
  });

  it('writes a series that opened all-day, kept on the zone it took, with its bound on that zone', async () => {
    deviceInBerlin();
    // Mondays, all-day, until 14 June 2027, in the calendar that keeps New
    // York's zone only. 10:00 UTC is Monday on Berlin's clock and on every
    // clock the tests run on, which read an all-day start by its day.
    await open({
      ...UTC_SERIES,
      calendar_id: 'cal-ny',
      start: '2026-11-23T10:00:00.000Z',
      end: '2026-11-24T10:00:00.000Z',
      all_day: true,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20270614', exceptions: [] },
    } as unknown as CalendarEvent);
    // A time of day here takes UTC: Berlin cannot be stored (22a). The other
    // calendar would give Berlin, while the rule stays on UTC (H8).
    fireEvent.click(screen.getByRole('checkbox', { name: /^ganztägig$/i }));
    fireEvent.change(screen.getByRole('combobox', { name: /^kalender$/i }), {
      target: { value: 'cal-work' },
    });
    // Monday 09:00 in Berlin: 08:00 UTC.
    fireEvent.change(input(/^startdatum/i), { target: { value: '2026-11-23' } });
    fireEvent.change(input(/^startzeit$/i), { target: { value: '09:00' } });
    fireEvent.change(input(/^enddatum/i), { target: { value: '2026-11-23' } });
    fireEvent.change(input(/^endzeit$/i), { target: { value: '10:00' } });
    save();
    const dialog = await screen.findByRole('dialog', { name: 'Ohne neue Zeitzone speichern?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Ja' }));
    await waitFor(() => expect(calls('update_event')).toHaveLength(1));
    expect(updated().start).toBe('2026-11-23T08:00:00.000Z');
    expect(updated().tzid ?? null).toBeNull();
    expect(updated().end_tzid ?? null).toBeNull();
    // The last Monday at 08:00 UTC, not at 09:00 in Berlin (07:00 UTC in
    // June), which would leave it out.
    expect(updated().recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO;UNTIL=20270614T080000Z');
  });
});
