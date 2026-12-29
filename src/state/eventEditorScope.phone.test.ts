import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  answeredReference,
  answeredRuleSetAt,
  answeredTail,
  appliedAnswer,
  buildRRule,
  calendarZoneFacts,
  changeClockField,
  cutRuleSetAt,
  DEFAULT_RECURRENCE_CAPABILITIES,
  deviceZoneName,
  edgeClocksOf,
  exceptionsAtSeriesTime,
  fieldInstant,
  formInstants,
  movedTailRule,
  nextZoneAnswer,
  notedRuleStart,
  onEdgeClocks,
  openEventZones,
  openedZoneReference,
  openedZoneRow,
  ownRuleScope,
  parseRRule,
  pickEdgeZone,
  planSeriesSplit,
  resolveAgainstDay,
  ruleFramesOf,
  ruleSetAtIn,
  savedSeries,
  seriesAsAnswered,
  seriesClockChange,
  seriesFromCut,
  seriesRuleScope,
  seriesZoneOf,
  switchEdgeZones,
  tailSeriesFor,
  weekdayQuestion,
  zoneChangesOf,
  zoneSaveStep,
  zoneScopeAnnouncement,
  scopeSwitchAnnouncement,
  zoneSituationOf,
  type Calendar,
  type CalendarEvent,
  type ClockFieldKey,
  type ClockFields,
  type EventZoneForm,
  type EventZoneState,
  type EventZoneView,
  type FieldClock,
  type FieldEndFacts,
  type Freq,
  type ImportedEvent,
  type ParsedRule,
  type RuleFacts,
  type RuleFrames,
  type RuleSetAt,
  type SeriesFromOccurrence,
  type TailSeries,
  type ZoneAnswer,
  type ZoneApplied,
  type ZoneEdge,
  type ZoneSaveStep,
  type ZoneUnanswered,
} from '@aperio/shared';

import i18n from '../i18n';

/**
 * "Anwenden auf" in the phone's event editor is a switch (2g-3e), as the
 * desktop's since 2g-2d (H8, H11, H12): opened at an occurrence with the
 * scope chosen in the form, the core moves the zones and the fields onto the
 * row and the clocks of the scope chosen; leaving the whole series or its
 * tail (K8) takes their answers back — the fields as shown before the
 * first, the rule, its deletions, the start it was set at, the answers and
 * what the save measures against — and one sentence says what changed. Under "Nur
 * dieser Termin" the repeat is a line to read, the series' rule (H14, H19),
 * and a rule changed under another scope is said not to apply there (H17).
 * The same cases as the desktop's `EventDialog.zoneChoice.test.tsx` ("the
 * scope chosen in the form is a switch"), except those of a half typed
 * field, which the phone's pickers never leave, of a row drawn before its series moved,
 * which the phone never opens (it opens the series itself at the slot), of
 * an occurrence its calendar changed, which the phone opens as "Nur dieser
 * Termin" without the field "Anwenden auf", of a series still loading,
 * which the phone never waits for, and of the private reminders that land
 * after a switch, which only the screen reads (here: the form still reads
 * as loaded, `touched`). The phone's
 * repeat field writes its weekdays from Monday on, whatever order they were
 * ticked in; the desktop's keeps that order. The phone's editor
 * screen cannot be rendered here; the switch, a pick, an answer, a switch
 * of all-day or the repeat, a typed field and the save run through the
 * module and the same shared steps the screen runs, and the save's write is
 * worked out as the screen works it out.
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
  onlyTheOccurrence: boolean;
  wholeSeries: boolean;
  fromOccurrence: { seriesStart: string; changed: boolean } | null;
}
type ZonesModule = {
  editorZoneSetup: (setting: Setting) => Setup;
  editorZoneFormOf: (setting: Setting, values: Values) => EventZoneForm;
  editorZoneView: (asked: EventZoneForm) => EventZoneView;
  editorScopeSwitch: (args: {
    setting: Setting;
    values: Values;
    shown: ClockFields;
    next: EditScope;
    unanswered: ZoneUnanswered | null;
    untouched: boolean;
  }) => {
    switched: ReturnType<typeof switchEdgeZones>;
    back: ZoneUnanswered | null;
    view: EventZoneView | null;
    setsTimes: boolean;
    repeatLeft: boolean;
  };
  editorRepeatLine: (setting: Setting, context: { t: Translate; language: string }) => string | null;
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

/** A calendar Aperio writes to, as the desktop's test has it. */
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
/** Its Thursday, 10 December: five weeks and three days after the series'
 *  first Monday. */
const MO_TH_THURSDAY = '2026-12-10T20:00:00.000Z';
/** A series without a zone, Sundays and Wednesdays at 23:30 UTC since
 *  Sunday 22 November: Monday 00:30 in Berlin. */
