import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import {
  calendarZoneFacts,
  carriedZoneOf,
  carryTargetKey,
  copyZonesVerdict,
  deviceDefaultZone,
  deviceZoneFacts,
  deviceZoneName,
  type CarryableFields,
  type CarryField,
  type CopyZonesQuestion,
  type EventGroup,
} from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/types';

/**
 * The event's own zones carried to its copies where no series' start zone
 * moved (DESIGN-event-time-zone.md, stage 3, step 3.9a): a single's zones
 * (E12), a series' end changed alone (E7), an event that got times of day
 * (T10). Each copy takes them as its own editor would take a pick of them;
 * one of the other kind is named once and gets the other changes (K4); one
 * whose calendar refuses them gets the other changes and is named (146a); a
 * single turning timed that way stands on a new event's zone there, a
 * series stays all-day with its texts only (K12).
 */

const { invokeMock, rows, announced } = vi.hoisted(() => {
  /** The copies as `get_event_by_id` reads them, by id. */
  const rows: Record<string, unknown> = {};
  const announced: string[] = [];
  const invokeMock = vi.fn((command: string, payload?: unknown) => {
    if (command === 'get_event_by_id') {
      return Promise.resolve(rows[(payload as { id: string }).id] ?? null);
    }
    if (command === 'update_event') {
      return Promise.resolve((payload as { event: unknown }).event);
    }
    if (command === 'get_series_rows') {
      return Promise.resolve({ rows: [], reach: { kind: 'complete' } });
    }
    if (command === 'event_groups_for_events') return Promise.resolve([]);
    return Promise.resolve(null);
  });
  return { invokeMock, rows, announced };
});
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));

const CALENDARS = [
  { id: 'work', name: 'Arbeit', read_only: false, account_id: 'acc-a' },
  { id: 'private', name: 'Privat', read_only: false, account_id: 'acc-b' },
  {
    id: 'exchange',
    name: 'Exchange',
    read_only: false,
    account_id: 'acc-c',
    time_zones: ['America/New_York'],
  },
] as unknown as Calendar[];
const STORE = { calendars: CALENDARS, colorLabels: [], selectedCalendarIds: new Set(['work']) };
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => STORE }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (message: string) => {
    announced.push(message);
  },
}));

const NEW_YORK = 'America/New_York';
const BERLIN = 'Europe/Berlin';

