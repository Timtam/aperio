import { describe, expect, it, vi } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/eventZoneForm.json';
import {
  applyEdgeMoves,
  appliedAnswer,
  calendarZoneFacts,
  clockChangeOf,
  chooseEdgeZone,
  deviceDefaultZone,
  deviceZoneFacts,
  edgeListUnusable,
  eventZoneFormOf,
  eventZoneView,
  eventZonesToSave,
  keepRuleZone,
  keepRuleZoneStep,
  openEventZones,
  openedZoneRow,
  pickEdgeZone,
  spelledZone,
  switchEdgeZones,
  switchEventZones,
  zoneChangesOf,
  zoneInstants,
  zoneSaveStep,
  type EdgeView,
  type EventZoneForm,
  type RuleFacts,
} from '../../shared/eventZoneForm';
import { fieldsAt, type ClockFields, type FieldClock } from '../../shared/clockFields';
import { installSeriesClockRules } from '../../shared/seriesClock';
import {
  canonicalZoneThroughCore,
  expansionClockThroughCore,
  movedSlotsJson,
  seriesClockChangeJson,
  seriesClockZoneThroughCore,
} from '../wasm/coreRules';
import type { EventZoneQuestion } from '../../shared/generated/EventZoneQuestion';

/**
 * The shell around `cal_core::event_zone_form` (step 2e-2 of
 * DESIGN-event-time-zone.md): every fixture row through the typed functions
 * the editors call, the inputs it builds from what an editor holds, and its
 * steps around the answers (a pick asks at once; a switch goes through and
 * the save asks, H8 to H10).
 */

const BERLIN: FieldClock = { kind: 'zone', tzid: 'Europe/Berlin' };
const TOKYO: FieldClock = { kind: 'zone', tzid: 'Asia/Tokyo' };

/** The typed function each op is asked through. */
function viaShell(question: EventZoneQuestion): unknown {
  switch (question.op) {
    case 'open':
      return openEventZones(question.opened);
    case 'view':
      return eventZoneView(question.form);
    case 'save':
      return eventZonesToSave(question.form, question.changed);
    case 'deviceDefault':
      return deviceDefaultZone(question.calendar, question.device);
    case 'spell':
      return spelledZone(question.zone, question.device);
    case 'choose':
      return chooseEdgeZone(question.form, question.edge, question.pick);
    case 'switch':
      return switchEventZones(question.form, question.to);
    case 'keepRuleZone':
      return keepRuleZone(question.form);
  }
}

/** A fixture row's question, in the shape the editors send: the fixture
 *  leaves out what the core defaults. */
function questionOf(row: (typeof contract.rows)[number]): EventZoneQuestion {
  return row.question as unknown as EventZoneQuestion;
}

function formOf(name: string): EventZoneForm {
  const row = contract.rows.find((r) => r.name === name);
  if (row === undefined) throw new Error(`fixture lost ${name}`);
  return (row.question as unknown as { form: EventZoneForm }).form;
}

const WEEKLY: RuleFacts = { rrule: 'FREQ=WEEKLY', exceptions: [], endsByDate: false, seriesStart: null };

describe('eventZoneForm through the shell', () => {
  for (const row of contract.rows) {
    it(`answers ${row.name}`, () => {
      expect(viaShell(questionOf(row)), row.note).toEqual(row.expect);
    });
  }

  it('throws where the core always answers and a door says nothing', async () => {
    vi.resetModules();
    const shell = await import('../../shared/eventZoneForm');
    shell.installEventZoneFormRules({ eventZoneFormJson: () => 'null' });
    expect(() => shell.openEventZones(null)).toThrow(/open/);
    expect(() => shell.spelledZone('Europe/Kyiv', { zone: null, unusable: [] })).toThrow(/spell/);
    expect(shell.eventZoneView(formOf('view-a-new-single-takes-the-device-zone'))).toBeNull();
  });
});

describe('eventZoneForm before its door is installed', () => {
  // A module graph of its own, in which nothing has installed the door: the
  // state a surface is in if it forgets to.
  it('throws, naming the install function', async () => {
    vi.resetModules();
    const shell = await import('../../shared/eventZoneForm');
    expect(() => shell.openEventZones(null)).toThrow(/installEventZoneFormRules/);
  });
});