const UTC_SERIES = {
  ...MONDAYS,
  id: 'ev-utc',
  start: '2026-11-22T23:30:00.000Z',
  end: '2026-11-23T00:30:00.000Z',
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=SU,WE', exceptions: [] },
  tzid: null,
  end_tzid: null,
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

/** What the save of the whole series writes, as the screen sends it. */
interface Written extends TailSeries {
  start: string;
  end: string;
  all_day: boolean;
  occurrence_shift_minutes: number | null;
}
/** What the save of "Diesen und alle folgenden" writes: the series the
 *  split starts, or the whole series from its first occurrence (`whole`),
 *  with the start the rule was set at as the split reads it (`setAt`) and as
 *  that save reads it (`cutSetAt`). */
interface Split {
  whole: boolean;
  setAt: string | null;
  cutSetAt: string | null;
  /** The start written. */
  start: string;
  /** How far the answers moved the occurrences of a series rewritten from
   *  its first occurrence (95a), `null` where none moved it. */
  shift: number | null;
  written: TailSeries;
}

/**
 * The phone's editor on `series`, opened at its occurrence `slot` with the
 * scope chosen in the form ("Nur diesen Termin" first), as the screen holds
 * it: its setting, its form values, the exceptions an answer wrote, what
 * the changes are measured against (`answeredReference`), the start a rule
 * was set at (`RuleSetAt`), and the form as it stood before the first answer
 * (`ZoneUnanswered`, noted by `applyZoneApplied` while the scope is chosen
 * in the form). `scope` is the screen's `onScopeChange`: an untouched form
 * (its fields, kind, zones and rule as loaded) keeps its values, as the
 * module says (`setsTimes`), and what the switch says is kept (`said`). The rule's frame follows the scope as
 * the screen's `ruleFrames`, and so do the repeat field's rule (`shownRule`),
 * the day it derives what a rule leaves to its start from (`ruleStartDay`)
 * and the saves of the whole series and of "Diesen und alle folgenden".
 */
async function inForm(series: CalendarEvent, slot: string) {
  const m = await zones();
  let setting: Setting = {
    editing: true,
    original: series,
    imported: null,
    isOccurrence: true,
    occurrence: slot,
    editScope: 'occurrence',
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
  let unanswered: ZoneUnanswered | null = null;
  const said: string[] = [];
  const calendar = calendarZoneFacts(WORK);
  /** The form as the screen's `formNow` compares it with the one loaded. */
  const snapshot = () =>
    JSON.stringify({ fields: values.fields, allDay: values.allDay, zone: values.state, rrule: values.rrule });
  const loaded = snapshot();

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
  /** The series the whole series' save and its frame read against the
   *  occurrence where the answers put it. */
  const fromSlot = (base: CalendarEvent, fields: ClockFields) =>
    m.seriesFromSlot({
      series: base,
      original: series,
      slot,
      baseline: setting.zoneBaseline,
      allDay: values.allDay,
      startClock: fields.startClock,
    });
  /** The rule's frame for the scope as it stands (`ruleFrames`): "Diesen
   *  und alle folgenden" from the occurrence's place, the whole series from
   *  its own start as the answers leave it, none for "Nur diesen Termin". */
  const frames = (fields: ClockFields) => {
    const scope =
      setting.editScope === 'this_and_future'
        ? ownRuleScope(slot, slot)
        : setting.editScope === 'series'
          ? seriesRuleScope(fromSlot(seriesAsAnswered(series, setting.zoneAnswer, values.state.ruleClock), fields))
          : null;
    return ruleFramesOf({ scope, fields, allDay: values.allDay, ruleSetAt });
  };
  /** The zone the series' rule is read on, as the screen's `seriesZone`. */
  const ruleZone = (view: EventZoneView) =>
    m.editorZoneSetup(setting).onlyTheOccurrence || values.allDay || !values.rrule?.trim()
      ? seriesZoneOf(series)
      : view.ruleZone;
  /** `applyZoneApplied`, with what the last render read (`ruleNowRef`,
   *  `unansweredNowRef`). */
  const apply = (applied: ZoneApplied) => {
    const shown = now().fields;
    const frame = frames(shown)?.frame ?? null;
    const allDay = values.allDay;
    if (applied.answer !== null && unanswered === null) {
      unanswered = {
        fields: shown,
        rrule: values.rrule,
        exceptions,
        zoneAnswer: setting.zoneAnswer,
        zoneReference: reference,
        zoneBaseline: setting.zoneBaseline,
        ruleSetAt,
      };
    }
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
      ruleSetAt = answeredRuleSetAt(applied.answer.start, applied.fields, allDay, frame?.seriesFrame ?? false);
    }
  };
  /** The save's zone step: an answer the core applies without a question
   *  applies and the step runs again, as the screen's save does; a weekday
   *  question comes back with its text and its answer. */
  const zoneStep = (): { step: ZoneSaveStep; fields: ClockFields; view: EventZoneView } => {
    for (;;) {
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
      if (step.kind !== 'apply') return { step, fields, view };
      apply(step.applied);
    }
  };

  /** What the repeat field reads the end of a stored rule against
   *  (`endFacts`): the start the frame writes, or the one the rule is noted
   *  at, on the series' zone and kind as the scope saves it. "Nur dieser
   *  Termin" shows no field (H14). */
  const endFacts = (): FieldEndFacts => {
    const { view, fields } = now();
    const read = frames(fields);
    const noted = ruleSetAt !== null && read !== null ? read.noted : null;
    return {
      start: read?.frame?.written ?? noted ?? series.start,
      allDay: values.allDay,
      tzid: values.allDay ? view.start.zone : view.ruleZone,
      deviceZone: values.deviceZone,
    };
  };
  /** A change in the repeat field (`RecurrenceSelector`): the rule it shows,
   *  resolved against the day it derives what a rule leaves to its start
   *  from, changed, and written whole. */
  const field = (change: (rule: ParsedRule) => ParsedRule) => {
    const facts = endFacts();
    const rule = resolveAgainstDay(parseRRule(form.shownRule(), facts), form.ruleStartDay());
    form.switch({ rrule: buildRRule(change(rule), facts) });
  };

  const form = {
    said,
    setup: () => m.editorZoneSetup(setting),
    view: () => now().view,
    fields: () => now().fields,
    /** The fields as the form holds them, on the clocks they were written
     *  on (`times.fields`). */
    stored: () => values.fields,
    /** The form no longer stands as it loaded (`formNow`). */
    touched: () => snapshot() !== loaded,
    /** The deletions an answer wrote, `null` for the series' own. */
    exceptions: () => exceptions,
    ruleSetAt: () => ruleSetAt,
    /** The repeat's line under "Nur dieser Termin" (H14), `null` where the
     *  screen shows the repeat field. */
    repeatLine: () => m.editorRepeatLine(setting, { t: de, language: 'de' }),
    /** "Anwenden auf" set to `next`, as the screen's `onScopeChange`. */
    scope(next: EditScope) {
      if (next === setting.editScope) return;
      const { view, fields } = now();
      const { switched, back, view: after, setsTimes, repeatLeft } = m.editorScopeSwitch({
        setting,
        values,
        shown: fields,
        next,
        unanswered,
        untouched: snapshot() === loaded,
      });
      setting = { ...setting, editScope: next };
      if (switched === null || after === null) {
        const sentence = scopeSwitchAnnouncement(null, repeatLeft, de);
        if (sentence !== null) said.push(sentence);
        return;
      }
      if (setsTimes) {
        values = { ...values, state: switched.state, fields: switched.fields };
        if (back !== null) {
          exceptions = back.exceptions;
          reference = back.zoneReference;
          setting = { ...setting, zoneBaseline: back.zoneBaseline };
          unanswered = null;
        }
      }
      if (back !== null) {
        values = { ...values, rrule: back.rrule };
        setting = { ...setting, zoneAnswer: back.zoneAnswer };
        ruleSetAt = back.ruleSetAt;
      }
      const sentence = scopeSwitchAnnouncement(
        zoneScopeAnnouncement({
          view: after,
          switched,
          pickedIn: view.kind,
          timesBack: back !== null,
          allDay: values.allDay,
          fields: switched.fields,
          language: 'de',
          t: de,
        }),
        repeatLeft,
        de,
      );
      if (sentence !== null) said.push(sentence);
    },
    /** A pick in the list at `edge`: applied at once, or the weekday
     *  question, whose answer then applies. */
    pick(edge: ZoneEdge, zone: string) {
      const { form: asking, view, fields } = now();
      if (view[edge].wait !== null) throw new Error(`the button waits: ${view[edge].wait}`);
      const step = pickEdgeZone(asking, edge, { kind: 'zone', zone }, fields, ruleFacts());
      if (step.kind !== 'picked') throw new Error(`no pick: ${step.kind}`);
      if (step.applied !== null) {
        apply(step.applied);
        return null;
      }
      const question = step.question;
      if (question === null) throw new Error('neither applied nor asked');
      return {
        /** The question's sentence, as the screen's native alert says it. */
        message: weekdayQuestion({
          change: question.change,
          start: question.start,
          rrule: question.rrule,
          zone,
          language: 'de',
          t: de,
          ofSeries: question.occurrenceOf !== null,
        }).message,
        answer(which: 'rule' | 'now') {
          const applied = appliedAnswer(
            step.state,
            step.fields,
            which === 'rule' ? question.change.asRule : question.change.asNow,
            question,
          );
          if (applied === null) throw new Error('no answer applied');
          apply(applied);
        },
      };
    },
    /** All-day or the repeat switched (H8), as `switchedTimes`; a repeat
     *  changed notes the start it was set at, as `changeRecurrence`. */
    switch(change: Partial<Pick<Values, 'allDay' | 'rrule'>>) {
      const { form: asking, fields } = now();
      if ('rrule' in change) {
        ruleSetAt = notedRuleStart(frames(fields)?.frame ?? null, ruleSetAt, slot, series.all_day);
      }
      const switched = switchEdgeZones(asking, zoneSituationOf(asked(change)), fields);
      values = {
        ...values,
        ...change,
        ...(switched === null ? { fields } : { state: switched.state, fields: switched.fields }),
      };
    },
    /** A weekday ticked in the repeat field. */
    tick(day: string) {
      field((rule) => ({ ...rule, byDay: WEEK.filter((d) => d === day || rule.byDay.includes(d)) }));
    },
    /** A weekday unticked in the repeat field. */
    untick(day: string) {
      field((rule) => ({ ...rule, byDay: rule.byDay.filter((d) => d !== day) }));
    },
    /** "Alle wie viele" set in the repeat field. */
    every(interval: number) {
      field((rule) => ({ ...rule, interval }));
    },
    /** The repeat field's frequency chosen. */
    repeat(freq: Freq) {
      field((rule) => ({ ...rule, freq, byDay: freq === 'WEEKLY' ? rule.byDay : [] }));
    },
    type(key: ClockFieldKey, value: string) {
      values = { ...values, fields: changeClockField(now().fields, key, value) };
    },
    /** The rule the repeat field shows (`shownRule`). */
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
    /** The save's zone step as it stands, after any answer applied without
     *  a question. */
    saveStep: () => zoneStep().step,
    /** The weekday question the save of the whole series asks, `null`
     *  where it asks none. */
    saveQuestion() {
      const { step } = zoneStep();
      if (step.kind !== 'ask') return null;
      return weekdayQuestion({
        change: step.question.change,
        start: step.question.start,
        rrule: step.question.rrule,
        zone: step.newZone,
        language: 'de',
        t: de,
        ofSeries: step.question.occurrenceOf !== null,
        atSave: true,
      });
    },
    /** What the save of the whole series writes over it: its times read
     *  against the occurrence, its rule and exceptions, the core's zones,
     *  and how far the answers moved every occurrence (95a). */
    saveWhole(): Written {
      if (setting.editScope !== 'series') throw new Error('not the whole series');
      const { step, view, fields } = zoneStep();
      if (step.kind !== 'write') throw new Error(`no write: ${step.kind}`);
      const base = seriesAsAnswered(series, setting.zoneAnswer, values.state.ruleClock);
      const { start, end } = instants(fields);
      const times = m.occurrenceEditTimes({
        series: base,
        original: series,
        slot,
        baseline: setting.zoneBaseline,
        edited: { start, end },
        allDay: values.allDay,
        startClock: fields.startClock,
      });
      const allDay = values.allDay;
      const ruleSetAtHere = ruleSetAtIn(frames(fields)?.frame ?? null, ruleSetAt);
      const toSend = savedSeries(values.rrule, exceptions ?? series.recurrence?.exceptions, {
        tzid: step.saved.tzid,
        end_tzid: step.saved.end_tzid,
      });
      const rewritesFromStart =
        Date.parse(times.start) !== Date.parse(base.start) ||
        allDay !== base.all_day ||
        (ruleSetAtHere !== null && Date.parse(ruleSetAtHere) !== Date.parse(times.start));
      const shift =
        values.state.ruleClock !== null && setting.zoneAnswer !== null && openedRule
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
    /** What the save of "Diesen und alle folgenden" writes: the series a
     *  split starts, or the whole series from its first occurrence, with the
     *  rule moved as `tailSeriesForEdit` moves it, from the start it was set
     *  at as that save reads it (`cutSetAt`), and the core's zones over it. */
    saveTail(): Split {
      if (setting.editScope !== 'this_and_future') throw new Error('not "Diesen und alle folgenden"');
      const { step, view, fields } = zoneStep();
      if (step.kind !== 'write') throw new Error(`no write: ${step.kind}`);
      const zone = { tzid: step.saved.tzid, end_tzid: step.saved.end_tzid };
      const { start, end } = formInstants(fields, values.allDay);
      if (start === null || end === null) throw new Error('no instants');
      const plan = planSeriesSplit(series, slot, []);
      if (plan == null) throw new Error('no plan');
      const setAt = ruleSetAtIn(frames(fields)?.frame ?? null, ruleSetAt);
      // A zone picked here (K8): the tail as a series of its own on the
      // clock picked, rewritten from its start as a whole series is, as the
      // screen writes it (`answeredTail`).
      const answered = answeredTail({
        master: series,
        plan,
        cutoffIso: slot,
        rows: [],
        answer: setting.zoneAnswer,
        ruleClock: values.state.ruleClock,
        endsByDate: false,
      });
      if (answered !== undefined) {
        const base = answered.series;
        const whole = plan.kind === 'whole';
        const written = whole
          ? m.occurrenceEditTimes({
              series: base,
              original: series,
              slot,
              baseline: setting.zoneBaseline,
              edited: { start, end },
              allDay: values.allDay,
              startClock: fields.startClock,
            }).start
          : start;
        const cutSetAt = whole
          ? cutRuleSetAt(fromSlot(base, fields), setAt, ruleSetAt, Date.parse(end) - Date.parse(start))
          : setAt;
        let rule = values.rrule;
        const set = cutSetAt !== null || rule !== openedRule;
        if (set && rule) {
          const moved = movedTailRule({
            rrule: rule,
            series: { tzid: ruleZone(view), all_day: base.all_day, endsByDate: false },
            from: cutSetAt ?? base.start,
            opened: cutSetAt ?? base.start,
            tail: { start: written, all_day: values.allDay },
            calendar,
            zone: zone.tzid,
          });
          if (moved.outcome !== 'shifted') throw new Error('the rule cannot move');
          rule = moved.rrule;
        }
        return {
          whole,
          setAt,
          cutSetAt,
          start: written,
          shift: whole && setting.zoneAnswer !== null ? setting.zoneAnswer.movedMinutes : null,
          written: {
            ...tailSeriesFor({
              master: base,
              cutoffIso: base.start,
              plan: answered.plan,
              tail: { start: written, all_day: values.allDay },
              opened: base.start,
              rule: { form: rule, opened: openedRule, touched: set },
              whole: true,
              calendar,
              zone: zone.tzid,
              endsByDate: false,
              intoAnotherCalendar: false,
            }),
            ...zone,
          },
        };
      }
      const fromCut = plan.kind === 'whole' ? seriesFromCut(series, plan, slot) : null;
      const cut = fromCut !== null ? fromSlot(fromCut, fields) : null;
      const tailStart =
        fromCut !== null
          ? m.occurrenceEditTimes({
              series: fromCut,
              original: series,
              slot,
              baseline: setting.zoneBaseline,
              edited: { start, end },
              allDay: values.allDay,
              startClock: fields.startClock,
            }).start
          : start;
      const cutSetAt =
        cut !== null ? cutRuleSetAt(cut, setAt, ruleSetAt, Date.parse(end) - Date.parse(start)) : setAt;
      let rule = values.rrule;
      const set = cutSetAt !== null || rule !== openedRule;
      if (set && rule) {
        const moved = movedTailRule({
          rrule: rule,
          series: { tzid: ruleZone(view), all_day: series.all_day, endsByDate: false },
          from: cutSetAt ?? slot,
          opened: cutSetAt ?? slot,
          tail: { start: tailStart, all_day: values.allDay },
          calendar,
          zone: zone.tzid,
        });
        if (moved.outcome !== 'shifted') throw new Error('the rule cannot move');
        rule = moved.rrule;
      }
      return {
        whole: plan.kind === 'whole',
        setAt,
        cutSetAt,
        start: tailStart,
        shift: null,
        written: {
          ...tailSeriesFor({
            master: series,
            cutoffIso: slot,
            plan,
            tail: { start: tailStart, all_day: values.allDay },
            opened: slot,
            rule: { form: rule, opened: openedRule, touched: set },
            calendar,
            zone: zone.tzid,
            endsByDate: false,
            intoAnotherCalendar: false,
          }),
          ...zone,
        },
      };
    },
  };
  return form;
}
type Form = Awaited<ReturnType<typeof inForm>>;

/** The instants a timed form's fields name. */
function instants(fields: ClockFields) {
  const start = fieldInstant(fields.start, fields.startClock);
  const end = fieldInstant(fields.end, fields.endClock);
  if (start.kind !== 'at' || end.kind !== 'at') throw new Error('no instants');
  return { start: start.at, end: end.at };
}
/** The weekdays as the phone's repeat field lists them. */
const WEEK = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'];
/** The weekdays a rule names (`BYDAY`), in the order it names them. */
const days = (rrule: string | null | undefined) => /BYDAY=([^;]+)/.exec(rrule ?? '')?.[1] ?? null;
/** The start date and time the fields show. */
const startShown = (form: Form) => {
  const { start } = form.fields();
  return [start.date, start.time];
};

/** Every Monday from 7 December on Tokyo's clock, picked for the whole
 *  series and written without a question. */
async function mondaysOnTokyo() {
  const form = await inForm(MONDAYS, MONDAYS_DECEMBER);
  form.scope('series');
  expect(form.pick('start', 'Asia/Tokyo')).toBeNull();
  expect(startShown(form)).toEqual(['2026-12-07', '23:30']);
  form.said.length = 0;
  return form;
}
/** Mondays and Thursdays on Tokyo's clock, answered "wo die Termine jetzt
 *  liegen": Tuesdays and Fridays. */
async function moThOnTokyo() {
  const form = await inForm(MO_TH, MO_TH_DECEMBER);
  form.scope('series');
  const question = form.pick('start', 'Asia/Tokyo');
  if (question === null) throw new Error('nothing asked');
  question.answer('now');
  expect(days(form.shownRule())).toBe('TU,FR');
  form.said.length = 0;
  return form;
}

describe('the phone editor → the scope chosen in the form is a switch (2g-3e, H8, H11, H12)', () => {
  it('takes the answers back for "Diesen und alle folgenden", keeps the pick there, and says so once (H11, H12, K8)', async () => {
    deviceInBerlin();
    const form = await mondaysOnTokyo();
    form.scope('this_and_future');
    // The tail picks as a series of its own (K8): the pick applies there,
    // and the times before the answer stand on its clock. The zone stays,
    // so only the answers are named.
    expect(startShown(form)).toEqual(['2026-12-08', '00:30']);
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: 'Asia/Tokyo' });
    expect(form.said).toEqual([
      'Die Antworten zur Zeitzone gelten hier nicht; ' +
        'die Zeiten stehen wieder wie vorher: Dienstag, 8. Dezember, 00:30 bis 01:30.',
    ]);
  });

  it('keeps the pick through the tail and back at the whole series, and the save answers it once (H11, K8)', async () => {
    deviceInBerlin();
    const form = await mondaysOnTokyo();
    form.scope('this_and_future');
    form.said.length = 0;
    form.scope('series');
    expect(form.view().start.zone).toBe('Asia/Tokyo');
    // The occurrence where it stands, on Tokyo's clock: the answer that
    // moved it is gone. The tail answered nothing, and the clock stays:
    // nothing is said.
    expect(startShown(form)).toEqual(['2026-12-08', '00:30']);
    expect(form.said).toEqual([]);
    // No "Ohne neue Zeitzone speichern?": the save answers the pick again.
    const sent = form.saveWhole();
    expect(sent.start).toBe('2026-07-06T14:30:00.000Z');
    expect(sent.tzid).toBe('Asia/Tokyo');
    // The answer counts once, not twice.
    expect(sent.occurrence_shift_minutes).toBe(changed(toTokyo(MONDAYS).asNow).movedMinutes);
  });

  it('takes the answers back for "Nur diesen Termin", and says why the pick does not apply (H11, H13)', async () => {
    deviceInBerlin();
    const form = await mondaysOnTokyo();
    form.scope('occurrence');
    expect(startShown(form)).toEqual(['2026-12-07', '16:30']);
    expect(form.said).toEqual([
      'Zeitzone Beginn und Ende: Berlin. Die Antworten zur Zeitzone gelten hier nicht; ' +
        'die Zeiten stehen wieder wie vorher: Montag, 7. Dezember, 16:30 bis 17:30. ' +
        'Die gewählte Zeitzone Tokyo gilt hier nicht. ' +
        'Dieser Kalender speichert für einen einzelnen Termin keine eigene Zeitzone.',
    ]);
  });

  it('notes the form again for a second round of answers (H11)', async () => {
    deviceInBerlin();
    const form = await mondaysOnTokyo();
    form.scope('this_and_future');
    // Ending later once the answers are taken back, then answered again:
    // 18:30 in Berlin, typed on Tokyo's clock, which the tail keeps (K8).
    form.type('endTime', '02:30');
    form.scope('series');
    expect(form.pick('start', 'America/New_York')).toBeNull();
    form.said.length = 0;
    form.scope('this_and_future');
    // The second answer is taken back too, to the form as it stood before
    // it, not before the first. New York leaves the occurrence where it
    // was, so the times alone would not tell.
    expect(form.ruleSetAt()).toBeNull();
    expect(form.exceptions()).toBeNull();
    expect(form.fields().endClock).toEqual({ kind: 'zone', tzid: 'America/New_York' });
    expect(form.fields().end.time).toBe('12:30');
    expect(form.said).toEqual([
      'Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: ' +
        'Montag, 7. Dezember, 10:30 bis 12:30.',
    ]);
  });

  it('puts the rule back, and the save asks the weekday question again (H11)', async () => {
    deviceInBerlin();
    const form = await moThOnTokyo();
    form.scope('this_and_future');
    expect(days(form.shownRule())).toBe('MO,TH');
    form.scope('series');
    expect(days(form.shownRule())).toBe('MO,TH');
    // Asked about the series' own start as stored: the answer is gone.
    expect(form.saveQuestion()?.message).toMatch(
      /fällt der Beginn der Serie auf Dienstag, 3\. November 2026, 05:00/,
    );
  });

  it('gives an all-day form its days back, as shown before the answer (H11)', async () => {
    deviceInBerlin();
    const form = await moThOnTokyo();
    form.switch({ allDay: true });
    expect(form.fields().start.date).toBe('2026-12-08');
    form.scope('this_and_future');
    expect(form.fields().start.date).toBe('2026-12-07');
    expect(form.said).toHaveLength(1);
    expect(form.said[0]).toMatch(
      /^Die Antworten zur Zeitzone gelten hier nicht; die Tage stehen wieder wie vorher: Montag, 7\. Dezember\.$/,
    );
  });

  it('leaves an untouched form untouched, read on the clocks of the scope chosen', async () => {
    deviceInBerlin();
    // A series without a zone: its occurrence alone stands on this device's
    // clock, the whole series and "Diesen und alle folgenden" on UTC.
    const form = await inForm(UTC_SERIES, '2026-11-25T23:30:00.000Z');
    const opened = form.fields();
    const stored = form.stored();
    // On this machine's clock, whatever zone the run gives it.
    expect(opened.startClock).toEqual({ kind: 'device' });
    form.scope('series');
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: null });
    expect(startShown(form)).toEqual(['2026-11-25', '23:30']);
    expect(instants(form.fields())).toEqual(instants(opened));
    form.scope('this_and_future');
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: null });
    expect(startShown(form)).toEqual(['2026-11-25', '23:30']);
    form.scope('occurrence');
    expect(form.fields()).toEqual(opened);
    // Nothing written: the form still reads as it loaded, so the private
    // reminders that land later move its baseline, and "Einladung senden"
    // sends without saving first.
    expect(form.stored()).toBe(stored);
    expect(form.touched()).toBe(false);
  });

  it("moves a touched form's fields onto the clocks of the scope chosen", async () => {
    deviceInBerlin();
    // A series without a zone: its occurrence alone stands on this device's
    // clock, the whole series on UTC.
    const form = await inForm(UTC_SERIES, '2026-11-25T23:30:00.000Z');
    // An hour longer.
    const { end } = form.fields();
    form.type('endTime', `${String((Number(end.time.slice(0, 2)) + 1) % 24).padStart(2, '0')}${end.time.slice(2)}`);
    expect(form.stored().startClock).toEqual({ kind: 'device' });
    const before = instants(form.fields());
    form.scope('series');
    // The switch writes the fields on the series' clock, at the same
    // instants.
    expect(form.stored().startClock).toEqual({ kind: 'zone', tzid: null });
    expect(instants(form.fields())).toEqual(before);
    expect(form.touched()).toBe(true);
  });
  it('puts the deletions back, and the save moves them once (H11)', async () => {
    deviceInBerlin();
    // 14 December deleted: on Tokyo's clock the answer moves it with its
    // Monday.
    const deleted = {
      ...MONDAYS,
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: ['2026-12-14T15:30:00.000Z'] },
    } as unknown as CalendarEvent;
    const onTokyo = async () => {
      const form = await inForm(deleted, MONDAYS_DECEMBER);
      form.scope('series');
      expect(form.pick('start', 'Asia/Tokyo')).toBeNull();
      expect(form.exceptions()).not.toBeNull();
      form.scope('this_and_future');
      // The series' own deletions again.
      expect(form.exceptions()).toBeNull();
      form.scope('series');
      return form;
    };
    const answer = changed(toTokyo(deleted).asNow);
    expect(answer.exceptions.map((at) => new Date(at).toISOString())).toEqual(['2026-12-14T14:30:00.000Z']);
    expect((await onTokyo()).saveWhole().recurrence?.exceptions).toEqual(answer.exceptions);
    // Berlin picked again instead: the deletion stays where it is stored.
    const back = await onTokyo();
    expect(back.pick('start', 'Europe/Berlin')).toBeNull();
    expect(back.saveWhole().recurrence?.exceptions).toEqual(['2026-12-14T15:30:00.000Z']);
  });

  it('puts the start the rule was set at back: the tail keeps its days (H11)', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_DECEMBER);
    form.scope('series');
    // The series' start stays a Monday in Tokyo: Sunday evening in Berlin.
    form.pick('start', 'Asia/Tokyo')!.answer('rule');
    expect(form.ruleSetAt()).not.toBeNull();
    form.scope('this_and_future');
    expect(form.ruleSetAt()).toBeNull();
    expect(days(form.shownRule())).toBe('MO,TH');
  });

  it('keeps the days of a rule set for the whole series at "Diesen und alle folgenden", and writes them', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('series');
    form.tick('FR');
    expect(days(form.shownRule())).toBe('MO,TH,FR');
    // Read from the occurrence, not moved by the days between the series'
    // start and it.
    form.scope('this_and_future');
    expect(days(form.shownRule())).toBe('MO,TH,FR');
    const split = form.saveTail();
    expect(split.whole).toBe(false);
    expect(days(split.written.recurrence?.rrule)).toBe('MO,TH,FR');
  });

  it('keeps the days of a rule set at "Diesen und alle folgenden" for the whole series, and writes them', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('this_and_future');
    form.tick('FR');
    expect(days(form.shownRule())).toBe('MO,TH,FR');
    form.scope('series');
    expect(days(form.shownRule())).toBe('MO,TH,FR');
    expect(days(form.saveWhole().recurrence?.rrule)).toBe('MO,TH,FR');
  });

  it('keeps the start a rule was set at across "Nur diesen Termin", and writes it', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('this_and_future');
    // A day later, the rule moves with the date: Tuesdays and Fridays.
    // Wednesdays added there are set at Friday 11 December.
    form.type('startDate', '2026-12-11');
    expect(days(form.shownRule())).toBe('TU,FR');
    form.tick('WE');
    expect(days(form.shownRule())).toBe('TU,WE,FR');
    // "Nur diesen Termin" writes no rule and keeps the start it was set at,
    // also once the date moved on to Saturday.
    form.scope('occurrence');
    form.type('startDate', '2026-12-12');
    expect(days(form.shownRule())).toBe('TU,WE,FR');
    // Back at "Diesen und alle folgenden", it moves the one day the date
    // moved since: Wednesdays, Thursdays and Saturdays.
    form.scope('this_and_future');
    expect(days(form.shownRule())).toBe('WE,TH,SA');
    expect(days(form.saveTail().written.recurrence?.rrule)).toBe('WE,TH,SA');
  });

  it("reads a month day the rule leaves to its start at the series' start for the whole series", async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('series');
    // Monthly from Thursday 10 December, for the whole series: it starts on
    // Monday 2 November, so it repeats on the 2nd.
    form.repeat('MONTHLY');
    expect(form.ruleStartDay()).toBe('2026-11-02');
    form.every(2);
    expect(form.ruleStartDay()).toBe('2026-11-02');
    const sent = form.saveWhole();
    expect(sent.start).toBe(MO_TH.start);
    expect(sent.recurrence?.rrule).toMatch(/(^|;)BYMONTHDAY=2(;|$)/);
  });

  it('reads a month day set for the whole series at the occurrence under "Diesen und alle folgenden"', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('series');
    form.repeat('MONTHLY');
    expect(form.ruleStartDay()).toBe('2026-11-02');
    // The tail reads the rule from the occurrence, the 10th.
    form.scope('this_and_future');
    expect(form.ruleStartDay()).toBe('2026-12-10');
    form.every(2);
    expect(form.saveTail().written.recurrence?.rrule).toMatch(/(^|;)BYMONTHDAY=10(;|$)/);
  });

  it('moves a rule by the days the date moved since it was set, also after a switch', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('series');
    form.tick('FR');
    // A day later: Tuesdays, Fridays and Saturdays.
    form.type('startDate', '2026-12-11');
    expect(days(form.shownRule())).toBe('TU,FR,SA');
    form.scope('this_and_future');
    expect(days(form.shownRule())).toBe('TU,FR,SA');
    form.scope('series');
    expect(days(form.shownRule())).toBe('TU,FR,SA');
  });

  it("saves the tail on the zone picked for the series where this device cannot use the series' own (26a, H11, K8)", async () => {
    deviceInBerlin();
    // This device cannot use US/Arizona: a save there that changed the
    // times would be refused (26a). The pick stays at the tail and applies
    // there, so nothing is refused. (Since K8 every scope that takes the
    // answers back keeps a usable pick, so measuring against the form before
    // the answers no longer shows in a refusal.)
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
    const form = await inForm(arizona, '2026-12-07T13:00:00.000Z');
    form.scope('series');
    // Every Monday at 15:00 in Berlin: this one an hour later.
    expect(form.pick('start', 'Europe/Berlin')).toBeNull();
    expect(form.fields().start.time).toBe('15:00');
    // The tail keeps the pick (K8): the time before the answer, on Berlin's
    // clock.
    form.scope('this_and_future');
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: 'Europe/Berlin' });
    expect(form.fields().start.time).toBe('14:00');
    expect(form.saveStep().kind).toBe('write');
  });

  it('says the times back on the clock the rule brought back puts them on (H11, H12, K8)', async () => {
    deviceInBerlin();
    // A series without a zone stands on UTC; with its repeat switched off
    // after the answer, the rule comes back, and the tail stands on the
    // zone picked for the series as a series of its own.
    const form = await inForm(UTC_SERIES, '2026-11-25T23:30:00.000Z');
    form.scope('series');
    form.pick('start', 'Asia/Tokyo')!.answer('now');
    form.repeat('NONE');
    form.said.length = 0;
    form.scope('this_and_future');
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: 'Asia/Tokyo' });
    expect(form.fields().start.time).toBe('08:30');
    expect(form.said).toEqual([
      'Die Antworten zur Zeitzone gelten hier nicht; ' +
        'die Zeiten stehen wieder wie vorher: Donnerstag, 26. November, 08:30 bis 09:30.',
    ]);
  });

  it('takes back every answer, to the form before the first (H11)', async () => {
    deviceInBerlin();
    const form = await mondaysOnTokyo();
    // A second answer: every Monday at the series' time on New York's
    // clock, still a Monday.
    expect(form.pick('start', 'America/New_York')).toBeNull();
    expect(form.fields().start.time).toBe('10:30');
    // The form before the first answer, on the clock picked last (K8):
    // Monday 16:30 in Berlin.
    form.scope('this_and_future');
    expect(startShown(form)).toEqual(['2026-12-07', '10:30']);
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: 'America/New_York' });
  });
});

