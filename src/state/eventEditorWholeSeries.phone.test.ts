import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  answeredReference,
  answeredRuleSetAt,
  appliedAnswer,
  calendarZoneFacts,
  changeClockField,
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  edgeClocksOf,
  edgeWaitAnnouncement,
  exceptionsAtSeriesTime,
  fieldInstant,
  movedTailRule,
  nextZoneAnswer,
  notedRuleStart,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  pickEdgeZone,
  planSeriesSplit,
  ruleFramesOf,
  ruleSetAtIn,
  savedSeries,
  seriesAsAnswered,
  seriesClockChange,
  seriesDayKey,
  seriesRuleScope,
  seriesZoneOf,
  switchEdgeZones,
  tailSeriesFor,
  weekdayQuestion,
  zoneChangesOf,
  zonePickAnnouncement,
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
  type RuleFrames,
  type RuleSetAt,
  type SavedZones,
  type SeriesFromOccurrence,
  type TailSeries,
  type ZoneAnswer,
  type ZoneApplied,
  type ZoneEdge,
  type ZonePickStep,
} from '@aperio/shared';

import i18n from '../i18n';

/**
 * The whole series opened from one of its occurrences in the phone's event
 * editor (DESIGN-event-time-zone.md, 2g-3c), as the desktop since 2g-2c: the
 * fields stand on the occurrence, the core reads the rule against the
 * series' own start as the answers leave it (`FromOccurrence`), a pick moves
 * the occurrence as it moves the series and says it of the event, and the
 * save writes the series' own times, read against the occurrence where the
 * answers put it (`occurrenceEditTimes`), with the core's zones. The same
 * cases as the desktop's `EventDialog.zoneChoice.test.tsx` ("the whole series
 * opened from one of its occurrences"), except those of an occurrence the
 * provider changed, which the phone always opens as "Nur dieser Termin". On
 * the phone this form is the scope chosen in the form; it is tested here as
 * the series opened at the occurrence's slot with the scope "series", and
 * the switch to it in `eventEditorScope.phone.test.ts`. The phone's editor
 * screen cannot
 * be rendered here; a pick, an answer, a switch, a typed field and the save
 * run through the module and the same shared steps the screen runs, and the
 * save's write is worked out as the screen works it out.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const ZONES = '../../mobile/src/state/eventEditorZones';

type Translate = (key: string, values?: Record<string, unknown>) => string;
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
interface Setup {
  wholeSeries: boolean;
  fromOccurrence: { seriesStart: string; changed: boolean } | null;
}
type ZonesModule = {
  editorZoneSetup: (setting: Setting) => Setup;
  editorZoneFormOf: (setting: Setting, values: Values) => EventZoneForm;
  editorZoneView: (asked: EventZoneForm) => EventZoneView;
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
  editorRuleStartDay: (args: {
    editing: boolean;
    original: CalendarEvent | null;
    frames: RuleFrames | null;
    fields: ClockFields;
    allDay: boolean;
    zone: string | null;
  }) => string;
  pickSubject: (
    setup: Setup,
    shownKind: EventZoneView['kind'],
    applied: ZoneApplied,
    allDay: boolean,
  ) => { subject: 'series' | 'event'; ruleDay: string | null };
};
const zones = async () => (await import(/* @vite-ignore */ ZONES)) as ZonesModule;

const de = i18n.getFixedT('de') as unknown as Translate;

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

/** A calendar Aperio writes to. */
const WORK = {
  id: 'cal-work',
  name: 'Arbeit',
  read_only: false,
  account_id: 'acc-caldav',
  recurrence_capabilities: { ...DEFAULT_RECURRENCE_CAPABILITIES },
} as unknown as Calendar;

/** Mondays at 16:30 in Berlin since 6 July: 23:30 the same Monday in Tokyo,
 *  so nothing is asked; its winter occurrences stand an hour later there
 *  until they move with the series. */
