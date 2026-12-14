import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  DEFAULT_RECURRENCE_CAPABILITIES,
  DEVICE_CLOCK,
  storedZoneOf,
  applyClockChange,
  calendarZonesOf,
  changeClockField,
  defaultSeriesZone,
  fieldsAt,
  bothOn,
  onEdgeClocks,
  openZoneForm,
  savedSeries,
  zoneFormView,
  zoneEditingFor,
  zoneFacts,
  zoneToSave,
  zonesToSave,
  occurrenceZonesToSave,
  nextZoneAnswer,
  seriesZoneChanged,
  zoneMoveOf,
  type SeriesZoneForm,
  type ZoneFormFacts,
} from '@aperio/shared';

/**
 * The series clock form model (stage 10 of DESIGN-series-time-zone.md): the
 * part that stays whoever answers the zones (what an answer of the core does
 * to the fields, what a save writes), and the part no form reads any more:
 * the forms held back from the core until stage 2g of
 * DESIGN-event-time-zone.md read it, on the phone until 2g-3e (2g-4 removes
 * it): who edits a series' zone, the zone a series was stored on, the clock
 * the fields stand on, the default zone and what a save writes.
 */

/** The form with all-day switched on or off here, as both editors build it:
 *  a series that becomes all-day in this session writes no zone. */
const withAllDay = (form: SeriesZoneForm, allDay: boolean): SeriesZoneForm => ({
  ...form,
  allDayTurnedOn: allDay && !form.openedAllDay,
});

const facts = (over: Partial<ZoneFormFacts> = {}): ZoneFormFacts => ({
  repeats: true,
  allDay: false,
  calendarZones: 'all',
  deviceZone: 'Europe/Berlin',
  ...over,
});

/** Intl refusing `zone`, as a device with old zone data does. */
function deviceRefuses(zone: string): void {
  const Real = Intl.DateTimeFormat;
  vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (
    locales?: string | string[],
    options?: Intl.DateTimeFormatOptions,
  ) {
    if (options?.timeZone === zone) throw new RangeError(`no such zone: ${zone}`);
    return new Real(locales, options);
  } as unknown as typeof Intl.DateTimeFormat);
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe('where the choice shows (the table in "Wo die Auswahl erscheint")', () => {
  it('follows the rows of the table', () => {
    const row = (editing: Parameters<typeof openZoneForm>[0], over: Partial<ZoneFormFacts> = {}) =>
      zoneFormView(
        openZoneForm(editing, editing === 'new' || editing === 'single' ? undefined : 'Europe/Berlin', false),
        facts(over),
      ).choice;
    expect(row('new', { repeats: false })).toBe('none');
    expect(row('new')).toBe('picker');
    expect(row('new', { allDay: true })).toBe('none');
    expect(row('single')).toBe('picker');
    expect(row('series')).toBe('picker');
    expect(row('series', { repeats: false })).toBe('none');
    expect(row('following')).toBe('hint');
    expect(row('occurrence')).toBe('none');
    expect(row('scope-in-form')).toBe('none');
    // A calendar that stores no zones shows no choice.
    expect(row('new', { calendarZones: 'none' })).toBe('none');
  });

  it('puts the fields on the series clock where it shows, on the device elsewhere', () => {
    const series = openZoneForm('series', 'America/New_York', false);
    expect(zoneFormView(series, facts()).clock).toEqual({ kind: 'zone', tzid: 'America/New_York' });
    expect(zoneFormView(series, facts({ repeats: false })).clock).toEqual(DEVICE_CLOCK);
    expect(zoneFormView(series, facts({ allDay: true })).clock).toEqual(DEVICE_CLOCK);
    // A series without a zone opens on UTC.
    expect(zoneFormView(openZoneForm('series', null, false), facts())).toMatchObject({
      clock: { kind: 'zone', tzid: null },
      zone: null,
    });
  });

  it('names the device zone the calendar cannot store (22a), and nothing for UTC otherwise', () => {
    const fresh = openZoneForm('new', undefined, false);
    const list = ['Europe/Berlin', 'America/New_York'];
    expect(zoneFormView(fresh, facts({ calendarZones: list, deviceZone: 'Antarctica/Troll' }))).toMatchObject({
      zone: null,
      calendarRefuses: 'Antarctica/Troll',
    });
    expect(zoneFormView(fresh, facts({ calendarZones: list, deviceZone: 'UTC' })).calendarRefuses).toBeNull();
    expect(
      zoneFormView({ ...fresh, chosen: null }, facts({ calendarZones: list })).calendarRefuses,
    ).toBeNull();
    expect(zoneFormView(fresh, facts({ calendarZones: list })).calendarRefuses).toBeNull();
  });
});

