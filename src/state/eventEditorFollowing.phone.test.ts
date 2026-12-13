import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  allDayWireEnd,
  calendarZoneFacts,
  changeClockField,
  cutRuleSetAt,
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  edgeClocksOf,
  fieldInstant,
  movedTailRule,
  notedRuleStart,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  ownRuleScope,
  planSeriesSplit,
  ruleFramesOf,
  ruleSetAtIn,
  seriesFromCut,
  seriesZoneOf,
  switchEdgeZones,
  tailSeriesFor,
  toIso,
  zoneChangesOf,
  zoneSaveStep,
  zoneSituationOf,
  type Calendar,
  type CalendarEvent,
  type ClockFieldKey,
  type ClockFields,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type FieldClock,
  type ImportedEvent,
  type RuleFacts,
  type RuleSetAt,
  type SavedZones,
  type SeriesFromOccurrence,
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
  seriesFromSlot: (args: {
    series: CalendarEvent;
    original: CalendarEvent;
    slot: string;
    baseline: string | null;
    allDay: boolean;
    startClock: FieldClock;
  }) => SeriesFromOccurrence;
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
 * switch of all-day or of the repeat and a field typed, each as the screen
 * runs them (a repeat changed notes the start it was set at in the rule's
 * frame, `RuleSetAt`, as `changeRecurrence`), then the save's zone step and
 * what the save writes: the series a split starts, or the whole series where
 * the slot is its first occurrence, with the rule moved as
 * `tailSeriesForEdit` moves it, from the start it was set at as that save
 * reads it (`cutSetAt`, 2g-3d). Its zones are read only, so nothing answers
 * and the occurrence's baseline stays where it opened.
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
  const calendarFacts = calendarZoneFacts(cal);
  let ruleSetAt: RuleSetAt | null = null;
  /** The rule's frame (`ruleFrames`): from the occurrence's place to the
   *  form's start. */
  const frame = (fields: ClockFields) =>
    ruleFramesOf({ scope: ownRuleScope(slot, slot), fields, allDay: values.allDay, ruleSetAt })
      ?.frame ?? null;
  /** The form's instants as the screen reads them (`formInstants`): an
   *  all-day form's from its days, its end exclusive. */
  const formInstants = (fields: ClockFields) => {
    if (values.allDay) {
      return {
        start: toIso(fields.start.date, fields.start.time, true),
        end: allDayWireEnd(fields.end.date),
      };
    }
    const at = (instant: ReturnType<typeof fieldInstant>) => (instant.kind === 'at' ? instant.at : null);
    return {
      start: at(fieldInstant(fields.start, fields.startClock)),
      end: at(fieldInstant(fields.end, fields.endClock)),
    };
  };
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
    /** All-day or the repeat switched (H8), as `switchedTimes`; a repeat
     *  changed notes the start it was set at, as `changeRecurrence`. */
    switch(change: Partial<Pick<Values, 'allDay' | 'rrule'>>) {
      const { form, fields } = now();
      if ('rrule' in change) ruleSetAt = notedRuleStart(frame(fields), ruleSetAt, slot, series.all_day);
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
    type(key: ClockFieldKey, value: string) {
      values = { ...values, fields: changeClockField(now().fields, key, value) };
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
      const { start, end } = formInstants(fields);
      if (start === null || end === null) throw new Error('no instants');
      const plan = planSeriesSplit(series, slot, []);
      if (plan == null) throw new Error('no plan');
      // The whole series rewritten from its first occurrence reads the edit
      // against the series from the cut, as the screen does, and the start
      // the rule was set at as that edit too (`cutSetAt`).
      const ruleSetAtHere = ruleSetAtIn(frame(fields), ruleSetAt);
      const fromCut = plan.kind === 'whole' ? seriesFromCut(series, plan, slot) : null;
      const cut =
        fromCut !== null
          ? m.seriesFromSlot({
              series: fromCut,
              original: series,
              slot,
              baseline: null,
              allDay: values.allDay,
              startClock: fields.startClock,
            })
          : null;
      const tailStart =
        fromCut !== null
          ? m.occurrenceEditTimes({
              series: fromCut,
              original: series,
              slot,
              baseline: null,
              edited: { start, end },
              allDay: values.allDay,
              startClock: fields.startClock,
            }).start
          : start;
      const setAt =
        cut !== null
          ? cutRuleSetAt(cut, ruleSetAtHere, ruleSetAt, Date.parse(end) - Date.parse(start))
          : ruleSetAtHere;
      // `tailSeriesForEdit`: the user's rule moves from the start it was
      // set at to the start written, on the series' zone (`seriesZone`).
      const split = (zone: Zones | null) => {
        let rule = values.rrule;
        const set = setAt !== null || rule !== openedRule;
        if (set && rule) {
          const moved = movedTailRule({
            rrule: rule,
            series: {
              tzid:
                values.allDay || !values.rrule?.trim()
                  ? seriesZoneOf(series)
                  : m.editorZoneView(form, null).ruleZone,
              all_day: series.all_day,
              endsByDate: false,
            },
            from: setAt ?? slot,
            opened: setAt ?? slot,
            tail: { start: tailStart, all_day: values.allDay },
            calendar: calendarFacts,
            ...(zone !== null ? { zone: zone.tzid } : {}),
          });
          if (moved.outcome !== 'shifted') throw new Error('the rule cannot move');
          rule = moved.rrule;
        }
        return tailSeriesFor({
          master: series,
          cutoffIso: slot,
          plan,
          tail: { start: tailStart, all_day: values.allDay },
          opened: slot,
          rule: { form: rule, opened: openedRule, touched: set },
          calendar: calendarFacts,
          ...(zone !== null ? { zone: zone.tzid } : {}),
          endsByDate: false,
          intoAnotherCalendar: false,
        });
      };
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

  it('computes the deletions and the end of a tail given times on the zone it gets (E1)', async () => {
    // On this machine's own zone, which is the device's here: typed times
    // stand on the device's clock, and the zone the tail gets is its zone.
    // Mondays all day until 10 August, 13 July deleted.
    const deleted = {
      ...DAYS,
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20260810',
        exceptions: [new Date(2026, 6, 13).toISOString()],
      },
    } as unknown as CalendarEvent;
    const form = await tailAt(deleted, JULY_6_DAY, calendar());
    form.switch({ allDay: false });
    form.startTime('09:00');
    const { after } = form.save();
    // 13 July and the last Monday at 09:00 on this device.
    expect(after.recurrence?.exceptions).toEqual([new Date(2026, 6, 13, 9).toISOString()]);
    const until = new Date(2026, 7, 10, 9).toISOString().replace(/[-:]|\.\d{3}/g, '');
    expect(after.recurrence?.rrule).toContain(`UNTIL=${until.slice(0, 13)}`);
  });

  it('notes a rule set at a start the clock skips on the day it shows, as the save moves it (2g-3d)', async () => {
    deviceInBerlin();
    const form = await tailAt(SERIES, JULY_6, calendar());
    // Sunday, 28 March 2027, 02:30: Berlin's clock skips it. The rule set
    // there names that Sunday, and stays on it once a time the clock has is
    // typed.
    form.type('startDate', '2027-03-28');
    form.startTime('02:30');
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=SU,WE' });
    form.startTime('04:00');
    const { after } = form.save();
    expect(after.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=SU,WE');
  });

  it('moves a rule set at the first occurrence from where it was set, as the series rewritten from there reads it (2g-3d)', async () => {
    deviceInBerlin();
    const form = await tailAt(SERIES, SERIES.start, calendar());
    // The start moved to Wednesday, 17 June, the rule set there, then the
    // start moved on to Thursday: the rule moves the one day since it was
    // set (`cutSetAt`), not the three since the cut on Monday. The tail's
    // zones are read only, so nothing answers and the harness's baseline
    // stays `null`, as the screen's.
    form.type('startDate', '2026-06-17');
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=WE,SA' });
    form.type('startDate', '2026-06-18');
    const { whole, after } = form.save();
    expect(whole).toBe(true);
    expect(after.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TH,SU');
  });

  it('moves a rule set while timed from its own day after "Ganztägig" went on (2g-3d)', async () => {
    // Mondays and Thursdays at 00:30 in Honolulu from 15 June until
    // 16 July: ten occurrences, each on the same day in every zone the
    // tests run in, and west of all of them. Set while timed, on 15 June;
    // made all-day and moved to Wednesday, 17 June: the rule moves two
    // days, and its end with it, so all ten stay, as the field showed. Read
    // over the cut as an all-day form's start, this device's midnight, the
    // start the rule was set at named the day before in Honolulu, and the
    // end lost the last Saturday. The end keeps the form the series had,
    // a UTC time (`keepingLength`); a calendar writes an all-day series'
    // end as its date (TODO: Google ungemessen).
    const hnlSeries = {
      ...SERIES,
      start: '2026-06-15T10:30:00.000Z',
      end: '2026-06-15T11:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TH;UNTIL=20260716T103000Z', exceptions: [] },
      tzid: 'Pacific/Honolulu',
      end_tzid: 'Pacific/Honolulu',
    } as unknown as CalendarEvent;
    const form = await tailAt(hnlSeries, hnlSeries.start, calendar());
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=MO,TH;UNTIL=20260716T103000Z' });
    form.switch({ allDay: true });
    form.type('startDate', '2026-06-17');
    form.type('endDate', '2026-06-17');
    const { whole, after } = form.save();
    expect(whole).toBe(true);
    expect(after.recurrence?.rrule).toMatch(/BYDAY=WE,SA/);
    expect(after.recurrence?.rrule).toMatch(/UNTIL=20260718/);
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