const MONDAYS = {
  id: 'ev-mo',
  calendar_id: 'cal-work',
  title: 'Abendrunde',
  description: null,
  location: null,
  start: '2026-07-06T14:30:00.000Z',
  end: '2026-07-06T15:30:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
  tzid: 'Europe/Berlin',
  end_tzid: 'Europe/Berlin',
  color_label: null,
  reminders: [],
  attendees: [],
} as unknown as CalendarEvent;
/** Its Monday, 7 December, 16:30 in Berlin. */
const MONDAYS_DECEMBER = '2026-12-07T15:30:00.000Z';
/** Mondays and Thursdays at 21:00 in Berlin since 2 November: in Tokyo the
 *  series starts on a Tuesday, 05:00, and the weekday question is asked. */
const MO_TH = {
  ...MONDAYS,
  id: 'ev-mt',
  start: '2026-11-02T20:00:00.000Z',
  end: '2026-11-02T21:00:00.000Z',
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO,TH', exceptions: [] },
} as unknown as CalendarEvent;
/** Its Monday, 7 December: Tuesday, 05:00 in Tokyo. */
const MO_TH_DECEMBER = '2026-12-07T20:00:00.000Z';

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

/** What the save writes of the series, as the screen sends it. */
interface Written extends TailSeries {
  start: string;
  end: string;
  all_day: boolean;
  occurrence_shift_minutes: number | null;
}

/**
 * The phone's editor on the whole series `series`, opened at its occurrence
 * `slot`, as the screen holds it: its setting, its form values, the
 * exceptions an answer wrote, what the changes are measured against
 * (`answeredReference`) and the start a rule was set at (`RuleSetAt`: an
 * answer's, or where a repeat changed in the field, as `changeRecurrence`
 * notes it), each moved as `applyZoneApplied` moves them; a pick only where
 * the zone button opens the list (its `wait`); what a pick says
 * (`sayZonePick`), the rule's frame (`ruleFrames`), the repeat field's rule
 * (`shownRule`) and the day it derives what a rule leaves to its start from
 * (`ruleStartDay`), and what the save writes, worked out as the screen works
 * them out (2g-3d).
 */