describe('the phone editor → "Diesen und alle folgenden" chosen in the form at the first occurrence (2g-3e)', () => {
  /** Mondays at 10:00 in New York from 2 March 2026, ten of them: New York
   *  moves its clocks on 8 March, Berlin on 29 March, so in the weeks
   *  between the two clocks stand an hour closer. */
  const NY_MONDAYS = {
    ...MONDAYS,
    id: 'ev-ny',
    start: '2026-03-02T15:00:00.000Z',
    end: '2026-03-02T16:00:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20260504T140000Z', exceptions: [] },
    tzid: 'America/New_York',
    end_tzid: 'America/New_York',
  } as unknown as CalendarEvent;

  it("stands on the series' clock, so the start a rule was set at comes back as noted, and the save writes the rule the field shows", async () => {
    deviceInBerlin();
    const form = await inForm(NY_MONDAYS, NY_MONDAYS.start);
    form.scope('this_and_future');
    // The fields stand on New York's clock, not on this device's.
    expect(form.fields().startClock).toEqual({ kind: 'zone', tzid: 'America/New_York' });
    expect(startShown(form)).toEqual(['2026-03-02', '10:00']);
    // A week later at the same time on that clock, past New York's change
    // and before Berlin's; Fridays set there while timed, then all-day.
    form.type('startDate', '2026-03-09');
    form.tick('FR');
    expect(form.ruleSetAt()).toMatchObject({ at: '2026-03-09T14:00:00.000Z', allDay: false });
    form.switch({ allDay: true });
    const split = form.saveTail();
    // The cut is the series' own first slot: the start noted comes back
    // unchanged, and the save moves the rule as the field does.
    expect(split.whole).toBe(true);
    expect(split.setAt).toBe('2026-03-09T14:00:00.000Z');
    expect(split.cutSetAt).toBe(split.setAt);
    expect(split.written.recurrence?.rrule).toBe(form.shownRule());
  });
});