/** A single on New York, its end on its start's zone as the readers give it. */
const SINGLE = {
  id: 'ev-a',
  calendar_id: 'work',
  title: 'Abendrunde',
  description: null,
  location: null,
  start: '2026-11-22T23:30:00.000Z',
  end: '2026-11-23T00:30:00.000Z',
  all_day: false,
  recurrence: null,
  tzid: NEW_YORK,
  end_tzid: NEW_YORK,
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
const WEEKLY = { rrule: 'FREQ=WEEKLY;BYDAY=SU', exceptions: [] };
/** The same event all-day, on the Sunday. */
const ALL_DAY = {
  start: '2026-11-22T00:00:00.000Z',
  end: '2026-11-23T00:00:00.000Z',
  all_day: true,
  tzid: null,
  end_tzid: null,
} as Partial<CalendarEvent>;

const copyIn = (calendar_id: string, id: string, extra: Partial<CalendarEvent> = {}) =>
  ({ ...SINGLE, id, calendar_id, ...extra }) as CalendarEvent;

/** The carry's view of an event: its fields and the zones it carries. */
const fields = (ev: CalendarEvent): CarryableFields => ({
  title: ev.title,
  start: ev.start,
  end: ev.end,
  all_day: ev.all_day,
  location: ev.location,
  description: ev.description,
  zone: carriedZoneOf(ev),
});

/** This device, as the editor and the dialog build it. */
const device = () => deviceZoneFacts(deviceZoneName(), []);

/** Opens the dialog as the editor does after the anchor went from `from` to
 *  `to`, with each copy asked before the offer (`changed` as the plan names
 *  it). */
async function openDialog(
  copies: CalendarEvent[],
  from: CalendarEvent,
  to: CalendarEvent,
  changed: CarryField[],
  /** The copies whose read failed before the offer: no verdict. */
  unread: string[] = [],
) {
  for (const copy of copies) rows[copy.id] = copy;
  const member = (calendar_id: string, event_id: string) => ({
    calendar_id,
    event_id,
    title: 'Abendrunde',
    starts_at: SINGLE.start,
    added_at: '2026-11-01T00:00:00Z',
  });
  const group: EventGroup = {
    id: 'g1',
    created_at: '2026-11-01T00:00:00Z',
    updated_at: '2026-11-01T00:00:00Z',
    members: [member('work', 'ev-a'), ...copies.map((c) => member(c.calendar_id, c.id))],
  };
  const repeats = Boolean(to.recurrence?.rrule);
  const question: CopyZonesQuestion = { repeats, becameSeries: repeats && !from.recurrence?.rrule };
  const after = fields(to);
  const verdicts = Object.fromEntries(
    copies.filter((copy) => !unread.includes(copy.id)).map((copy) => [
      carryTargetKey({ calendar_id: copy.calendar_id, event_id: copy.id }),
      copyZonesVerdict(
        question,
        copy,
        after,
        changed,
        CALENDARS.find((c) => c.id === copy.calendar_id),
        device(),
      ),
    ]),
  );
  const { EventGroupCarryDialog } = await import('./EventGroupCarryDialog');
  render(
    <EventGroupCarryDialog
      isOpen
      onClose={() => {}}
      group={group}
      anchor={{ calendar_id: 'work', event_id: 'ev-a' }}
      before={fields(from)}
      after={after}
      copyZones={{ question, verdicts }}
    />,
  );
}

const sent = () =>
  invokeMock.mock.calls
    .filter((call) => call[0] === 'update_event')
    .map((call) => (call[1] as { event: CalendarEvent }).event);
const carryButton = () => screen.findByRole('button', { name: /^mitziehen$/i });
const ZONES: CarryField[] = ['start_zone', 'end_zone'];

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  for (const id of Object.keys(rows)) delete rows[id];
  announced.length = 0;
});