async function wholeAt(series: CalendarEvent, slot: string) {
  const m = await zones();
  let setting: Setting = {
    editing: true,
    original: series,
    imported: null,
    isOccurrence: true,
    occurrence: slot,
    editScope: 'series',
    fieldsLocked: false,
    zoneAnswer: null,
    zoneBaseline: null,
  };
  const seeded = m.openedFields(series, slot);
  const openedRule = series.recurrence?.rrule ?? null;
  let values: Values = {
    calendars: [WORK],
    calendarId: WORK.id,
    rrule: openedRule,
    allDay: series.all_day,
    deviceZone: deviceZoneName(),
    fields: seeded,
    state: openEventZones(openedZoneRow(series)),
  };
  let exceptions: string[] | null = null;
  let reference = openedZoneReference(seeded, openedRule);
  let ruleSetAt: RuleSetAt | null = null;
  const said: string[] = [];
  const calendar = calendarZoneFacts(WORK);

  const asked = (change: Partial<Values> = {}) => m.editorZoneFormOf(setting, { ...values, ...change });
  const now = () => {
    const form = asked();
    const view = m.editorZoneView(form);
    return { form, view, fields: onEdgeClocks(values.fields, edgeClocksOf(view)) };
  };
  const ruleFacts = (): RuleFacts => ({
    rrule: values.rrule ?? '',
    exceptions: exceptions ?? series.recurrence?.exceptions ?? [],
    endsByDate: false,
    fromOccurrence: m.editorZoneSetup(setting).fromOccurrence,
  });
  const instants = (fields: ClockFields) => {
    const start = fieldInstant(fields.start, fields.startClock);
    const end = fieldInstant(fields.end, fields.endClock);
    if (start.kind !== 'at' || end.kind !== 'at') throw new Error('no instants');
    return { start: start.at, end: end.at };
  };
  /** The series and the start its save writes, read against the occurrence
   *  where the answers put it. */
  const seriesTimes = (fields: ClockFields) => {
    const base = seriesAsAnswered(series, setting.zoneAnswer, values.state.ruleClock);
    const times = m.occurrenceEditTimes({
      series: base,
      original: series,
      slot,
      baseline: setting.zoneBaseline,
      edited: instants(fields),
      allDay: values.allDay,
      startClock: fields.startClock,
    });
    return { base, times };
  };
  /** The zone the series' rule is read on, as the screen's `seriesZone`. */
  const ruleZone = (view: EventZoneView) =>
    values.allDay || !values.rrule?.trim() ? seriesZoneOf(series) : view.ruleZone;
  /** The rule's frame (`ruleFrames`): the series' own start, the form's
   *  start read as the start the edit of the occurrence gives it. */
  const frames = (fields: ClockFields) =>
    ruleFramesOf({
      scope: seriesRuleScope(
        m.seriesFromSlot({
          series: seriesAsAnswered(series, setting.zoneAnswer, values.state.ruleClock),
          original: series,
          slot,
          baseline: setting.zoneBaseline,
          allDay: values.allDay,
          startClock: fields.startClock,
        }),
      ),
      fields,
      allDay: values.allDay,
      ruleSetAt,
    });
  /** `applyZoneApplied`, with the frame the last render read
   *  (`ruleNowRef`). */
  const apply = (applied: ZoneApplied) => {
    const frame = frames(now().fields)?.frame ?? null;
    const allDay = values.allDay;
    values = {
      ...values,
      state: applied.state,
      fields: applied.fields,
      ...(applied.series === null ? {} : { rrule: applied.series.rrule }),
    };
    if (applied.series !== null) exceptions = applied.series.exceptions;
    reference = answeredReference(reference, applied);
    setting = {
      ...setting,
      zoneBaseline: applied.baselineStart ?? setting.zoneBaseline,
      ...(applied.answer === null
        ? {}
        : { zoneAnswer: nextZoneAnswer(setting.zoneAnswer, applied.answer) }),
    };
    if (applied.answer !== null) {
      ruleSetAt = answeredRuleSetAt(
        applied.answer.start,
        applied.fields,
        allDay,
        frame?.seriesFrame ?? false,
      );
    }
  };
  /** `sayZonePick`, on the form before the pick applied, as the screen's
   *  last render holds it. */
  const say = (
    edge: ZoneEdge,
    step: Extract<ZonePickStep, { kind: 'picked' }>,
    applied: ZoneApplied,
    rule: string | null,
  ) => {
    const after = applied.series?.rrule ?? rule;
    const shown = m.editorZoneView(
      asked({ rrule: after, state: applied.state, fields: applied.fields }),
    );
    const { subject, ruleDay } = m.pickSubject(
      m.editorZoneSetup(setting),
      shown.kind,
      applied,
      values.allDay,
    );
    said.push(
      zonePickAnnouncement({
        edge,
        subject,
        ruleDay,
        clock: shown[edge].clock,
        follower: step.follower,
        moves: step.moves,
        fields: applied.fields,
        startMoved: applied.startMoved,
        rewritten: after !== rule ? after : null,
        language: 'de',
        t: de,
      }),
    );
  };

  return {
    said,
    setup: () => m.editorZoneSetup(setting),
    view: () => now().view,
    fields: () => now().fields,
    /** What the zone button at `edge` says instead of opening the list. */
    wait(edge: ZoneEdge) {
      const { view } = now();
      const wait = view[edge].wait;
      return wait === null ? null : edgeWaitAnnouncement(edge, wait, de, view.start.unusable !== null);
    },
    /** A pick in the list at `edge`: applied at once, or the weekday
     *  question, whose answer then applies. The button opens the list only
     *  where its edge does not wait (138a). */
    pick(edge: ZoneEdge, zone: string) {
      const { form, view, fields } = now();
      if (view[edge].wait !== null) throw new Error(`the button waits: ${view[edge].wait}`);
      const rule = values.rrule;
      const step = pickEdgeZone(form, edge, { kind: 'zone', zone }, fields, ruleFacts());
      if (step.kind !== 'picked') throw new Error(`no pick: ${step.kind}`);
      if (step.applied !== null) {
        say(edge, step, step.applied, rule);
        apply(step.applied);
        return null;
      }
      const question = step.question;
      if (question === null) throw new Error('neither applied nor asked');
      return {
        text: weekdayQuestion({
          change: question.change,
          start: question.start,
          rrule: question.rrule,
          zone,
          language: 'de',
          t: de,
          ofSeries: question.occurrenceOf !== null,
        }),
        answer(which: 'rule' | 'now') {
          const applied = appliedAnswer(
            step.state,
            step.fields,
            which === 'rule' ? question.change.asRule : question.change.asNow,
            question,
          );
          if (applied === null) throw new Error('no answer applied');
          say(edge, step, applied, rule);
          apply(applied);
        },
      };
    },
    /** All-day or the repeat switched (H8), as `switchedTimes`. A repeat
     *  changed notes the start it was set at, as `changeRecurrence`: where
     *  the series' start stands as the fields read it (`ruleFrame`), or as
     *  noted while they hold no instant, else the slot it opened at. */
    switch(change: Partial<Pick<Values, 'allDay' | 'rrule'>>) {
      const { form, fields } = now();
      if ('rrule' in change) {
        ruleSetAt = notedRuleStart(frames(fields)?.frame ?? null, ruleSetAt, slot, series.all_day);
      }
      const switched = switchEdgeZones(form, zoneSituationOf(asked(change)), fields);
      values = {
        ...values,
        ...change,
        ...(switched === null ? { fields } : { state: switched.state, fields: switched.fields }),
      };
    },
    type(key: ClockFieldKey, value: string) {
      values = { ...values, fields: changeClockField(now().fields, key, value) };
    },
    /** The rule the repeat field shows (`shownRule`): moved from the
     *  series' start as the answers leave it, or from the start it was set
     *  at in that frame, to the start the save writes; unmoved while the
     *  fields name no start. */
    shownRule() {
      const { view, fields } = now();
      if (!values.rrule) return null;
      const frame = frames(fields)?.frame ?? null;
      if (frame === null) return values.rrule;
      const moved = movedTailRule({
        rrule: values.rrule,
        series: { tzid: ruleZone(view), all_day: series.all_day, endsByDate: false },
        from: frame.setAt ?? frame.from,
        opened: frame.setAt ?? frame.opened,
        tail: { start: frame.written, all_day: values.allDay },
        calendar,
      });
      return moved.outcome === 'shifted' ? moved.rrule : values.rrule;
    },
    /** The day the repeat field derives what a rule leaves to its start
     *  from (`ruleStartDay`). */
    ruleStartDay() {
      const { view, fields } = now();
      return m.editorRuleStartDay({
        editing: true,
        original: series,
        frames: frames(fields),
        fields,
        allDay: values.allDay,
        zone: ruleZone(view),
      });
    },
    /** The save's zone step. A weekday question comes back with its text and
     *  its answer, which applies, as the screen's alert; the save then runs
     *  again. */
    save():
      | { kind: 'ask'; text: ReturnType<typeof weekdayQuestion>; answer: (which: 'rule' | 'now') => void }
      | { kind: 'write'; written: Written } {
      const { form, view, fields } = now();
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
        ruleFacts(),
      );
      if (step.kind === 'ask') {
        const question = step.question;
        return {
          kind: 'ask',
          text: weekdayQuestion({
            change: question.change,
            start: question.start,
            rrule: question.rrule,
            zone: step.newZone,
            language: 'de',
            t: de,
            ofSeries: question.occurrenceOf !== null,
            atSave: true,
          }),
          answer(which) {
            const applied = appliedAnswer(
              step.state,
              fields,
              which === 'rule' ? question.change.asRule : question.change.asNow,
              question,
            );
            if (applied === null) throw new Error('no answer applied');
            apply(applied);
          },
        };
      }
      if (step.kind !== 'write') throw new Error(`no write: ${step.kind}`);
      return { kind: 'write', written: this.written(step.saved, view, fields) };
    },
    /** The series the save writes over: its times read against the
     *  occurrence, its rule and exceptions, the core's zones, and how far
     *  the answers moved every occurrence (95a). */
    written(saved: SavedZones, view: EventZoneView, fields: ClockFields): Written {
      const { base, times } = seriesTimes(fields);
      const allDay = values.allDay;
      const ruleSetAtHere = ruleSetAtIn(frames(fields)?.frame ?? null, ruleSetAt);
      const toSend = savedSeries(values.rrule, exceptions ?? series.recurrence?.exceptions, {
        tzid: saved.tzid,
        end_tzid: saved.end_tzid,
      });
      const rewritesFromStart =
        Date.parse(times.start) !== Date.parse(base.start) ||
        allDay !== base.all_day ||
        (ruleSetAtHere !== null && Date.parse(ruleSetAtHere) !== Date.parse(times.start));
      const ruleClock = values.state.ruleClock;
      const shift =
        ruleClock !== null && setting.zoneAnswer !== null && openedRule
          ? setting.zoneAnswer.movedMinutes
          : null;
      let write: TailSeries;
      if (rewritesFromStart && base.recurrence?.rrule) {
        const plan = planSeriesSplit(base, base.start, []);
        if (plan?.kind !== 'whole') throw new Error('no whole plan');
        let rule = values.rrule;
        const set = ruleSetAtHere !== null || rule !== openedRule;
        if (set && rule) {
          const moved = movedTailRule({
            rrule: rule,
            series: { tzid: ruleZone(view), all_day: base.all_day, endsByDate: false },
            from: ruleSetAtHere ?? base.start,
            opened: ruleSetAtHere ?? base.start,
            tail: { start: times.start, all_day: allDay },
            calendar,
            zone: toSend.tzid,
          });
          if (moved.outcome !== 'shifted') throw new Error('the rule cannot move');
          rule = moved.rrule;
        }
        write = {
          ...tailSeriesFor({
            master: base,
            cutoffIso: base.start,
            plan,
            tail: { start: times.start, all_day: allDay },
            opened: base.start,
            rule: { form: rule, opened: openedRule, touched: set },
            whole: true,
            calendar,
            zone: toSend.tzid,
            endsByDate: false,
            intoAnotherCalendar: false,
          }),
          tzid: toSend.tzid,
          end_tzid: toSend.end_tzid,
        };
      } else {
        write = {
          recurrence: exceptionsAtSeriesTime(
            toSend.recurrence,
            toSend.tzid,
            base.start,
            times.start,
            allDay || base.all_day,
          ),
          tzid: toSend.tzid,
          end_tzid: toSend.end_tzid,
        };
      }
      return {
        start: times.start,
        end: times.end,
        all_day: allDay,
        ...write,
        occurrence_shift_minutes:
          shift !== null && !allDay && !series.all_day && write.recurrence?.rrule ? shift : null,
      };
    },
  };
}
type Form = Awaited<ReturnType<typeof wholeAt>>;

