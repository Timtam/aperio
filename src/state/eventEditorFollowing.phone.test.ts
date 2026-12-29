import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  allDayWireEnd,
  changeClockField,
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  editedRepeat,
  edgeClocksOf,
  fieldInstant,
  notedRuleStart,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  ownRuleScope,
  ruleFramesOf,
  ruleSetAtIn,
  seriesDayKey,
  switchEdgeZones,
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
  type SeriesFromOccurrence,
  type ZoneAnswer,
} from '@aperio/shared';

import { spelledAlike } from '../testing/saving';

/**
 * "Diesen und alle folgenden" in the phone's event editor sends the zones the core names
 * (DESIGN-event-time-zone.md, E1, E7, F2; 2g-3c) and the rule with the start it was set at, as
 * the desktop does. What becomes of the series is the core's (`cal_core::event_edit`). The
 * phone's editor screen cannot be rendered here; the switches and the save's zone step run
 * through the same shared steps the screen runs.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const ZONES = '../../mobile/src/state/eventEditorZones';

type EditScope = 'occurrence' | 'series' | 'this_and_future';
interface Setting {
  editing: boolean;
  original: CalendarEvent | null;
  imported: ImportedEvent | null;
  isOccurrence: boolean;
  occurrence: string | null;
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
type ZonesModule = {
  editorZoneFormOf: (setting: Setting, values: Values) => EventZoneForm;
  editorZoneView: (asked: EventZoneForm) => EventZoneView;
  openedFields: (ev: CalendarEvent, seedFrom: string | null) => ClockFields;
  seriesFromSlot: (args: {
    series: CalendarEvent;
    original: CalendarEvent;
    slot: string;
    baseline: string | null;
    allDay: boolean;
    startClock: FieldClock;
  }) => SeriesFromOccurrence;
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
 * The phone's "Diesen und alle folgenden" opened on `series` at `slot`: a switch of all-day or
 * of the repeat and a field typed, each as the screen runs them (a repeat changed notes the
 * start it was set at in the rule's frame, `RuleSetAt`, as `changeRecurrence`), then the save's
 * zone step and what the save sends. No zone is picked here, so nothing answers; a tail with a
 * zone picked (K8) is in eventEditorScope.phone.test.ts.
 */
async function tailAt(series: CalendarEvent, slot: string, cal: Calendar) {
  const m = await zones();
  const setting: Setting = {
    editing: true,
    original: series,
    imported: null,
    isOccurrence: true,
    occurrence: slot,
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
  const asked = (change: Partial<Values> = {}) => m.editorZoneFormOf(setting, { ...values, ...change });
  const now = () => {
    const form = asked();
    return { form, fields: onEdgeClocks(values.fields, edgeClocksOf(m.editorZoneView(form))) };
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
    /** What the save hands to the core. */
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
      const { start, end } = formInstants(fields);
      if (start === null || end === null) throw new Error('no instants');
      const { tzid, end_tzid } = step.saved;
      const repeat = editedRepeat({
        rrule: values.rrule,
        exceptions: null,
        ruleClock: values.state.ruleClock,
        zoneAnswer: null,
        zoneBaseline: null,
        setAt: ruleSetAtIn(frame(fields), ruleSetAt),
        ruleSetAt,
      });
      return spelledAlike({ start, end, tzid, end_tzid, repeat });
    },
  };
}

describe('the phone editor → the zones "Diesen und alle folgenden" sends are the core\'s (2g-3c)', () => {
  it("gives a tail without repeat that gets times this device's zone (E1)", async () => {
    deviceInBerlin();
    const form = await tailAt(DAYS, JULY_6_DAY, calendar());
    form.switch({ rrule: null });
    form.switch({ allDay: false });
    form.startTime('09:00');
    const sent = form.save();
    expect(sent.repeat.rrule).toBeNull();
    expect(sent).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it('gives a tail with its repeat that gets times the same zone', async () => {
    deviceInBerlin();
    const form = await tailAt(DAYS, JULY_6_DAY, calendar());
    form.switch({ allDay: false });
    form.startTime('09:00');
    const sent = form.save();
    expect(sent.repeat.rrule).toMatch(/^FREQ=WEEKLY/);
    expect(sent).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' });
  });

  it("keeps the series' own end zone in the tail (E7)", async () => {
    deviceInBerlin();
    const sent = (await tailAt(FLIGHT, JULY_6, calendar())).save();
    expect(sent).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
  });

  it('sends the tail without a zone where its calendar keeps none, as the core says', async () => {
    deviceInBerlin();
    // A plugin's calendar that declares it stores no zones.
    const sent = (await tailAt(FLIGHT, JULY_6, calendar({ time_zones: 'none' }))).save();
    expect(sent).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('sends no zone for a tail made all-day', async () => {
    deviceInBerlin();
    const form = await tailAt(FLIGHT, JULY_6, calendar());
    form.switch({ allDay: true });
    expect(form.save()).toMatchObject({ tzid: null, end_tzid: null });
  });

  it('keeps both zones for a tail whose repeat is cleared while it stays timed (F2)', async () => {
    deviceInBerlin();
    const form = await tailAt(FLIGHT, JULY_6, calendar());
    form.switch({ rrule: null });
    const sent = form.save();
    expect(sent.repeat.rrule).toBeNull();
    expect(sent).toMatchObject({ tzid: 'Europe/Berlin', end_tzid: 'America/New_York' });
  });

  it('notes a rule set at a start the clock skips on the day it shows (2g-3d)', async () => {
    deviceInBerlin();
    const form = await tailAt(SERIES, JULY_6, calendar());
    // Sunday, 28 March 2027, 02:30: Berlin's clock skips it. The rule set
    // there names that Sunday, which stays the start it was set at once a time
    // the clock has is typed.
    form.type('startDate', '2027-03-28');
    form.startTime('02:30');
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=SU,WE' });
    form.startTime('04:00');
    const { start, repeat } = form.save();
    expect(repeat.rrule).toBe('FREQ=WEEKLY;BYDAY=SU,WE');
    expect([start, repeat.set?.at].map((at) => at && seriesDayKey(at, 'Europe/Berlin', false))).toEqual([
      '2027-03-28',
      '2027-03-28',
    ]);
  });

  it('sends a rule set at the first occurrence with where it was set (2g-3d)', async () => {
    deviceInBerlin();
    const form = await tailAt(SERIES, SERIES.start, calendar());
    // The start moved to Wednesday, 17 June, the rule set there, then the
    // start moved on to Thursday: the core moves the rule the one day since it
    // was set, not the three since the cut on Monday.
    form.type('startDate', '2026-06-17');
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=WE,SA' });
    form.type('startDate', '2026-06-18');
    const { start, repeat } = form.save();
    expect(start).toBe('2026-06-18T07:00:00.000Z');
    expect(repeat).toMatchObject({
      rrule: 'FREQ=WEEKLY;BYDAY=WE,SA',
      set: { at: '2026-06-17T07:00:00.000Z', all_day: false },
    });
  });

  it('keeps the start a rule was set at while timed after "Ganztägig" went on (2g-3d)', async () => {
    // Mondays and Thursdays at 00:30 in Honolulu from 15 June, west of every zone the
    // tests run in. Read as an all-day form's start, this device's midnight, the start the
    // rule was set at would name the day before in Honolulu.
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
    const { repeat } = form.save();
    expect(repeat.set).toEqual({ at: hnlSeries.start, all_day: false });
  });
});