describe("EventGroupCarryDialog → the event's own zones carried to its copies (3.9a)", () => {
  it("writes a single's new zones onto a single copy (E12)", async () => {
    const moved = { ...SINGLE, tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    await openDialog([copyIn('private', 'ev-b')], SINGLE, moved, ZONES);
    const message = screen.getByText(/^Diese Verabredung liegt noch ein weiteres Mal vor/);
    expect(message.textContent).toContain('Die Änderung (Zeitzone: Berlin) mitziehen?');
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    const [event] = sent();
    expect(event.tzid).toBe(BERLIN);
    expect(event.end_tzid).toBe(BERLIN);
    expect(event.start).toBe(SINGLE.start);
  });

  it('names a copy that is a series once, and gives it the title only (K4)', async () => {
    const moved = { ...SINGLE, title: 'Abendrunde neu', tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    const series = copyIn('private', 'ev-b', { recurrence: WEEKLY } as Partial<CalendarEvent>);
    await openDialog([series], SINGLE, moved, [...ZONES, 'title']);
    expect(
      screen.getAllByText('Die Kopie in Privat ist dort eine Serie; die Zeitzone gilt für sie nicht.'),
    ).toHaveLength(1);
    expect(screen.getByText(/^Diese Verabredung liegt noch/).textContent).not.toMatch(
      /bekommt die Zeitzone nicht\./,
    );
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    const [event] = sent();
    expect(event.title).toBe('Abendrunde neu');
    expect(event.tzid).toBe(NEW_YORK);
    expect(event.recurrence?.rrule).toBe(WEEKLY.rrule);
    // Done, and nothing said of the zone: the offer named the copy.
    await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
  });

  it('can only close where only the zone changed and the copy is a series (K4)', async () => {
    const moved = { ...SINGLE, tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    const series = copyIn('private', 'ev-b', { recurrence: WEEKLY } as Partial<CalendarEvent>);
    await openDialog([series], SINGLE, moved, ZONES);
    expect(screen.getByText(/^Keine Kopie kann die Änderung bekommen\./).textContent).toContain(
      'Die Kopie in Privat ist dort eine Serie; die Zeitzone gilt für sie nicht.',
    );
    expect(screen.queryByRole('button', { name: /^mitziehen$/i })).toBeNull();
    expect(sent()).toHaveLength(0);
  });

  it("writes a series' end zone changed alone onto a series copy (E7)", async () => {
    const series = { ...SINGLE, recurrence: WEEKLY, tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    const moved = { ...series, end_tzid: 'Europe/London' } as CalendarEvent;
    await openDialog([copyIn('private', 'ev-b', { recurrence: WEEKLY, tzid: BERLIN, end_tzid: BERLIN } as Partial<CalendarEvent>)], series, moved, ['end_zone']);
    expect(screen.getByText(/^Diese Verabredung liegt noch/).textContent).toContain(
      'Die Änderung (Zeitzone Ende: London) mitziehen?',
    );
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    const [event] = sent();
    expect(event.tzid).toBe(BERLIN);
    expect(event.end_tzid).toBe('Europe/London');
    expect(event.recurrence?.rrule).toBe(WEEKLY.rrule);
    expect(event.start).toBe(SINGLE.start);
  });

  it('names a copy its calendar refuses, writes the others, and reports it unchanged (146a)', async () => {
    const moved = { ...SINGLE, tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    await openDialog([copyIn('private', 'ev-b'), copyIn('exchange', 'ev-x')], SINGLE, moved, ZONES);
    const message = screen.getByText(/^Diese Verabredung liegt noch 2 weitere Male vor/);
    expect(message.textContent).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    // It gets every other change: its times do not stay because of it.
    expect(
      screen.getByText(
        'Die Kopie in Exchange bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern.',
      ),
    ).toBeTruthy();
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0].id).toBe('ev-b');
    const note =
      'Die Kopie in Exchange wurde nicht geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern.';
    expect(await screen.findByText(note)).toBeTruthy();
    expect(announced.at(-1)).toContain(note);
    expect(screen.queryByRole('button', { name: /erneut/i })).toBeNull();
  });

  it("puts a single that gets times of day on a new event's zone where its calendar refuses the changed one (K12)", async () => {
    const allDay = { ...SINGLE, ...ALL_DAY } as CalendarEvent;
    const timed = { ...SINGLE, tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    await openDialog([copyIn('exchange', 'ev-x', ALL_DAY)], allDay, timed, ['start', 'end', 'all_day']);
    // The zone a new event gets there, on this device.
    const zone = deviceDefaultZone(calendarZoneFacts(CALENDARS[2] as never), device()).zone ?? null;
    const second =
      zone === null
        ? 'Sie bekommt keine eigene Zeitzone, wie ein neuer Termin dort.'
        : 'Ihre Uhrzeiten stehen auf New York, wie bei einem neuen Termin dort.';
    expect(
      screen.getByText(
        `Die Kopie in Exchange bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern. ${second}`,
      ),
    ).toBeTruthy();
    expect(screen.getByText(/^Diese Verabredung liegt noch/).textContent).toContain(
      'Eine Kopie bekommt die Zeitzone nicht.',
    );
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    const [event] = sent();
    expect(event.all_day).toBe(false);
    expect(event.start).toBe(SINGLE.start);
    expect(event.end).toBe(SINGLE.end);
    expect(event.tzid ?? null).toBe(zone);
    expect(event.end_tzid ?? null).toBe(zone);
    expect(
      await screen.findByText(
        `Die Kopie in Exchange wurde ohne die Zeitzone geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern. ${second}`,
      ),
    ).toBeTruthy();
  });

  // Review round 1: the whole-series write on the clock the copy takes.
  it('moves a series copy that gets times of day onto the zones it takes, its rule on that clock (T10)', async () => {
    const rrule = 'FREQ=WEEKLY;BYDAY=SU;UNTIL=20261108';
    const days = {
      start: '2026-10-04T00:00:00.000Z',
      end: '2026-10-05T00:00:00.000Z',
      all_day: true,
      tzid: null,
      end_tzid: null,
      recurrence: { rrule, exceptions: [] },
    } as Partial<CalendarEvent>;
    const allDay = { ...SINGLE, ...days } as CalendarEvent;
    // Sundays 09:00 in Berlin from 4 October.
    const timed = {
      ...allDay,
      start: '2026-10-04T07:00:00.000Z',
      end: '2026-10-04T08:00:00.000Z',
      all_day: false,
      tzid: BERLIN,
      end_tzid: BERLIN,
    } as CalendarEvent;
    await openDialog([copyIn('private', 'ev-b', days)], allDay, timed, ['start', 'end', 'all_day']);
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    const [event] = sent();
    expect(event.all_day).toBe(false);
    expect(event.start).toBe(timed.start);
    expect(event.tzid).toBe(BERLIN);
    expect(event.end_tzid).toBe(BERLIN);
    // The last Sunday, 8 November 09:00 in Berlin (08:00 UTC), still repeats.
    const until = /UNTIL=(\d{8}T\d{6}Z)/.exec(event.recurrence?.rrule ?? '')?.[1];
    expect(until).toBeDefined();
    expect(until! >= '20261108T080000Z').toBe(true);
    expect(until! < '20261115T000000Z').toBe(true);
  });

  // Review round 1: a single copy of a series that got times of day lands on
  // the device's zone, the series' own: it got the zone after all.
  const seriesZone = deviceDefaultZone(calendarZoneFacts(CALENDARS[0] as never), device()).zone ?? null;
  it.skipIf(seriesZone === null)(
    "does not name a single that gets times of day on the series' own zone (K12)",
    async () => {
      const weekly = { ...SINGLE, ...ALL_DAY, recurrence: WEEKLY } as CalendarEvent;
      const timed = { ...SINGLE, recurrence: WEEKLY, tzid: seriesZone, end_tzid: seriesZone } as CalendarEvent;
      await openDialog([copyIn('private', 'ev-b', ALL_DAY)], weekly, timed, ['start', 'end', 'all_day']);
      const message = screen.getByText(/^Diese Verabredung liegt noch ein weiteres Mal vor/);
      expect(message.textContent).not.toMatch(/Zeitzone nicht/);
      fireEvent.click(await carryButton());
      await waitFor(() => expect(sent()).toHaveLength(1));
      expect(sent()[0].tzid).toBe(seriesZone);
      await waitFor(() => expect(announced.at(-1)).toBe('Eine Kopie aktualisiert.'));
    },
  );

  // Review round 1: a copy of the other kind the offer could not name.
  it('says why a series copy whose read failed before the offer was not changed (K4)', async () => {
    const moved = { ...SINGLE, tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    const series = copyIn('private', 'ev-b', { recurrence: WEEKLY } as Partial<CalendarEvent>);
    await openDialog([series], SINGLE, moved, ZONES, ['ev-b']);
    expect(screen.queryByText(/ist dort eine Serie/)).toBeNull();
    fireEvent.click(await carryButton());
    const note = 'Die Kopie in Privat wurde nicht geändert: sie ist dort eine Serie.';
    expect(await screen.findByText(note)).toBeTruthy();
    expect(announced.at(-1)).toContain(note);
    expect(sent()).toHaveLength(0);
  });

  it('keeps a series that would get times of day all-day where its calendar refuses the zone, with its title only (K12)', async () => {
    const allDay = { ...SINGLE, ...ALL_DAY, recurrence: WEEKLY } as CalendarEvent;
    const timed = { ...SINGLE, recurrence: WEEKLY, title: 'Abendrunde neu', tzid: BERLIN, end_tzid: BERLIN } as CalendarEvent;
    const copy = copyIn('exchange', 'ev-x', { ...ALL_DAY, recurrence: WEEKLY } as Partial<CalendarEvent>);
    await openDialog([copy], allDay, timed, ['title', 'start', 'end', 'all_day']);
    expect(
      screen.getByText(
        'Die Kopie in Exchange bekommt die Zeitzone nicht: dieser Kalender kann die Zeitzone Berlin nicht speichern. Ihre Zeiten bleiben.',
      ),
    ).toBeTruthy();
    fireEvent.click(await carryButton());
    await waitFor(() => expect(sent()).toHaveLength(1));
    const [event] = sent();
    expect(event.title).toBe('Abendrunde neu');
    expect(event.all_day).toBe(true);
    expect(event.start).toBe(ALL_DAY.start);
    expect(event.tzid ?? null).toBeNull();
    expect(
      await screen.findByText(
        'Die Kopie in Exchange wurde ohne die Zeitzone geändert: dieser Kalender kann die Zeitzone Berlin nicht speichern.',
      ),
    ).toBeTruthy();
  });
});