/** The save's write, with any weekday question answered as `answer` says. */
function savedBy(form: Form, answer?: 'rule' | 'now'): Written {
  const step = form.save();
  if (step.kind === 'write') return step.written;
  if (answer === undefined) throw new Error('the save asked');
  step.answer(answer);
  const again = form.save();
  if (again.kind !== 'write') throw new Error('the save asked again');
  return again.written;
}
/** The weekdays a rule names (`BYDAY`). */
const days = (rrule: string | null) => /BYDAY=([^;]+)/.exec(rrule ?? '')?.[1] ?? null;

describe('the phone editor → the whole series opened from one of its occurrences (2g-3c)', () => {
  it("opens the list at once: the occurrence's own start is no changed start", async () => {
    deviceInBerlin();
    const form = await wholeAt(MONDAYS, MONDAYS_DECEMBER);
    expect(form.setup()).toMatchObject({ wholeSeries: true });
    expect(form.view().start).toMatchObject({ placement: 'picker', zone: 'Europe/Berlin' });
    expect(form.view().end.placement).toBe('picker');
    expect(form.wait('start')).toBeNull();
    expect(form.wait('end')).toBeNull();
  });

  it("moves the occurrence as the series moves, says it of the event, and saves the series' own start", async () => {
    deviceInBerlin();
    const form = await wholeAt(MONDAYS, MONDAYS_DECEMBER);
    expect(form.pick('start', 'Asia/Tokyo')).toBeNull();
    // Every Monday stands at 23:30 in Tokyo now, this one too.
    const fields = form.fields();
    expect(fields.startClock).toEqual({ kind: 'zone', tzid: 'Asia/Tokyo' });
    expect([fields.start.date, fields.start.time]).toEqual(['2026-12-07', '23:30']);
    expect(form.said).toHaveLength(1);
    expect(form.said[0]).toMatch(/Der Termin beginnt jetzt am Montag, 7\. Dezember, 23:30 auf dieser Uhr\.$/);
    expect(form.said[0]).not.toMatch(/Die Serie beginnt/);

    const sent = savedBy(form);
    const answer = changed(toTokyo(MONDAYS).asNow);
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
    const form = await wholeAt(MO_TH, MO_TH_DECEMBER);
    const question = form.pick('start', 'Asia/Tokyo');
    if (question === null) throw new Error('nothing asked');
    // The fields show 8 December: the start asked about is the series',
    // and says so, with its year.
    expect(question.text.message).toMatch(/fällt der Beginn der Serie auf Dienstag, 3\. November 2026, 05:00/);
    expect(question.text.message).not.toMatch(/8\. Dezember/);
  });

  it('"wie die Regel sagt" moves the occurrence to its Monday, and the save writes the answer once', async () => {
    deviceInBerlin();
    const form = await wholeAt(MO_TH, MO_TH_DECEMBER);
    form.pick('start', 'Asia/Tokyo')!.answer('rule');
    const fields = form.fields();
    expect([fields.start.date, fields.start.time]).toEqual(['2026-12-07', '05:00']);
    expect(form.said).toHaveLength(1);
    expect(form.said[0]).toMatch(/Der Termin beginnt jetzt am Montag, 7\. Dezember, 05:00 auf dieser Uhr\./);
    // The repeat field still says Mondays and Thursdays: the occurrence's
    // move is the answer's, not a new date.
    expect(days(form.shownRule())).toBe('MO,TH');

    const sent = savedBy(form);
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
    const form = await wholeAt(MO_TH, MO_TH_DECEMBER);
    form.pick('start', 'Asia/Tokyo')!.answer('now');
    const fields = form.fields();
    expect([fields.start.date, fields.start.time]).toEqual(['2026-12-08', '05:00']);
    expect(form.said).toHaveLength(1);
    expect(form.said[0]).not.toMatch(/beginnt jetzt/);
    expect(form.said[0]).toMatch(/Wiederholt sich jeden Dienstag und Freitag\.$/);

    const sent = savedBy(form);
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
    const form = await wholeAt(late, '2026-12-07T16:30:00.000Z');
    form.pick('start', 'Asia/Tokyo')!.answer('now');
    const fields = form.fields();
    expect([fields.start.date, fields.start.time]).toEqual(['2026-12-08', '00:30']);
    expect(days(form.shownRule())).toBe('TU,FR');

    const sent = savedBy(form);
    expect(sent.start).toBe(late.start);
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU,FR');
    expect(sent.tzid).toBe('Asia/Tokyo');
  });

  it("names the series' start at the save's question too, and saves the answer once (H9)", async () => {
    deviceInBerlin();
    const form = await wholeAt(MO_TH, MO_TH_DECEMBER);
    // A single asks nothing; repeating again on Mondays and Thursdays, the
    // save asks (H8, H9).
    form.switch({ rrule: null });
    expect(form.pick('start', 'Asia/Tokyo')).toBeNull();
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=MO,TH' });
    const step = form.save();
    if (step.kind !== 'ask') throw new Error('the save did not ask');
    expect(step.text.message).toMatch(/fällt der Beginn der Serie auf Dienstag, 3\. November 2026, 05:00/);
    step.answer('rule');
    const again = form.save();
    if (again.kind !== 'write') throw new Error('the save asked again');
    const sent = again.written;
    const answer = changed(toTokyo(MO_TH).asRule);
    expect(Date.parse(sent.start)).toBe(Date.parse(answer.start));
    expect(sent.recurrence?.rrule).toBe(answer.rrule);
    expect(sent.tzid).toBe('Asia/Tokyo');
  });

  it('opens the list again after an answer, and a date moved afterwards moves the series from the answer, once', async () => {
    deviceInBerlin();
    const form = await wholeAt(MO_TH, MO_TH_DECEMBER);
    form.pick('start', 'Asia/Tokyo')!.answer('rule');
    expect(form.wait('start')).toBeNull();
    // A week later on Tokyo's clock.
    form.type('startDate', '2026-12-14');
    const sent = savedBy(form);
    const answer = changed(toTokyo(MO_TH).asRule);
    expect(Date.parse(sent.start)).toBe(Date.parse(answer.start) + 7 * 86_400_000);
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO,TH');
    expect(sent.tzid).toBe('Asia/Tokyo');
    expect(sent.end_tzid).toBe('Asia/Tokyo');
  });

  it('writes an end chosen by itself where a new time rewrites the series from its start (E9, 198)', async () => {
    deviceInBerlin();
    const form = await wholeAt(MONDAYS, MONDAYS_DECEMBER);
    // The end alone on London: a pick there takes the start along, a pick
    // at the start then leaves it (E9). Mondays on both clocks: nothing is
    // asked.
    expect(form.pick('end', 'Europe/London')).toBeNull();
    expect(form.pick('start', 'Europe/Berlin')).toBeNull();
    expect(form.fields().endClock).toEqual({ kind: 'zone', tzid: 'Europe/London' });
    form.type('startTime', '17:00');
    const sent = savedBy(form);
    expect(sent.start).toBe('2026-07-06T15:00:00.000Z');
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/London');
  });

  it("asks to save a start changed before the choice first: the occurrence's own start counts", async () => {
    deviceInBerlin();
    const form = await wholeAt(MO_TH, MO_TH_DECEMBER);
    form.type('startDate', '2026-12-14');
    expect(form.wait('start')).toBe(
      'Zeitzone Beginn nicht geändert: Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.',
    );
  });

  it('says to put the start back first where this device cannot use the series\' zone, whose save is refused (R3)', async () => {
    deviceInBerlin();
    // A device whose Intl does not know the name, as older Android versions.
    const Real = Intl.DateTimeFormat;
    vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (
      locales?: string | string[],
      options?: Intl.DateTimeFormatOptions,
    ) {
      if (options?.timeZone === 'US/Arizona') {
        throw new RangeError('Invalid time zone specified: US/Arizona');
      }
      return new Real(locales, options);
    } as unknown as typeof Intl.DateTimeFormat);
    const form = await wholeAt(
      { ...MO_TH, id: 'ev-az', tzid: 'US/Arizona', end_tzid: 'US/Arizona' } as unknown as CalendarEvent,
      MO_TH_DECEMBER,
    );
    expect(form.view().start.unusable).toBe('US/Arizona');
    form.type('startDate', '2026-12-14');
    expect(form.wait('start')).toBe(
      'Zeitzone Beginn nicht geändert: Setze zuerst den Beginn zurück, wähle dann die Zeitzone und ändere den Beginn danach.',
    );
  });

  it("gives a series of days that gets times from an occurrence this device's zone (E1)", async () => {
    deviceInBerlin();
    // Mondays all day from 2 November, on the device's days.
    const days = {
      ...MONDAYS,
      id: 'ev-days',
      start: new Date(2026, 10, 2).toISOString(),
      end: new Date(2026, 10, 3).toISOString(),
      all_day: true,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: null,
      end_tzid: null,
    } as unknown as CalendarEvent;
    const form = await wholeAt(days, new Date(2026, 11, 7).toISOString());
    form.switch({ allDay: false });
    form.type('startTime', '09:00');
    const sent = savedBy(form);
    expect(sent.all_day).toBe(false);
    expect(sent.tzid).toBe('Europe/Berlin');
    expect(sent.end_tzid).toBe('Europe/Berlin');
  });
});