describe('the phone editor → "Diesen und alle folgenden" picks its zones as a series of its own (K8)', () => {
  /** Mondays and Thursdays with Monday 14 December deleted: Tuesday, 05:00
   *  in Tokyo. Where the occurrences stand now, the deletion stays at its
   *  instant; carried by its day under the new rule it would fall on no
   *  Tuesday, and the occurrence would come back. */
  const DELETED = {
    ...MO_TH,
    recurrence: { ...MO_TH.recurrence!, exceptions: ['2026-12-14T20:00:00.000Z'] },
  } as unknown as CalendarEvent;
  const instantsOf = (at: string[] | undefined) => (at ?? []).map((one) => Date.parse(one));

  it("asks about the tail's first occurrence, and writes the tail as a new series on the clock picked", async () => {
    deviceInBerlin();
    const form = await inForm(DELETED, MO_TH_DECEMBER);
    form.scope('this_and_future');
    const question = form.pick('start', 'Asia/Tokyo');
    if (question === null) throw new Error('nothing asked');
    // The tail's own start in the plain sentence, not the series' first.
    expect(question.message).toMatch(/fällt der Beginn auf Dienstag, 8\. Dezember, 05:00/);
    question.answer('now');
    expect(days(form.shownRule())).toBe('TU,FR');
    const split = form.saveTail();
    expect(split.whole).toBe(false);
    expect(split.start).toBe(MO_TH_DECEMBER);
    expect(split.shift).toBeNull();
    expect(split.written.tzid).toBe('Asia/Tokyo');
    expect(split.written.end_tzid).toBe('Asia/Tokyo');
    expect(days(split.written.recurrence?.rrule)).toBe('TU,FR');
    expect(instantsOf(split.written.recurrence?.exceptions)).toEqual([Date.parse('2026-12-14T20:00:00.000Z')]);
  });

  it("rewrites a tail cut at the series' first occurrence as the answer moves it (K8, 95a)", async () => {
    deviceInBerlin();
    const form = await inForm(DELETED, DELETED.start);
    form.scope('this_and_future');
    const question = form.pick('start', 'Asia/Tokyo');
    if (question === null) throw new Error('nothing asked');
    question.answer('rule');
    const answer = changed(toTokyo(DELETED).asRule);
    const split = form.saveTail();
    expect(split.whole).toBe(true);
    expect(split.start).toBe(answer.start);
    expect(split.written.recurrence?.rrule).toBe(answer.rrule);
    expect(instantsOf(split.written.recurrence?.exceptions)).toEqual(instantsOf(answer.exceptions));
    expect(split.written.tzid).toBe('Asia/Tokyo');
    // The answer moved every occurrence: the save says by how much once.
    expect(split.shift).toBe(answer.movedMinutes);
  });

  it("keeps a deletion at its instant where a tail cut at the series' first occurrence takes the days the occurrences stand on now", async () => {
    deviceInBerlin();
    const form = await inForm(DELETED, DELETED.start);
    form.scope('this_and_future');
    const question = form.pick('start', 'Asia/Tokyo');
    if (question === null) throw new Error('nothing asked');
    question.answer('now');
    const split = form.saveTail();
    expect(split.whole).toBe(true);
    expect(days(split.written.recurrence?.rrule)).toBe('TU,FR');
    expect(instantsOf(split.written.recurrence?.exceptions)).toEqual([Date.parse('2026-12-14T20:00:00.000Z')]);
  });

  it("asks again at the tail's save after the whole series' answer was taken back (H8, H11, K8)", async () => {
    deviceInBerlin();
    const form = await moThOnTokyo();
    form.scope('this_and_future');
    // The pick stays, the answer is gone: the save asks about the tail's
    // first occurrence, not the series'.
    expect(form.view().start.zone).toBe('Asia/Tokyo');
    expect(form.saveQuestion()?.message).toMatch(/fällt der Beginn auf Dienstag, 8\. Dezember, 05:00/);
  });
});