describe('what the shell builds from an editor', () => {
  it('sends no empty text as an instant', () => {
    const blank: ClockFields = {
      startClock: BERLIN,
      endClock: BERLIN,
      start: { date: '', time: '', at: null },
      end: { date: '2026-12-07', time: '', at: null },
    };
    expect(zoneInstants(blank, '')).toEqual({
      startAt: null,
      endAt: null,
      startCarried: false,
      endCarried: false,
      baselineStart: null,
    });
  });

  it('names no instant for a time the clock skips, and passes the carry on', () => {
    const fields: ClockFields = {
      startClock: BERLIN,
      endClock: BERLIN,
      start: { date: '2026-03-29', time: '02:30', at: null, carried: true },
      end: { date: '2026-03-29', time: '04:00', at: null, carried: true },
    };
    const instants = zoneInstants(fields, '2026-03-29T00:30:00Z');
    expect(instants.startAt).toBeNull();
    expect(instants.endAt).toBe('2026-03-29T02:00:00Z');
    expect([instants.startCarried, instants.endCarried]).toEqual([true, true]);
    expect(instants.baselineStart).toBe('2026-03-29T00:30:00Z');
  });

  it('names the calendar four facts by their own names, null for none', () => {
    expect(calendarZoneFacts(null)).toBeNull();
    expect(
      calendarZoneFacts({ time_zones: ['Europe/Berlin'], end_zone: false, occurrence_zone: true, clears_zone: false }),
    ).toEqual({ time_zones: ['Europe/Berlin'], end_zone: false, occurrence_zone: true, clears_zone: false });
  });

  it('takes five fields of the opened row and nothing else', () => {
    expect(
      openedZoneRow({
        tzid: 'Europe/Berlin',
        end_tzid: null,
        all_day: false,
        recurrence: { rrule: 'FREQ=DAILY', exceptions: ['x'] } as { rrule: string },
        title: 'Not sent',
      } as Parameters<typeof openedZoneRow>[0]),
    ).toEqual({
      tzid: 'Europe/Berlin',
      end_tzid: null,
      all_day: false,
      recurrence: { rrule: 'FREQ=DAILY' },
      zones_read_only: false,
    });
    expect(
      openedZoneRow({ tzid: null, all_day: true, zones_read_only: true })?.zones_read_only,
    ).toBe(true);
    expect(openedZoneRow(undefined)).toBeNull();
  });

  it('lists every name the core may test that this device refuses, each once', () => {
    const refuses = new Set(['Europe/Kyiv', 'America/Nuuk', 'Mars/Olympus']);
    const device = deviceZoneFacts(
      'Europe/Kiev',
      ['America/Godthab', null, '', 'Mars/Olympus', 'Europe/Kyiv'],
      (zone) => !refuses.has(zone),
    );
    expect(device.zone).toBe('Europe/Kiev');
    // The listed names it refuses, and a given name the list lacks.
    expect([...device.unusable].sort()).toEqual(['America/Nuuk', 'Europe/Kyiv', 'Mars/Olympus']);
  });

  it('builds the form from what an editor holds', () => {
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    const state = openEventZones(null);
    const device = { zone: 'Europe/Berlin', unusable: [] };
    expect(
      eventZoneFormOf({
        editor: { isEdit: false, isOccurrence: false, scope: 'series', imported: false, readOnly: false },
        opened: null,
        calendar: null,
        rrule: 'FREQ=WEEKLY',
        allDay: false,
        calendarMoved: true,
        device,
        fields,
        baselineStart: null,
        state,
      }),
    ).toEqual({
      editor: { isEdit: false, isOccurrence: false, scope: 'series', imported: false, readOnly: false },
      opened: null,
      calendar: null,
      now: { rrule: 'FREQ=WEEKLY', allDay: false, calendarMoved: true },
      device,
      instants: zoneInstants(fields, null),
      state,
    });
  });

  it("asks this runtime's Intl where no check is given", () => {
    const device = deviceZoneFacts('Europe/Berlin', ['Mars/Olympus', 'Asia/Tokyo']);
    expect(device.unusable).toContain('Mars/Olympus');
    expect(device.unusable).not.toContain('Europe/Berlin');
    expect(device.unusable).not.toContain('Asia/Tokyo');
  });

  it('counts an all-day switch and typed fields as changed times', () => {
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    const base = { fields, allDay: false, openedAllDay: false, rrule: 'FREQ=WEEKLY', openedRule: 'FREQ=WEEKLY' };
    expect(zoneChangesOf(base)).toEqual({ times: false, rule: false });
    expect(zoneChangesOf({ ...base, openedAllDay: true })).toEqual({ times: true, rule: false });
    expect(zoneChangesOf({ ...base, fields: { ...fields, end: { ...fields.end, at: null } } }).times).toBe(true);
    expect(zoneChangesOf({ ...base, rrule: null }).rule).toBe(true);
  });

  it('lists the refused names only where the core marks them', () => {
    const marks = (marksUnusable: boolean) =>
      ({ marksUnusable }) as EdgeView;
    // A stored name this runtime cannot use: listed only where marked.
    expect(edgeListUnusable(marks(false), ['Europe/Berlin'], 'Mars/Olympus')).toEqual([]);
    expect(edgeListUnusable(marks(true), ['Europe/Berlin'], 'Mars/Olympus')).toContain('Mars/Olympus');
  });
});