describe("the phone editor → what a pick says of the whole series opened from an occurrence (2g-3c)", () => {
  /** An answer that put the series onto Tokyo's clock, from Tuesday,
   *  3 November there. */
  const ANSWERED = {
    state: { ruleClock: { tzid: 'Asia/Tokyo' } },
    answer: { start: '2026-11-02T20:00:00.000Z' },
  } as unknown as ZoneApplied;
  const UNANSWERED = { state: { ruleClock: null }, answer: null } as unknown as ZoneApplied;
  const setup = (wholeSeries: boolean) =>
    ({ wholeSeries, fromOccurrence: null }) as Setup;

  it("says it of the event, with the day the answer starts the series on, read on the series' clock", async () => {
    const { pickSubject } = await zones();
    expect(pickSubject(setup(true), 'series', ANSWERED, false)).toEqual({
      subject: 'event',
      ruleDay: '2026-11-03',
    });
    expect(seriesDayKey('2026-11-02T20:00:00.000Z', 'Asia/Tokyo', false)).toBe('2026-11-03');
    // Without an answer the rule's days are read from the start field.
    expect(pickSubject(setup(true), 'series', UNANSWERED, false)).toEqual({
      subject: 'event',
      ruleDay: null,
    });
  });

  it("says it of the series on the series' own form, and of the event for one event", async () => {
    const { pickSubject } = await zones();
    expect(pickSubject(setup(false), 'series', ANSWERED, false)).toEqual({
      subject: 'series',
      ruleDay: null,
    });
    expect(pickSubject(setup(false), 'single', UNANSWERED, false)).toEqual({
      subject: 'event',
      ruleDay: null,
    });
  });
});