describe('the zone a new series starts with', () => {
  it('is the device zone, written canonically (117a)', () => {
    expect(defaultSeriesZone('Asia/Calcutta', 'all')).toBe('Asia/Kolkata');
    expect(defaultSeriesZone('Europe/Berlin', 'all')).toBe('Europe/Berlin');
  });

  it('keeps the device spelling where this device cannot use tzdata\'s', () => {
    deviceRefuses('Europe/Kyiv');
    expect(defaultSeriesZone('Europe/Kiev', 'all')).toBe('Europe/Kiev');
    expect(defaultSeriesZone('Europe/Kiev', ['Europe/Kyiv'])).toBe('Europe/Kiev');
    const view = zoneFormView(openZoneForm('new', undefined, false), facts({ deviceZone: 'Europe/Kiev' }));
    expect(view).toMatchObject({ clock: { kind: 'zone', tzid: 'Europe/Kiev' }, unusable: null });
  });

  it('is UTC for a device on UTC or an unknown zone (26a), or a calendar that cannot store it (22a)', () => {
    expect(defaultSeriesZone('UTC', 'all')).toBeNull();
    expect(defaultSeriesZone('Etc/Unknown', 'all')).toBeNull();
    expect(defaultSeriesZone(null, 'all')).toBeNull();
    // Not a zone another test here makes Intl refuse: the views keep the
    // formatter they built for a zone, and a later refusal would not be seen.
    expect(defaultSeriesZone('America/Chicago', ['Europe/Berlin'])).toBeNull();
    expect(defaultSeriesZone('Europe/Berlin', ['Europe/Berlin'])).toBe('Europe/Berlin');
    expect(defaultSeriesZone('Europe/Berlin', 'none')).toBeNull();
  });
});

