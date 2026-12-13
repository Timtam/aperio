import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  calendarZoneFacts,
  changeClockField,
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  edgeClocksOf,
  fieldInstant,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  planSeriesSplit,
  seriesFromCut,
  switchEdgeZones,
  tailSeriesFor,
  zoneChangesOf,
  zoneSaveStep,
  zoneSituationOf,
  type Calendar,
  type CalendarEvent,
  type ClockFields,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type FieldClock,
  type ImportedEvent,
  type RuleFacts,
  type SavedZones,
  type ZoneAnswer,
} from '@aperio/shared';

/**
 * "Diesen und alle folgenden" in the phone's event editor writes the zones
 * the core names (DESIGN-event-time-zone.md, E1, E7, F2; 2g-3c), as the
 * desktop since 2g-2c: the series a split starts, and the whole series
 * rewritten from its first occurrence (decision 118). The same cases as the
 * desktop's `EventDialog.thisAndFuture.test.tsx` ("the zones 'this and all
 * following' writes are the core's"), from what the phone holds: it opens the
 * series itself at the occurrence's slot, and writes what the split computes
 * (`tailSeriesFor`) with the core's zones over it (`withTailZones`). The
 * phone's editor screen cannot be rendered here; the switches, the save's
 * zone step and the split run through the same shared steps the screen runs.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const ZONES = '../../mobile/src/state/eventEditorZones';

type EditScope = 'occurrence' | 'series' | 'this_and_future';
interface Setting {
  editing: boolean;
  original: CalendarEvent | null;
  imported: ImportedEvent | null;
  isOccurrence: boolean;
  occurrence: string | null;
  initialScope: EditScope | null | undefined;
  editScope: EditScope;
  fieldsLocked: boolean;
  zoneAnswer: ZoneAnswer | null;
  zoneBaseline: string | null;
}
interface Values {
  calendars: readonly Calendar[];
  calendarId: string;
  rrule: string | null;
  allDay: boolean;
  deviceZone: string | null;
  fields: ClockFields;
  state: EventZoneState;
}
type Zones = { tzid: string | null; end_tzid: string | null };
type ZonesModule = {
  editorZoneFormOf: (setting: Setting, values: Values) => EventZoneForm | null;
  editorZoneView: (asked: EventZoneForm | null, heldBack: FieldClock | null) => EventZoneView;
  openedFields: (ev: CalendarEvent, seedFrom: string | null) => ClockFields;
  occurrenceEditTimes: (args: {
    series: CalendarEvent;
    original: CalendarEvent;
    slot: string;
    baseline: string | null;
    edited: { start: string; end: string };
    allDay: boolean;
    startClock: FieldClock;
  }) => { start: string; end: string };
  tailZonesOf: (saved: SavedZones | null) => Zones | null;
  withTailZones: <T extends { tzid?: string | null; end_tzid?: string | null }>(
    series: T,
    zones: Zones | null,
  ) => T;
};
const zones = async () => (await import(/* @vite-ignore */ ZONES)) as ZonesModule;