describe('the phone editor → the repeat under "Nur diesen Termin" is a line to read (H14, H17-H19)', () => {
  const WAY_OUT = 'Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.';
  const NOT_HERE = 'Die geänderte Wiederholung gilt hier nicht.';

  it("shows the series' rule with the way to change it, and the field in the scopes it names (H14, H19)", async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    expect(form.repeatLine()).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
    form.scope('series');
    expect(form.repeatLine()).toBeNull();
    form.scope('this_and_future');
    expect(form.repeatLine()).toBeNull();
    form.scope('occurrence');
    expect(form.repeatLine()).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
  });

  it('says once that a rule changed elsewhere does not apply here, and keeps it for the way back (H17)', async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('this_and_future');
    form.tick('WE');
    expect(days(form.shownRule())).toBe('MO,WE,TH');
    form.said.length = 0;
    form.scope('occurrence');
    // The series' rule, which this scope's save keeps.
    expect(form.repeatLine()).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
    expect(form.said).toEqual([NOT_HERE]);
    form.said.length = 0;
    form.scope('this_and_future');
    expect(days(form.shownRule())).toBe('MO,WE,TH');
    expect(form.said).toEqual([]);
  });

  it("joins it to the zones' sentence, as one (H12, H17)", async () => {
    deviceInBerlin();
    const form = await inForm(MONDAYS, MONDAYS_DECEMBER);
    form.scope('series');
    // Tuesdays added before the answer: taking the answer back keeps them.
    form.tick('TU');
    expect(form.pick('start', 'Asia/Tokyo')).toBeNull();
    form.said.length = 0;
    form.scope('occurrence');
    // The series' rule, Mondays alone.
    expect(form.repeatLine()).toMatch(/^jeden Montag\. /);
    expect(form.said).toHaveLength(1);
    expect(form.said[0]).toMatch(/^Zeitzone Beginn und Ende: Berlin\. Die Antworten zur Zeitzone gelten hier nicht; /);
    expect(form.said[0]).toMatch(/ Die gewählte Zeitzone Tokyo gilt hier nicht\. .* Die geänderte Wiederholung gilt hier nicht\.$/);
  });

  it("says nothing of the repeat where only the zone's answer moved the rule, taken back here (H11, H17)", async () => {
    deviceInBerlin();
    // The answer wrote Tuesdays and Fridays; the rule itself was left alone,
    // and the switch takes the answer back with it.
    const form = await moThOnTokyo();
    form.scope('occurrence');
    expect(form.repeatLine()).toBe(`jeden Montag und Donnerstag. ${WAY_OUT}`);
    expect(form.said).toHaveLength(1);
    expect(form.said[0]).toMatch(/Die Antworten zur Zeitzone gelten hier nicht; /);
    expect(form.said[0]).not.toMatch(/Die geänderte Wiederholung gilt hier nicht\./);
  });

  it("says nothing of the repeat where the rule the form carries is the series'", async () => {
    deviceInBerlin();
    const form = await inForm(MO_TH, MO_TH_THURSDAY);
    form.scope('this_and_future');
    form.tick('WE');
    form.untick('WE');
    form.said.length = 0;
    form.scope('occurrence');
    expect(form.said).toEqual([]);
  });

  /** One occurrence of `original` under "Nur dieser Termin", as the screen
   *  holds it: at `occurrence`, or by its own id (`null`, from the search). */
  const onlyAt = (original: CalendarEvent, occurrence: string | null): Setting => ({
    editing: true,
    original,
    imported: null,
    isOccurrence: occurrence !== null,
    occurrence,
    editScope: 'occurrence',
    fieldsLocked: false,
    zoneAnswer: null,
    zoneBaseline: null,
  });
  const inGerman = { t: de, language: 'de' };

  it('says „Keine“ for a series that no longer repeats, opened at one of its places (H15)', async () => {
    const m = await zones();
    const gone = { ...MO_TH, recurrence: null } as unknown as CalendarEvent;
    expect(m.editorRepeatLine(onlyAt(gone, MO_TH_THURSDAY), inGerman)).toBe('Keine');
  });

  it('shows no line for a row its provider changed, also opened from the search (H18)', async () => {
    const m = await zones();
    const moved = {
      ...MO_TH,
      id: 'ev-mt::rid::2026-12-10T20:00:00Z',
      recurrence: null,
    } as unknown as CalendarEvent;
    expect(m.editorRepeatLine(onlyAt(moved, null), inGerman)).toBeNull();
    expect(m.editorRepeatLine(onlyAt(moved, MO_TH_THURSDAY), inGerman)).toBeNull();
  });

  it('shows no line for an event of its own, whose field is the repeat', async () => {
    const m = await zones();
    const single = { ...MO_TH, recurrence: null } as unknown as CalendarEvent;
    expect(m.editorRepeatLine(onlyAt(single, null), inGerman)).toBeNull();
  });
});