describe('what a save writes ("Prüfen und Speichern")', () => {
  it('writes an untouched stored zone literally', () => {
    expect(zoneToSave(openZoneForm('series', 'Asia/Calcutta', false), facts())).toBe('Asia/Calcutta');
    expect(zoneToSave(openZoneForm('series', null, false), facts())).toBeNull();
  });

  it('writes a chosen zone canonically, and a chosen UTC as none', () => {
    const form = openZoneForm('series', 'Europe/Berlin', false);
    expect(zoneToSave({ ...form, chosen: 'Asia/Calcutta' }, facts())).toBe('Asia/Kolkata');
    expect(zoneToSave({ ...form, chosen: null }, facts())).toBeNull();
  });

  it('gives a new series the default, never over a chosen UTC', () => {
    const form = openZoneForm('new', undefined, false);
    expect(zoneToSave(form, facts())).toBe('Europe/Berlin');
    expect(zoneToSave({ ...form, chosen: null }, facts())).toBeNull();
    expect(zoneToSave(openZoneForm('single', undefined, false), facts())).toBe('Europe/Berlin');
  });

  it('writes no zone without a repeat, and none for a series made all-day here', () => {
    expect(zoneToSave(openZoneForm('series', 'Europe/Berlin', false), facts({ repeats: false }))).toBeNull();
    const madeAllDay = withAllDay(openZoneForm('series', 'Europe/Berlin', false), true);
    expect(zoneToSave(madeAllDay, facts({ allDay: true }))).toBeNull();
  });

  it('keeps a stored all-day series\' value, and gives it the device zone once it gets times', () => {
    const allDay = openZoneForm('series', null, true);
    expect(zoneToSave(allDay, facts({ allDay: true }))).toBeNull();
    expect(zoneToSave(withAllDay(allDay, false), facts())).toBe('Europe/Berlin');
    // A zone an all-day series carried from elsewhere means nothing (46a, 48a):
    // with times it gets the device's zone, as a split writes it (tailZone).
    const zoned = openZoneForm('series', 'America/New_York', true);
    expect(zoneToSave(zoned, facts({ allDay: true }))).toBe('America/New_York');
    expect(zoneToSave(withAllDay(zoned, false), facts())).toBe('Europe/Berlin');
    expect(zoneFormView(withAllDay(zoned, false), facts()).clock).toEqual({
      kind: 'zone',
      tzid: 'Europe/Berlin',
    });
  });

  it('builds the repeat with the exceptions the form holds, and the zones on the event', () => {
    // The zone of the start and of the end (DESIGN-event-time-zone.md, T1).
    const berlin = { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
    expect(savedSeries('FREQ=DAILY', ['2026-11-03T08:00:00Z'], berlin)).toEqual({
      recurrence: { rrule: 'FREQ=DAILY', exceptions: ['2026-11-03T08:00:00Z'] },
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
    expect(savedSeries('FREQ=DAILY', null, { tzid: null, end_tzid: null })).toEqual({
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
      tzid: null,
      end_tzid: null,
    });
    // An event that does not repeat carries the zones it is given
    // (`zonesToSave` names them).
    expect(savedSeries(null, null, { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' })).toEqual({
      recurrence: null,
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    });
  });
});

/**
 * DESIGN-event-time-zone.md, "PR 3 in fünf Schritten", 3a: what a save writes
 * for the zone of the start and of the end. A stored event keeps its zones
 * exactly as read, so the change detection (which compares names as text)
 * sees no change nobody made.
 */
describe('the zones a save writes (zonesToSave)', () => {
  const single = (over: Partial<ZoneFormFacts> = {}) => facts({ repeats: false, ...over });
  const flight = { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
  const none = { tzid: null, end_tzid: null };

  it("keeps a stored single event's zones exactly as read", () => {
    const form = openZoneForm('single', undefined, false);
    expect(zonesToSave(form, single(), flight)).toEqual(flight);
    // Never canonical, never UTC made none, never a name dropped: a row may
    // carry a UTC name, from an older reader or a copy (F4).
    for (const zones of [
      { tzid: 'Asia/Calcutta', end_tzid: 'asia/calcutta' },
      { tzid: 'Etc/UTC', end_tzid: 'UTC' },
      { tzid: 'Mars/Olympus', end_tzid: null },
      { tzid: 'W. Europe Standard Time', end_tzid: 'W. Europe Standard Time' },
    ]) {
      expect(zonesToSave(form, single(), zones)).toEqual(zones);
    }
    // A row without zones keeps none; a field the row leaves out reads as none.
    expect(zonesToSave(form, single(), none)).toEqual(none);
    expect(zonesToSave(form, single(), { tzid: 'Europe/Berlin' })).toEqual({
      tzid: 'Europe/Berlin',
      end_tzid: null,
    });
  });

  it('keeps a stored single\'s zones in a calendar that stores no zone', () => {
    // A calendar that says `time_zones: "none"` (T8): a single there keeps its
    // zones as read, and with a repeat switched on the save names none, which
    // a calendar without a proof reads as "leave the zone you store" (A1).
    const noZoneCalendar = (over: Partial<ZoneFormFacts> = {}) =>
      facts({ calendarZones: 'none', ...over });
    const form = openZoneForm('single', undefined, false);
    expect(zonesToSave(form, noZoneCalendar({ repeats: false }), flight)).toEqual(flight);
    expect(zonesToSave(form, noZoneCalendar(), flight)).toEqual(none);
  });

  it('writes none for a new event, and none for an event made all-day here', () => {
    expect(zonesToSave(openZoneForm('new', undefined, false), single(), null)).toEqual(none);
    const madeAllDay = withAllDay(openZoneForm('single', undefined, false), true);
    expect(zonesToSave(madeAllDay, single({ allDay: true }), flight)).toEqual(none);
  });

  it("keeps an all-day event's zones while it stays all-day, and gives none once it gets times (E1 is stage 2)", () => {
    const allDay = openZoneForm('single', undefined, true);
    const stored = { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
    expect(zonesToSave(allDay, single({ allDay: true }), stored)).toEqual(stored);
    expect(zonesToSave(withAllDay(allDay, false), single(), stored)).toEqual(none);
  });

  it("keeps a series' zones where its repeat is switched off (F2)", () => {
    const series = openZoneForm('series', 'Europe/Berlin', false);
    expect(zonesToSave(series, single(), flight)).toEqual(flight);
    // A zone chosen before the repeat went off is the one the form held last
    // (E6), written as a choice is.
    expect(zonesToSave({ ...series, chosen: 'Asia/Calcutta' }, single(), flight)).toEqual({
      tzid: 'Asia/Kolkata',
      end_tzid: 'Asia/Kolkata',
    });
    expect(zonesToSave({ ...series, chosen: null }, single(), flight)).toEqual(none);
    // Made all-day here, it carries none.
    expect(zonesToSave(withAllDay(series, true), single({ allDay: true }), flight)).toEqual(none);
  });

  it('keeps an appointment read from a file with its zones (F4)', () => {
    const imported = openZoneForm('single', undefined, false);
    const zones = { tzid: 'America/New_York', end_tzid: 'Europe/London' };
    expect(zonesToSave(imported, single(), zones)).toEqual(zones);
  });

  it("keeps an untouched series' own end zone, and gives a chosen zone to both edges (E7)", () => {
    const series = openZoneForm('series', 'Europe/Berlin', false);
    expect(zonesToSave(series, facts(), flight)).toEqual(flight);
    expect(zonesToSave({ ...series, chosen: 'America/New_York' }, facts(), flight)).toEqual({
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
    expect(zonesToSave({ ...series, chosen: null }, facts(), flight)).toEqual(none);
    // An all-day series that stays all-day keeps both as stored (46a); one
    // made all-day here writes none.
    const allDay = openZoneForm('series', 'Europe/Berlin', true);
    expect(zonesToSave(allDay, facts({ allDay: true }), flight)).toEqual(flight);
    expect(zonesToSave(withAllDay(series, true), facts({ allDay: true }), flight)).toEqual(none);
    // An all-day series that gets times takes the new series' default on
    // both edges ("Ganztägig aus").
    expect(zonesToSave(withAllDay(allDay, false), facts(), flight)).toEqual({
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
    });
  });

  it('keeps a stored end zone only beside the stored start zone', () => {
    // A row the form reads as a series without a zone (a whole series that
    // stopped repeating elsewhere, saved from one of its occurrences): the
    // start goes out on UTC, and so does the end, not half on its own zone.
    const series = openZoneForm('series', null, false);
    expect(zonesToSave(series, facts(), flight)).toEqual(none);
    // A series stored without a zone keeps an end that has none either.
    expect(zonesToSave(series, facts(), none)).toEqual(none);
  });

  it('gives a single event that becomes a series the default on both edges, until stage 2', () => {
    const london = facts({ deviceZone: 'Europe/London' });
    expect(zonesToSave(openZoneForm('single', undefined, false), london, flight)).toEqual({
      tzid: 'Europe/London',
      end_tzid: 'Europe/London',
    });
    expect(zonesToSave(openZoneForm('new', undefined, false), london, null)).toEqual({
      tzid: 'Europe/London',
      end_tzid: 'Europe/London',
    });
  });
});

describe('the zones one occurrence keeps (occurrenceZonesToSave, T9, E6)', () => {
  const series = { tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
  const timed = { allDay: false, openedAllDay: false };

  it("gives an expanded occurrence its series' zones, an exception its own", () => {
    // The expanded row carries the series' zones (`expandEvent`); written in
    // place or carved out, the occurrence keeps standing on them.
    expect(occurrenceZonesToSave({ row: series, ...timed })).toEqual(series);
    // An exception that carries no zone (read before its provider carried
    // them, or written so) keeps none: it is not given the series'.
    expect(occurrenceZonesToSave({ row: { tzid: null, end_tzid: null }, ...timed })).toEqual({
      tzid: null,
      end_tzid: null,
    });
    expect(occurrenceZonesToSave({ row: {}, ...timed })).toEqual({ tzid: null, end_tzid: null });
    // Its own end zone stays its own, and a missing end stays missing.
    expect(occurrenceZonesToSave({ row: { tzid: 'Europe/Berlin' }, ...timed })).toEqual({
      tzid: 'Europe/Berlin',
      end_tzid: null,
    });
  });

  it('sends the names as read, never respelled', () => {
    // A link name and a UTC name as a provider spelled them: respelled, they
    // would read as a change of the occurrence's zone.
    expect(
      occurrenceZonesToSave({ row: { tzid: 'Asia/Calcutta', end_tzid: 'Etc/UTC' }, ...timed }),
    ).toEqual({ tzid: 'Asia/Calcutta', end_tzid: 'Etc/UTC' });
  });

  it('gives an occurrence that is all-day now, or was opened all-day, no zone', () => {
    expect(occurrenceZonesToSave({ row: series, allDay: true, openedAllDay: false })).toEqual({
      tzid: null,
      end_tzid: null,
    });
    // Given a time of day, it stands on the device's clock, as a single does.
    expect(occurrenceZonesToSave({ row: series, allDay: false, openedAllDay: true })).toEqual({
      tzid: null,
      end_tzid: null,
    });
  });
});

describe('a zone this device cannot use', () => {
  it('stands on UTC, naming the zone it cannot use', () => {
    deviceRefuses('America/Ciudad_Juarez');
    const form = openZoneForm('series', 'America/Ciudad_Juarez', false);
    const view = zoneFormView(form, facts());
    expect(view).toMatchObject({ clock: { kind: 'zone', tzid: null }, unusable: 'America/Ciudad_Juarez' });
  });
});

describe('an answer of the core (applyClockChange)', () => {
  it("moves an end on another clock with the answer's start, shown on the end's clock", () => {
    // 09:00 Berlin to 08:00 New York on Monday 2 November 2026; the answer
    // moves the start a day on, and the end keeps its elapsed time.
    const fields = fieldsAt(
      '2026-11-02T08:00:00Z',
      '2026-11-02T13:00:00Z',
      { kind: 'zone', tzid: 'Europe/Berlin' },
      { kind: 'zone', tzid: 'America/New_York' },
    );
    const applied = applyClockChange(fields, {
      outcome: 'changed',
      rrule: 'FREQ=WEEKLY;BYDAY=TU',
      start: '2026-11-03T08:00:00Z',
      exceptions: [],
      movedMinutes: 0,
    })!;
    expect(applied.fields.startClock).toEqual({ kind: 'zone', tzid: 'Europe/Berlin' });
    expect(applied.fields.endClock).toEqual({ kind: 'zone', tzid: 'America/New_York' });
    expect(applied.fields.start).toMatchObject({ date: '2026-11-03', time: '09:00' });
    expect(applied.fields.end).toEqual({
      date: '2026-11-03',
      time: '08:00',
      at: '2026-11-03T13:00:00.000Z',
    });
  });
});

describe('switching repeat or all-day', () => {
  it('keeps the instants when repeat is switched off and on', () => {
    const form = openZoneForm('series', 'America/New_York', false);
    const fields = fieldsAt('2026-11-02T14:00:00Z', '2026-11-02T15:00:00Z', { kind: 'zone', tzid: 'America/New_York' });
    const off = onEdgeClocks(fields, bothOn(zoneFormView(form, facts({ repeats: false })).clock));
    expect(off).toMatchObject({ startClock: DEVICE_CLOCK, endClock: DEVICE_CLOCK });
    const on = onEdgeClocks(off, bothOn(zoneFormView(form, facts()).clock));
    expect(on).toEqual(fields);
  });

  it('keeps the dates when all-day is switched on, and the times as typed when it is switched off', () => {
    const form = openZoneForm('series', 'America/New_York', false);
    // 2 November 21:00 New York is 3 November on every clock east of it.
    const fields = fieldsAt('2026-11-03T02:00:00Z', '2026-11-03T03:00:00Z', { kind: 'zone', tzid: 'America/New_York' });
    const allDay = withAllDay(form, true);
    const on = onEdgeClocks(fields, bothOn(zoneFormView(allDay, facts({ allDay: true })).clock), 'wall_times');
    expect(on.start).toEqual({ date: '2026-11-02', time: '21:00', at: null });
    const moved = changeClockField(on, 'startDate', '2026-11-10');
    const off = onEdgeClocks(moved, bothOn(zoneFormView(withAllDay(allDay, false), facts()).clock), 'wall_times');
    expect(off).toMatchObject({
      startClock: { kind: 'zone', tzid: 'America/New_York' },
      endClock: { kind: 'zone', tzid: 'America/New_York' },
    });
    expect(off.start).toEqual({ date: '2026-11-10', time: '21:00', at: null });
  });

});

describe('the row an editor stands on (zoneEditingFor)', () => {
  const ask = (over: Partial<Parameters<typeof zoneEditingFor>[0]> = {}) =>
    zoneEditingFor({
      isEdit: true,
      isOccurrence: false,
      repeats: true,
      scope: null,
      imported: false,
      readOnly: false,
      ...over,
    });

  it('follows the table for both editors', () => {
    expect(ask({ isEdit: false, repeats: false })).toBe('new');
    expect(ask()).toBe('series');
    expect(ask({ repeats: false })).toBe('single');
    expect(ask({ isOccurrence: true, scope: 'series' })).toBe('series');
    expect(ask({ isOccurrence: true, scope: 'this_and_future' })).toBe('following');
    expect(ask({ isOccurrence: true, scope: 'occurrence' })).toBe('occurrence');
    expect(ask({ isOccurrence: true, scope: null })).toBe('scope-in-form');
  });

  it('counts an appointment from a file as a stored one (136a), and leaves a read-only one on the device', () => {
    expect(ask({ isEdit: false, imported: true })).toBe('series');
    expect(ask({ isEdit: false, imported: true, repeats: false })).toBe('single');
    expect(ask({ readOnly: true })).toBeNull();
    expect(ask({ isEdit: false, imported: true, readOnly: true })).toBeNull();
  });
});

describe('the facts of a form (zoneFacts)', () => {
  it('reads the repeat, the calendar list and the device', () => {
    expect(
      zoneFacts({
        rrule: 'FREQ=WEEKLY',
        allDay: false,
        calendar: { time_zones: ['Europe/Berlin'] },
        deviceZone: 'Europe/Berlin',
      }),
    ).toEqual({
      repeats: true,
      allDay: false,
      calendarZones: ['Europe/Berlin'],
      deviceZone: 'Europe/Berlin',
      calendarMoved: false,
    });
    const blank = zoneFacts({ rrule: ' ', allDay: true, calendar: undefined, deviceZone: null, calendarMoved: true });
    expect(blank).toMatchObject({ repeats: false, calendarZones: 'all', calendarMoved: true });
    expect(calendarZonesOf({})).toBe('all');
    expect(calendarZonesOf(null)).toBe('all');
    // T8: the calendar row names its zones itself; a list left in the
    // recurrence capabilities, where the manifest kept it, is not read.
    const exchangeRow = {
      time_zones: ['Europe/Berlin', 'Asia/Kolkata'],
      recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
    };
    expect(calendarZonesOf(exchangeRow)).toEqual(['Europe/Berlin', 'Asia/Kolkata']);
    const oldShape = { recurrence_capabilities: { time_zones: ['Europe/Berlin'] } };
    expect(calendarZonesOf(oldShape as Parameters<typeof calendarZonesOf>[0])).toBe('all');
  });
});

describe('a zone the target calendar cannot store (139a)', () => {
  const exchange = ['Europe/Berlin', 'Asia/Kolkata'];

  it('is named where the event moves to that calendar, canonically', () => {
    const form = openZoneForm('series', 'America/New_York', false);
    expect(zoneFormView(form, facts({ calendarZones: exchange, calendarMoved: true })).notStorable).toBe(
      'America/New_York',
    );
    expect(zoneFormView(openZoneForm('series', 'Asia/Calcutta', false), facts({ calendarZones: exchange, calendarMoved: true })).notStorable).toBeNull();
  });

  it('is not named for an untouched zone in its own calendar, nor for UTC', () => {
    const form = openZoneForm('series', 'America/New_York', false);
    expect(zoneFormView(form, facts({ calendarZones: exchange })).notStorable).toBeNull();
    const utc = openZoneForm('series', null, false);
    expect(zoneFormView(utc, facts({ calendarZones: exchange, calendarMoved: true })).notStorable).toBeNull();
  });

  it('is not named for UTC under another name, nor for a name tzdata does not know', () => {
    for (const stored of ['UTC', 'Etc/UTC', 'GMT', 'Pacific Standard Time']) {
      const form = openZoneForm('series', stored, false);
      expect(zoneFormView(form, facts({ calendarZones: exchange, calendarMoved: true })).notStorable, stored).toBeNull();
    }
  });

  it('is named for a chosen zone, which stays', () => {
    const chosen = { ...openZoneForm('new', undefined, false), chosen: 'America/New_York' };
    const view = zoneFormView(chosen, facts({ calendarZones: exchange }));
    expect(view.zone).toBe('America/New_York');
    expect(view.notStorable).toBe('America/New_York');
  });
});

describe('the stored zone of what opened (storedZoneOf)', () => {
  it('reads the stored zone of what opened', () => {
    const repeat = { rrule: 'FREQ=WEEKLY', exceptions: [] };
    expect(storedZoneOf({ recurrence: repeat, tzid: 'Europe/Kiev' })).toBe('Europe/Kiev');
    expect(storedZoneOf({ recurrence: repeat, tzid: null })).toBeNull();
    expect(storedZoneOf({ recurrence: repeat })).toBeNull();
    // An event that does not repeat opens no series' zone (T1).
    expect(storedZoneOf({ recurrence: null, tzid: 'Europe/Kiev' })).toBeUndefined();
    expect(storedZoneOf(null)).toBeUndefined();
  });
});

describe('the zone answers of one session (nextZoneAnswer, 95a)', () => {
  const answer = (start: string, movedMinutes: number) => ({
    outcome: 'changed' as const,
    rrule: `FREQ=WEEKLY;DTSTART=${start}`,
    start,
    exceptions: [start],
    movedMinutes,
  });

  it('takes the first answer as it is', () => {
    expect(nextZoneAnswer(null, answer('2026-11-23T08:00:00Z', -360))).toEqual({
      start: '2026-11-23T08:00:00Z',
      rrule: 'FREQ=WEEKLY;DTSTART=2026-11-23T08:00:00Z',
      exceptions: ['2026-11-23T08:00:00Z'],
      movedMinutes: -360,
    });
  });

  it('sums how far the occurrences moved, and keeps the rest of the latest', () => {
    const first = nextZoneAnswer(null, answer('2026-11-23T08:00:00Z', -360));
    expect(nextZoneAnswer(first, answer('2026-11-22T08:00:00Z', -1380))).toEqual({
      start: '2026-11-22T08:00:00Z',
      rrule: 'FREQ=WEEKLY;DTSTART=2026-11-22T08:00:00Z',
      exceptions: ['2026-11-22T08:00:00Z'],
      movedMinutes: -1740,
    });
  });
});

describe('the zone move a whole-series save made (zoneMoveOf, stage 13)', () => {
  const stored = {
    start: '2026-11-22T23:30:00.000Z',
    end: '2026-11-23T00:30:00.000Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE' },
    tzid: null as string | null,
  };
  const answer = {
    start: '2026-11-21T23:30:00.000Z',
    rrule: 'FREQ=WEEKLY;BYDAY=SU,WE',
    exceptions: [],
    movedMinutes: -1380,
  };
  const saved = {
    ...stored,
    start: answer.start,
    end: '2026-11-22T00:30:00.000Z',
    recurrence: { rrule: answer.rrule },
    tzid: 'Europe/Berlin',
  };

  it('is the series before and after, where the answers left its start, and how far', () => {
    expect(zoneMoveOf(stored, saved, answer)).toEqual({
      anchorBefore: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', start: stored.start, tzid: null },
      anchorAfter: { rrule: answer.rrule, start: answer.start, tzid: 'Europe/Berlin' },
      appliedStart: answer.start,
      movedMinutes: -1380,
      newLengthMs: null,
    });
  });

  it('carries a new length only where the save changed it', () => {
    const longer = { ...saved, end: '2026-11-22T01:30:00.000Z' };
    expect(zoneMoveOf(stored, longer, answer)?.newLengthMs).toBe(2 * 60 * 60_000);
  });

  it('is none without an answer, or where the zone is the same clock', () => {
    expect(zoneMoveOf(stored, saved, null)).toBeNull();
    // Every UTC name is one clock, and an alias is its zone.
    const utc = { ...saved, recurrence: { ...saved.recurrence }, tzid: 'Etc/UTC' };
    expect(seriesZoneChanged(stored, utc)).toBe(false);
    expect(zoneMoveOf(stored, utc, answer)).toBeNull();
    const calcutta = { ...stored, recurrence: { ...stored.recurrence }, tzid: 'Asia/Calcutta' };
    const kolkata = { ...stored, recurrence: { ...stored.recurrence }, tzid: 'Asia/Kolkata' };
    expect(seriesZoneChanged(calcutta, kolkata)).toBe(false);
  });

  it('is no zone change where the save turned the repeat off or made the series all-day', () => {
    expect(seriesZoneChanged(stored, { ...saved, recurrence: null })).toBe(false);
    expect(seriesZoneChanged(stored, { ...saved, all_day: true })).toBe(false);
    expect(seriesZoneChanged(stored, saved)).toBe(true);
  });
});