describe('the fields after the core moved them', () => {
  const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);

  it('moves two edges with their instants as a pair', () => {
    const moved = applyEdgeMoves(fields, {
      start: { clock: TOKYO, keep: 'instants' },
      end: { clock: TOKYO, keep: 'instants' },
    });
    expect([moved.start.date, moved.start.time, moved.end.time]).toEqual(['2026-12-07', '18:00', '19:00']);
    // A pair that names no instant carries both as typed.
    const gap = { ...fields, start: { date: '2026-12-07', time: '', at: null } };
    const carried = applyEdgeMoves(gap, {
      start: { clock: TOKYO, keep: 'instants' },
      end: { clock: TOKYO, keep: 'instants' },
    });
    expect([carried.start.carried, carried.end.carried]).toEqual([true, true]);
    expect(carried.end.time).toBe('11:00');
  });

  it('moves edges of mixed modes each alone', () => {
    const moved = applyEdgeMoves(fields, {
      start: { clock: TOKYO, keep: 'wall_times' },
      end: { clock: TOKYO, keep: 'instants' },
    });
    expect([moved.start.time, moved.start.at]).toEqual(['10:00', null]);
    expect([moved.end.time, moved.end.carried]).toEqual(['19:00', undefined]);
  });

  it('leaves an edge no move names where it stands', () => {
    const moved = applyEdgeMoves(fields, { end: { clock: TOKYO, keep: 'instants' } });
    expect(moved.startClock).toEqual(BERLIN);
    expect(moved.start).toBe(fields.start);
    expect(moved.endClock).toEqual(TOKYO);
  });
});

describe('a pick asks at once (H8)', () => {
  it('a stored series asks the weekday question where the day changes, and applies nothing yet', () => {
    const form = formOf('choose-at-the-end-of-a-linked-stored-series-asks');
    const late: EventZoneForm = {
      ...form,
      instants: {
        ...form.instants,
        startAt: '2026-12-07T20:00:00Z',
        endAt: '2026-12-07T21:00:00Z',
        baselineStart: '2026-12-07T20:00:00Z',
      },
    };
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', BERLIN);
    // Mondays and Thursdays at 21:00 in Berlin: in Tokyo the start falls on
    // a Tuesday. A rule naming the start's day alone is not asked (24a).
    const step = pickEdgeZone(late, 'end', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, {
      ...WEEKLY,
      rrule: 'FREQ=WEEKLY;BYDAY=MO,TH',
    });
    expect(step.kind).toBe('picked');
    if (step.kind !== 'picked') return;
    expect(step.follower).toBe('start');
    expect(step.question?.asks).toBe(true);
    expect(step.applied).toBeNull();
    expect(step.fields.start.date).toBe('2026-12-08');
  });

  it('a series whose day stays applies the answer without asking', () => {
    const form = formOf('choose-at-the-end-of-a-linked-stored-series-asks');
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    const step = pickEdgeZone(form, 'end', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, WEEKLY);
    if (step.kind !== 'picked') throw new Error(step.kind);
    expect(step.question).toBeNull();
    expect(step.applied?.series?.rrule).toBe('FREQ=WEEKLY');
    expect(step.applied?.fields.startClock).toEqual(TOKYO);
    // The answer itself comes along: the save moves the changed
    // occurrences' slots by its minutes (95a).
    const ask = { fromTzid: 'Europe/Berlin', toTzid: 'Asia/Tokyo', typedEnd: false };
    expect(step.applied?.answer).toEqual(clockChangeOf(ask, '2026-12-07T09:00:00Z', WEEKLY)!.asNow);
  });

  it('the zone in effect changes nothing, and a pick the form does not take is none', () => {
    // Europe/Kyiv picked where Europe/Kiev is in effect: one clock (120a).
    const same = formOf('choose-the-zone-in-effect-changes-nothing');
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    expect(pickEdgeZone(same, 'end', { kind: 'zone', zone: 'Europe/Kyiv' }, fields, WEEKLY).kind).toBe('unchanged');
    const refused = formOf('choose-no-zone-where-a-stored-zone-would-go-answers-null');
    expect(pickEdgeZone(refused, 'start', { kind: 'zone', zone: null }, fields, WEEKLY).kind).toBe('none');
  });
});