afterEach(() => {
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

/** A calendar Aperio writes to, with what it says of zones. */
const calendar = (facts: Record<string, unknown> = {}) =>
  ({
    id: 'cal-work',
    name: 'Arbeit',
    read_only: false,
    account_id: 'acc-caldav',
    recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
    ...facts,
  }) as unknown as Calendar;

/** Mondays at 09:00 in Berlin from 15 June 2026, one of them deleted. */
const SERIES = {
  id: 'ev-series',
  calendar_id: 'cal-work',
  title: 'Teamrunde',
  description: null,
  location: null,
  start: '2026-06-15T07:00:00.000Z',
  end: '2026-06-15T08:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-07-13T07:00:00.000Z'] },
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
/** Mondays all day from 15 June, on the device's days, without a zone. */
const DAYS = {
  ...SERIES,
  start: new Date(2026, 5, 15).toISOString(),
  end: new Date(2026, 5, 16).toISOString(),
  all_day: true,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
  tzid: null,
  end_tzid: null,
} as unknown as CalendarEvent;
/** Mondays at 09:00 in Berlin, ending on New York's clock (E7). */
const FLIGHT = { ...SERIES, end_tzid: 'America/New_York' } as unknown as CalendarEvent;
/** Monday 6 July 2026, 09:00 in Berlin; for DAYS the device's day. */
const JULY_6 = '2026-07-06T07:00:00.000Z';
const JULY_6_DAY = new Date(2026, 6, 6).toISOString();

/**
 * The phone's "Diesen und alle folgenden" opened on `series` at `slot`: a
 * switch of all-day or of the repeat and a start time typed, each as the
 * screen runs them, then the save's zone step and what the save writes: the
 * series a split starts, or the whole series where the slot is its first
 * occurrence.
 */
async function tailAt(series: CalendarEvent, slot: string, cal: Calendar) {
  const m = await zones();
  const setting: Setting = {
    editing: true,
    original: series,
    imported: null,
    isOccurrence: true,
    occurrence: slot,
    initialScope: 'this_and_future',
    editScope: 'this_and_future',
    fieldsLocked: false,
    zoneAnswer: null,
    zoneBaseline: null,
  };
  const seeded = m.openedFields(series, slot);
  const openedRule = series.recurrence?.rrule ?? null;
  let values: Values = {
    calendars: [cal],
    calendarId: cal.id,
    rrule: openedRule,
    allDay: series.all_day,
    deviceZone: deviceZoneName(),
    fields: seeded,
    state: openEventZones(openedZoneRow(series)),
  };
  const reference = openedZoneReference(seeded, openedRule);
  const asked = (change: Partial<Values> = {}) => {
    const form = m.editorZoneFormOf(setting, { ...values, ...change });
    if (form === null) throw new Error('held back');
    return form;
  };
  const now = () => {
    const form = asked();
    return { form, fields: onEdgeClocks(values.fields, edgeClocksOf(m.editorZoneView(form, null))) };
  };
  return {
    /** All-day or the repeat switched (H8), as `switchedTimes`. */
    switch(change: Partial<Pick<Values, 'allDay' | 'rrule'>>) {
      const { form, fields } = now();
      const switched = switchEdgeZones(form, zoneSituationOf(asked(change)), fields);
      values = {
        ...values,
        ...change,
        ...(switched === null ? { fields } : { state: switched.state, fields: switched.fields }),
      };
    },
    startTime(time: string) {
      values = { ...values, fields: changeClockField(now().fields, 'startTime', time) };
    },
    /** What the save writes: the series the split starts, or the whole
     *  series from its first occurrence, with the core's zones over the
     *  split's (`after`), and the split's alone (`before`). */
    save() {
      const { form, fields } = now();
      const rule: RuleFacts = {
        rrule: values.rrule ?? '',
        exceptions: series.recurrence?.exceptions ?? [],
        endsByDate: false,
        fromOccurrence: null,
      };
      const step = zoneSaveStep(
        form,
        zoneChangesOf({
          fields,
          reference,
          allDay: values.allDay,
          openedAllDay: series.all_day,
          rrule: values.rrule,
        }),
        fields,
        rule,
      );
      if (step.kind !== 'write') throw new Error(`no write: ${step.kind}`);
      const tailZones = m.tailZonesOf(step.saved);
      const startAt = fieldInstant(fields.start, fields.startClock);
      const endAt = fieldInstant(fields.end, fields.endClock);
      const start =
        values.allDay || startAt.kind !== 'at' ? slot : startAt.at;
      const end = values.allDay || endAt.kind !== 'at' ? slot : endAt.at;
      const plan = planSeriesSplit(series, slot, []);
      if (plan == null) throw new Error('no plan');
      // The whole series rewritten from its first occurrence reads the edit
      // against the series from the cut, as the screen does.
      const tailStart =
        plan.kind === 'whole'
          ? m.occurrenceEditTimes({
              series: seriesFromCut(series, plan, slot),
              original: series,
              slot,
              baseline: null,
              edited: { start, end },
              allDay: values.allDay,
              startClock: fields.startClock,
            }).start
          : start;
      const split = (zone: Zones | null) =>
        tailSeriesFor({
          master: series,
          cutoffIso: slot,
          plan,
          tail: { start: tailStart, all_day: values.allDay },
          opened: slot,
          rule: { form: values.rrule, opened: openedRule, touched: values.rrule !== openedRule },
          calendar: calendarZoneFacts(cal),
          ...(zone !== null ? { zone: zone.tzid } : {}),
          endsByDate: false,
          intoAnotherCalendar: false,
        });
      return {
        whole: plan.kind === 'whole',
        saved: tailZones,
        before: split(null),
        after: m.withTailZones(split(tailZones), tailZones),
      };
    },
  };
}

describe('the phone editor → the zones "Diesen und alle folgenden" writes are the core\'s (2g-3c)', () => {
  it("gives a tail without repeat that gets times this device's zone (E1)", async () => {
    deviceInBerlin();
    const form = await tailAt(DAYS, JULY_6_DAY, calendar());
    form.switch({ rrule: null });
    form.switch({ allDay: false });
    form.startTime('09:00');
    const { whole, before, after } = form.save();
    expect(whole).toBe(false);
    // The split alone wrote none: an all-day series given times.
    expect(before).toMatchObject({ recurrence: null, tzid: null, end_tzid: null });
    expect(after).toMatchObject({ recurrence: null, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it('gives a tail with its repeat that gets times the same zone', async () => {
    deviceInBerlin();
    const form = await tailAt(DAYS, JULY_6_DAY, calendar());
    form.switch({ allDay: false });
    form.startTime('09:00');
    const { after } = form.save();
    expect(after.recurrence?.rrule).toMatch(/^FREQ=WEEKLY/);
    expect(after).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it("keeps the series' own end zone in the tail (E7)", async () => {
    deviceInBerlin();
    const { saved, after } = (await tailAt(FLIGHT, JULY_6, calendar())).save();
    expect(saved).toEqual({ tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
    expect(after).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
  });

  it('writes the tail without a zone where its calendar keeps none, as the core says', async () => {
    deviceInBerlin();
    // A plugin's calendar that declares it stores no zones.
    const { before, after } = (await tailAt(FLIGHT, JULY_6, calendar({ time_zones: 'none' }))).save();
    // The split alone kept the series' zones.
    expect(before).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
    expect(after).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('writes no zone for a tail made all-day', async () => {
    deviceInBerlin();
    const form = await tailAt(FLIGHT, JULY_6, calendar());
    form.switch({ allDay: true });
    const { after } = form.save();
    expect(after).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('keeps both zones for a tail whose repeat is cleared while it stays timed (F2)', async () => {
    deviceInBerlin();
    const form = await tailAt(FLIGHT, JULY_6, calendar());
    form.switch({ rrule: null });
    const { after } = form.save();
    expect(after).toMatchObject({
      recurrence: null,
      tzid: 'Europe/Berlin',
      end_tzid: 'America/New_York',
    });
  });

  it("gives the series itself this device's zone at its first occurrence, without repeat and given times (E1)", async () => {
    deviceInBerlin();
    const form = await tailAt(DAYS, DAYS.start, calendar());
    form.switch({ rrule: null });
    form.switch({ allDay: false });
    form.startTime('09:00');
    const { whole, before, after } = form.save();
    expect(whole).toBe(true);
    expect(before).toMatchObject({ recurrence: null, tzid: null, end_tzid: null });
    expect(after).toMatchObject({ recurrence: null, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it('keeps the split\'s zones where the form is held back (the scope chosen in the form, until 2g-3e)', async () => {
    const { tailZonesOf, withTailZones } = await zones();
    const split = { recurrence: null, tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
    expect(tailZonesOf(null)).toBeNull();
    expect(withTailZones(split, null)).toBe(split);
    // Only the zones of what the core names, nothing else it carries.
    const saved = tailZonesOf({ tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' } as SavedZones);
    expect(Object.keys(saved ?? {})).toEqual(['tzid', 'end_tzid']);
  });
});