describe('the phone editor → the rule of the whole series opened from an occurrence, read in its frame (2g-3d)', () => {
  it("derives what a rule leaves to its start from the series' own start, not the occurrence's", async () => {
    deviceInBerlin();
    const form = await wholeAt(MONDAYS, MONDAYS_DECEMBER);
    // A monthly rule without a day names the series' day, 6 July, as the
    // save writes it; the fields show 7 December.
    expect(form.fields().start.date).toBe('2026-12-07');
    expect(form.ruleStartDay()).toBe('2026-07-06');
    // A day later moves the series a day later.
    form.type('startDate', '2026-12-08');
    expect(form.ruleStartDay()).toBe('2026-07-07');
  });

  it('reads the fields\' day where no scope frames the rule, as for a series that lost its rule (H15)', async () => {
    const { editorRuleStartDay, openedFields } = await zones();
    // The rule went on another device; the phone opened an old occurrence,
    // 7 December 00:30 in Berlin (the 6th in UTC), and its fields show the
    // series' own start, in July, on this device's clock. The editor frames
    // no rule for a row without one (`ruleFrames` in EventEditorModal), so
    // the frames are null here; this pins what the day is then.
    const gone = {
      ...MONDAYS,
      start: '2026-07-05T22:30:00.000Z',
      end: '2026-07-05T23:30:00.000Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    const slot = '2026-12-06T23:30:00.000Z';
    const fields = openedFields(gone, slot);
    expect(fields.start.date.startsWith('2026-07-')).toBe(true);
    expect(
      editorRuleStartDay({ editing: true, original: gone, frames: null, fields, allDay: false, zone: null }),
    ).toBe(fields.start.date);
  });

  it('moves the rule to the day a start the clock skips shows, and a rule set there stays on it', async () => {
    deviceInBerlin();
    const form = await wholeAt(MONDAYS, MONDAYS_DECEMBER);
    // Sunday, 28 March 2027, 02:30: Berlin's clock skips it.
    form.type('startDate', '2027-03-28');
    form.type('startTime', '02:30');
    expect(days(form.shownRule())).toBe('SU');
    // Set there, the rule is noted on that Sunday, as the series' start
    // the save would write for it.
    form.switch({ rrule: 'FREQ=WEEKLY;BYDAY=SU,WE' });
    expect(days(form.shownRule())).toBe('SU,WE');
    // A time the clock has leaves it on that Sunday.
    form.type('startTime', '04:00');
    expect(days(form.shownRule())).toBe('SU,WE');
    const sent = savedBy(form);
    expect(sent.recurrence?.rrule).toBe('FREQ=WEEKLY;BYDAY=SU,WE');
    expect(seriesDayKey(sent.start, 'Europe/Berlin', false)).toBe('2026-10-25');
  });
});