describe('a switch goes through and the save settles the clock (H8 to H10)', () => {
  const askForm = (start: string, end: string): EventZoneForm => {
    const form = formOf('save-after-a-switch-asks-the-series-clock-change');
    return { ...form, instants: { ...form.instants, startAt: start, endAt: end, baselineStart: start } };
  };

  it('a switch moves the fields onto the clocks the core names and asks nothing', () => {
    const name = 'switch-a-utc-series-off-moves-to-the-device-clock';
    const row = contract.rows.find((r) => r.name === name)!;
    const to = (row.question as unknown as { to: Parameters<typeof switchEdgeZones>[1] }).to;
    const utc: FieldClock = { kind: 'zone', tzid: null };
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', utc);
    const switched = switchEdgeZones(formOf(name), to, fields);
    expect(switched).not.toBeNull();
    expect([switched!.fields.startClock, switched!.fields.endClock]).toEqual([{ kind: 'device' }, { kind: 'device' }]);
    // The instants stay.
    expect([switched!.fields.start.at, switched!.fields.end.at]).toEqual([
      '2026-12-07T09:00:00Z',
      '2026-12-07T10:00:00Z',
    ]);
    // H8: no question and no wait on a switch.
    expect(Object.keys(switched!).sort()).toEqual(['fields', 'moves', 'repeatClock', 'state']);
  });

  it('the save asks the weekday question where the day changes, and the answer settles it', () => {
    const form = askForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z');
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const rule = { ...WEEKLY, rrule: 'FREQ=WEEKLY;BYDAY=MO,TH' };
    const step = zoneSaveStep(form, { times: false, rule: false }, fields, rule);
    if (step.kind !== 'ask') throw new Error(step.kind);
    expect([step.ruleZone, step.newZone]).toEqual(['Europe/Berlin', 'Asia/Tokyo']);
    expect(step.question.asks).toBe(true);
    // The answer chosen is applied with its minutes.
    expect(appliedAnswer(step.state, fields, step.question.asRule)?.answer).toEqual(step.question.asRule);
    // Answered, nothing is pending: the save writes.
    const again = zoneSaveStep({ ...form, state: step.state }, { times: false, rule: false }, fields, rule);
    expect(again).toEqual({ kind: 'write', saved: { tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' } });
  });

  it('the save applies a change that needs no question', () => {
    const form = askForm('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z');
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const step = zoneSaveStep(form, { times: false, rule: false }, fields, WEEKLY);
    if (step.kind !== 'apply') throw new Error(step.kind);
    expect(step.applied.state.ruleClock).toEqual({ tzid: 'Asia/Tokyo' });
    const ask = { fromTzid: 'Europe/Berlin', toTzid: 'Asia/Tokyo', typedEnd: false };
    expect(step.applied.answer).toEqual(clockChangeOf(ask, '2026-12-07T09:00:00Z', WEEKLY)!.asNow);
  });

  it('a moved start waits and names the zone the series stays on; "Ja" keeps it and saves', () => {
    const form = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const step = zoneSaveStep(form, { times: true, rule: false }, fields, WEEKLY);
    expect(step).toEqual({ kind: 'wait', wait: 'start', ruleZone: 'Europe/Berlin' });
    const kept = keepRuleZoneStep(form, fields);
    expect(kept).not.toBeNull();
    expect(kept!.fields.startClock).toEqual(BERLIN);
    expect(kept!.fields.start.at).toBe('2026-12-07T09:30:00Z');
    expect(kept!.answer).toBeNull();
    const after = zoneSaveStep({ ...form, state: kept!.state }, { times: true, rule: false }, kept!.fields, WEEKLY);
    expect(after).toEqual({ kind: 'write', saved: { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' } });
  });

  it('a wait whose "Ja" would be refused is that refusal, not the question', () => {
    // Berlin cannot be used on this device: kept, the changed times would be
    // refused (E4), so "Ohne neue Zeitzone speichern?" is not asked.
    const waits = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const form: EventZoneForm = { ...waits, device: { zone: 'Asia/Tokyo', unusable: ['Europe/Berlin'] } };
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const kept = keepRuleZone(form);
    const refusal = eventZonesToSave({ ...form, state: kept!.state }, { times: true, rule: false })?.refusal;
    expect(refusal).toBeDefined();
    expect(zoneSaveStep(form, { times: true, rule: false }, fields, WEEKLY)).toEqual({ kind: 'refused', refusal });
  });

  it('a refusal comes before the clock change', () => {
    const form = formOf('save-a-series-on-a-refused-zone-with-changed-times-is-refused');
    const row = contract.rows.find((r) => r.name === 'save-a-series-on-a-refused-zone-with-changed-times-is-refused')!;
    const changed = (row.question as unknown as { changed: { times: boolean; rule: boolean } }).changed;
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    expect(zoneSaveStep(form, changed, fields, WEEKLY).kind).toBe('refused');
    // A save both refused and with a clock change pending: refused, asked
    // nothing.
    const both: EventZoneForm = {
      ...formOf('save-after-a-switch-asks-the-series-clock-change'),
      calendar: { time_zones: ['Europe/Berlin'], end_zone: true, occurrence_zone: true, clears_zone: true },
    };
    const tokyo = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const pending = eventZonesToSave(both, { times: false, rule: false });
    expect(pending?.clockChange).toBeDefined();
    expect(pending?.refusal).toBeDefined();
    const rule = { ...WEEKLY, rrule: 'FREQ=WEEKLY;BYDAY=MO,TH' };
    expect(zoneSaveStep(both, { times: false, rule: false }, tokyo, rule).kind).toBe('refused');
  });
});

describe('a whole series opened from an occurrence (2d-2)', () => {
  // Mondays at 16:30 in Berlin since July: in Tokyo 23:30 the same Monday.
  // Its occurrence of 7 December (winter, 15:30Z) falls on a Tuesday there.
  const HEAD = '2026-07-06T14:30:00Z';
  const MONDAYS: RuleFacts = { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [], endsByDate: false, seriesStart: HEAD };
  const ASK = { fromTzid: 'Europe/Berlin', toTzid: 'Asia/Tokyo', typedEnd: false };
  const at = (iso: string | null | undefined) => (iso == null ? null : new Date(iso).toISOString());

  /** The whole series opened from the occurrence at `start`, its start and
   *  end on `chosen` (`null`: as opened). */
  const occurrenceForm = (start: string, end: string, chosen: boolean): EventZoneForm => {
    const form = formOf('save-after-a-switch-asks-the-series-clock-change');
    return {
      ...form,
      instants: { ...form.instants, startAt: start, endAt: end, baselineStart: start },
      ...(chosen ? {} : { state: openEventZones(form.opened) }),
    };
  };

  it("a pick asks about the series' own start and moves the occurrence as the series moves it", () => {
    const form = occurrenceForm('2026-12-07T15:30:00Z', '2026-12-07T16:30:00Z', false);
    const fields = fieldsAt('2026-12-07T15:30:00Z', '2026-12-07T16:30:00Z', BERLIN);
    const step = pickEdgeZone(form, 'start', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, MONDAYS);
    if (step.kind !== 'picked') throw new Error(step.kind);
    // The series' start keeps its Monday in Tokyo: nothing is asked, and the
    // rule keeps its day.
    expect(step.question).toBeNull();
    expect(step.occurrenceOf).toEqual({
      rrule: MONDAYS.rrule,
      start: HEAD,
      fromTzid: 'Europe/Berlin',
      toTzid: 'Asia/Tokyo',
      endsByDate: false,
    });
    const answer = clockChangeOf(ASK, HEAD, MONDAYS)!.asNow;
    expect(step.applied?.answer).toEqual(answer);
    expect(step.applied?.series?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
    // Every Monday stands at 23:30 in Tokyo now, the occurrence too: an hour
    // earlier than its winter instant, its length kept.
    expect([at(step.applied?.fields.start.at), at(step.applied?.fields.end.at)]).toEqual([
      '2026-12-07T14:30:00.000Z',
      '2026-12-07T15:30:00.000Z',
    ]);
    // Asked about the occurrence instead, the rule would move to Tuesdays.
    const onOccurrence = { ...MONDAYS, seriesStart: null };
    const wrong = pickEdgeZone(form, 'start', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, onOccurrence);
    if (wrong.kind !== 'picked') throw new Error(wrong.kind);
    expect(wrong.applied?.series?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
  });

  it("the save asks about the series' own start, and an answer moves the occurrence with it", () => {
    // Mondays and Thursdays at 21:00 in Berlin since November: in Tokyo the
    // series starts on a Tuesday, 05:00.
    const rule: RuleFacts = {
      rrule: 'FREQ=WEEKLY;BYDAY=MO,TH',
      exceptions: [],
      endsByDate: false,
      seriesStart: '2026-11-02T20:00:00Z',
    };
    const form = occurrenceForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', true);
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const step = zoneSaveStep(form, { times: false, rule: false }, fields, rule);
    if (step.kind !== 'ask') throw new Error(step.kind);
    expect(step.question).toEqual(clockChangeOf(ASK, '2026-11-02T20:00:00Z', rule));
    expect(step.occurrenceOf?.start).toBe('2026-11-02T20:00:00Z');
    // "Wie die Regel sagt": Mondays at 05:00 in Tokyo; the series' start and
    // the occurrence each move to their Monday.
    const asRule = step.question.asRule;
    if (asRule.outcome !== 'changed') throw new Error(asRule.outcome);
    const applied = appliedAnswer(step.state, fields, asRule, step.occurrenceOf);
    expect(applied?.answer).toEqual(asRule);
    expect([at(applied?.fields.start.at), at(applied?.fields.end.at)]).toEqual([
      '2026-12-06T20:00:00.000Z',
      '2026-12-06T21:00:00.000Z',
    ]);
    // "Wo die Termine jetzt liegen": the occurrence stays where it is.
    const asNow = appliedAnswer(step.state, fields, step.question.asNow, step.occurrenceOf);
    expect(at(asNow?.fields.start.at)).toBe('2026-12-07T20:00:00.000Z');
    // Without the series, the occurrence would jump to the series' start.
    expect(at(appliedAnswer(step.state, fields, asRule)?.fields.start.at)).toBe(at(asRule.start));
  });

  it('an answer that cannot be written applies nothing', () => {
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const form = occurrenceForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', true);
    expect(appliedAnswer(form.state, fields, { outcome: 'refused', reason: 'skipped_time' })).toBeNull();
  });
});

describe('the weekday question with an end typed in this form (141a)', () => {
  it('asks the rule without it and gives every answer the typed day back', () => {
    // The door the weekday question goes through, watched.
    const asked: string[] = [];
    const install = (watch: boolean) =>
      installSeriesClockRules({
        seriesClockZone: seriesClockZoneThroughCore,
        canonicalZone: canonicalZoneThroughCore,
        expansionClock: expansionClockThroughCore,
        seriesClockChangeJson: (question) => {
          if (watch) asked.push(question);
          return seriesClockChangeJson(question);
        },
        movedSlotsJson,
      });
    install(true);
    try {
      const rule: RuleFacts = {
        rrule: 'FREQ=WEEKLY;BYDAY=MO,TH;UNTIL=20271231',
        exceptions: [],
        endsByDate: true,
        seriesStart: null,
      };
      const ask = { fromTzid: 'Europe/Berlin', toTzid: 'Asia/Tokyo', typedEnd: true };
      const change = clockChangeOf(ask, '2026-12-07T20:00:00Z', rule);
      expect(asked.map((question) => (JSON.parse(question) as { rrule: string }).rrule)).toEqual([
        'FREQ=WEEKLY;BYDAY=MO,TH',
      ]);
      expect(change?.asks).toBe(true);
      const rules = [change!.asNow, change!.asRule].map((answer) => (answer.outcome === 'changed' ? answer.rrule : null));
      expect(rules.every((written) => written !== null && written.includes('UNTIL=20271231'))).toBe(true);
    } finally {
      install(false);
    }
  });
});
