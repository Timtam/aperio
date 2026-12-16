import { describe, expect, it, vi } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/eventZoneForm.json';
import {
  answeredReference,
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
  zonesIntoCalendar,
  zonesOntoCopy,
  type EdgeView,
  type EventZoneForm,
  type EventZoneState,
  type RuleFacts,
  type ZoneChanges,
  type ZoneReference,
  type ZoneSaveRefusal,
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
    case 'intoCalendar':
      return zonesIntoCalendar(question.row, question.calendar);
    case 'ontoCopy':
      return zonesOntoCopy(
        { after: question.after, changed: question.changed, repeats: question.repeats },
        question.copy,
        question.calendar,
        question.occurrence ?? null,
        // A row without a device is answered on the core's default: none.
        question.device ?? { zone: null, unusable: [] },
      );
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

const WEEKLY: RuleFacts = { rrule: 'FREQ=WEEKLY', exceptions: [], endsByDate: false, fromOccurrence: null };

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
    expect(() => shell.zonesIntoCalendar({ all_day: false }, null)).toThrow(/intoCalendar/);
    expect(() =>
      shell.zonesOntoCopy({ after: null, changed: [], repeats: false }, { all_day: false }, null, null, {
        zone: null,
        unusable: [],
      }),
    ).toThrow(/ontoCopy/);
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

  it('counts an all-day switch and fields off the opened instants as changed times', () => {
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    const reference: ZoneReference = {
      times: { start: '2026-12-07T09:00:00Z', end: '2026-12-07T10:00:00Z' },
      rrule: 'FREQ=WEEKLY',
    };
    const base = { fields, reference, allDay: false, openedAllDay: false, rrule: 'FREQ=WEEKLY' };
    expect(zoneChangesOf(base)).toEqual({ times: false, rule: false });
    expect(zoneChangesOf({ ...base, openedAllDay: true })).toEqual({ times: true, rule: false });
    expect(zoneChangesOf({ ...base, rrule: null }).rule).toBe(true);
    // A typed end that names the opened instant changed nothing; one that
    // names another did, and so did one that names none.
    const typed = (time: string): ClockFields => ({ ...fields, end: { ...fields.end, time, at: null } });
    expect(zoneChangesOf({ ...base, fields: typed('11:00') }).times).toBe(false);
    expect(zoneChangesOf({ ...base, fields: typed('12:00') }).times).toBe(true);
    expect(zoneChangesOf({ ...base, fields: typed('') }).times).toBe(true);
    // A typed start stays changed after a move kept its instant on another
    // clock (where the field names it again).
    const moved = applyEdgeMoves(
      { ...fields, start: { ...fields.start, time: '10:30', at: null } },
      { start: { clock: TOKYO, keep: 'instants' } },
    );
    expect(moved.start.at).not.toBeNull();
    expect(zoneChangesOf({ ...base, fields: moved }).times).toBe(true);
    // Something new has changed times.
    expect(zoneChangesOf({ ...base, reference: { ...reference, times: null } }).times).toBe(true);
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
    expect(step.question?.change.asks).toBe(true);
    // The question is asked about the series' start the fields name.
    expect(step.question?.start).toBe('2026-12-07T20:00:00Z');
    expect(step.question?.occurrenceOf).toBeNull();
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
    // H8: no question and no wait on a switch; no scope changed here (H11,
    // H12).
    expect(Object.keys(switched!).sort()).toEqual([
      'dropsAnswer',
      'fields',
      'moves',
      'repeatClock',
      'state',
      'timesBack',
      'unapplied',
    ]);
    expect([switched!.dropsAnswer, switched!.unapplied, switched!.timesBack]).toEqual([false, [], false]);
  });

  it('the save asks the weekday question where the day changes, and the answer settles it', () => {
    const form = askForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z');
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const rule = { ...WEEKLY, rrule: 'FREQ=WEEKLY;BYDAY=MO,TH' };
    const step = zoneSaveStep(form, { times: false, rule: false }, fields, rule);
    if (step.kind !== 'ask') throw new Error(step.kind);
    expect([step.ruleZone, step.newZone]).toEqual(['Europe/Berlin', 'Asia/Tokyo']);
    expect(step.question.change.asks).toBe(true);
    // The answer chosen is applied with its minutes.
    const asRule = step.question.change.asRule;
    expect(appliedAnswer(step.state, fields, asRule, step.question)?.answer).toEqual(asRule);
    // Keeping Berlin could be saved: "Zeitzone nicht ändern" is offered.
    expect(step.keepRefusal).toBeNull();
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
    // The start keeps its instant: the baseline is the answer's start.
    expect(step.applied.startMoved).toBe(false);
    expect(step.applied.baselineStart).toBe(step.applied.answer?.start);
  });

  it('a moved start waits and names the zone the series stays on; "Ja" keeps it and saves', () => {
    const form = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const step = zoneSaveStep(form, { times: true, rule: false }, fields, WEEKLY);
    expect(step).toEqual({ kind: 'wait', wait: 'start', ruleZone: 'Europe/Berlin', refusal: null });
    const kept = keepRuleZoneStep(form, fields);
    expect(kept).not.toBeNull();
    expect(kept!.fields.startClock).toEqual(BERLIN);
    expect(kept!.fields.start.at).toBe('2026-12-07T09:30:00Z');
    expect(kept!.answer).toBeNull();
    expect([kept!.startMoved, kept!.baselineStart]).toEqual([false, null]);
    const after = zoneSaveStep({ ...form, state: kept!.state }, { times: true, rule: false }, kept!.fields, WEEKLY);
    expect(after).toEqual({ kind: 'write', saved: { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' } });
  });

  it('a wait whose "Ja" would be refused says so instead of asking', () => {
    const waits = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const changed = { times: true, rule: false };
    // Berlin cannot be used on this device: kept, the changed times would be
    // refused (26a), so "Ohne neue Zeitzone speichern?" is not asked.
    const unusable: EventZoneForm = { ...waits, device: { zone: 'Asia/Tokyo', unusable: ['Europe/Berlin'] } };
    expect(zoneSaveStep(unusable, changed, fields, WEEKLY)).toEqual({
      kind: 'keepRefused',
      refusal: { reason: 'unusable', zone: 'Europe/Berlin' },
      ruleZone: 'Europe/Berlin',
      undo: 'start',
    });
    // Moved to a calendar that stores only Tokyo: kept, Berlin could not be
    // stored there (E4, 139a).
    const tokyoOnly: EventZoneForm = {
      ...waits,
      calendar: { time_zones: ['Asia/Tokyo'], end_zone: true, occurrence_zone: true, clears_zone: true },
      now: { ...waits.now, calendarMoved: true },
    };
    expect(zoneSaveStep(tokyoOnly, changed, fields, WEEKLY)).toEqual({
      kind: 'keepRefused',
      refusal: { reason: 'not_storable', edge: 'start', zone: 'Europe/Berlin' },
      ruleZone: 'Europe/Berlin',
      undo: 'start',
    });
    // Another zone this device refuses does not stand in the way.
    const other: EventZoneForm = { ...waits, device: { zone: 'Europe/Berlin', unusable: ['America/New_York'] } };
    const waitsStill = { kind: 'wait', wait: 'start', ruleZone: 'Europe/Berlin', refusal: null };
    expect(zoneSaveStep(other, changed, fields, WEEKLY)).toEqual(waitsStill);
  });

  it('a zone this device cannot use, with the start moved: the start goes back, a pick applies, then the start moves', () => {
    // A weekly series stored on Berlin, which this device cannot use: its
    // fields stand on UTC ("Nach Stufe 3: kleine Reste", R3).
    const stored = formOf('choose-at-the-end-of-a-linked-stored-series-asks');
    const form: EventZoneForm = { ...stored, device: { zone: 'Asia/Tokyo', unusable: ['Europe/Berlin'] } };
    const utc: FieldClock = { kind: 'zone', tzid: null };
    const changed = { times: true, rule: false };
    const at = (start: string, baseline: string): EventZoneForm => ({
      ...form,
      instants: { ...form.instants, startAt: start, endAt: '2026-12-07T10:00:00Z', baselineStart: baseline },
    });
    const moved = at('2026-12-07T09:30:00Z', '2026-12-07T09:00:00Z');
    expect(eventZoneView(moved)?.start.wait).toBe('start');
    expect(zoneSaveStep(moved, changed, fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', utc), WEEKLY)).toEqual({
      kind: 'refused',
      refusal: { reason: 'unusable', zone: 'Europe/Berlin' },
      readOnly: null,
      undo: 'start',
    });
    // The start back: the refusal asks only for another zone, and a pick
    // there applies its answer at once.
    const back = at('2026-12-07T09:00:00Z', '2026-12-07T09:00:00Z');
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', utc);
    const refusedBack = zoneSaveStep(back, changed, fields, WEEKLY);
    expect(refusedBack.kind === 'refused' && refusedBack.undo).toBeUndefined();
    const picked = pickEdgeZone(back, 'start', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, WEEKLY);
    if (picked.kind !== 'picked' || picked.applied === null) throw new Error(picked.kind);
    // Then the start moves, and the save writes the new zone.
    const baseline = picked.applied.baselineStart ?? '2026-12-07T09:00:00Z';
    const after: EventZoneForm = {
      ...back,
      state: picked.applied.state,
      instants: { ...back.instants, startAt: '2026-12-07T09:30:00Z', baselineStart: baseline },
    };
    const step = zoneSaveStep(after, changed, fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', TOKYO), WEEKLY);
    expect(step).toEqual({ kind: 'write', saved: { tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' } });
  });

  it('a series that opened all-day waits whatever its start says: all-day back on is the way out', () => {
    // A weekly series stored all-day, its times switched on here (the start
    // takes Berlin, this device's), then moved to a calendar that stores
    // only Tokyo.
    const opened = { tzid: null, end_tzid: null, all_day: true, recurrence: { rrule: 'FREQ=WEEKLY' } };
    const editor = { isEdit: true, isOccurrence: false, scope: 'series', imported: false, readOnly: false } as const;
    const all = { time_zones: 'all', end_zone: true, occurrence_zone: true, clears_zone: true } as const;
    const tokyoOnly = { ...all, time_zones: ['Asia/Tokyo'] };
    type Calendar = EventZoneForm['calendar'];
    const formAt = (calendar: Calendar, allDay: boolean, state: EventZoneState, fields: ClockFields) =>
      eventZoneFormOf({
        editor,
        opened,
        calendar,
        rrule: 'FREQ=WEEKLY',
        allDay,
        calendarMoved: calendar !== all,
        device: { zone: 'Europe/Berlin', unusable: [] },
        fields,
        // The start as the form holds it: no typed start stands in the way.
        baselineStart: '2026-12-07T08:00:00Z',
        state,
      });
    /** The form switched to `calendar` and `allDay`, as the shell leaves it. */
    const switched = (from: EventZoneForm, fields: ClockFields, calendar: Calendar, allDay: boolean) => {
      const { editor: e, opened: o, calendar: c, now } = formAt(calendar, allDay, from.state, fields);
      const next = switchEdgeZones(from, { editor: e, opened: o, calendar: c, now }, fields)!;
      return { form: formAt(calendar, allDay, next.state, next.fields), fields: next.fields };
    };
    const start = fieldsAt('2026-12-07T08:00:00Z', '2026-12-07T09:00:00Z', BERLIN);
    const timed = switched(formAt(all, true, openEventZones(opened), start), start, all, false);
    const moved = switched(timed.form, timed.fields, tokyoOnly, false);
    const step = zoneSaveStep(moved.form, { times: true, rule: false }, moved.fields, WEEKLY);
    expect(step).toEqual({
      kind: 'keepRefused',
      refusal: { reason: 'not_storable', edge: 'start', zone: 'Europe/Berlin' },
      ruleZone: 'Europe/Berlin',
      undo: 'allDay',
    });
    // Its ways out save: all-day back on writes no zone, and another
    // calendar the series' zone.
    const allDay = switched(moved.form, moved.fields, tokyoOnly, true);
    expect(zoneSaveStep(allDay.form, { times: false, rule: false }, allDay.fields, WEEKLY)).toEqual({
      kind: 'write',
      saved: { tzid: null, end_tzid: null },
    });
    const back = switched(moved.form, moved.fields, all, false);
    expect(zoneSaveStep(back.form, { times: true, rule: false }, back.fields, WEEKLY)).toEqual({
      kind: 'write',
      saved: { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' },
    });
  });

  it('a refused new zone that waits for the moved start asks "Ohne neue Zeitzone speichern?" first', () => {
    // No zone can be picked at the start until it is saved: the refusal's
    // "Wähle eine andere Zeitzone" could not be followed, and "Ja" saves.
    // The question names the refusal it overtakes.
    const waits = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const changed = { times: true, rule: false };
    const waitsOver = (refusal: ZoneSaveRefusal) => ({
      kind: 'wait',
      wait: 'start',
      ruleZone: 'Europe/Berlin',
      refusal,
    });
    // Tokyo cannot be used on this device, with changed times (26a).
    const unusable: EventZoneForm = { ...waits, device: { zone: 'Europe/Berlin', unusable: ['Asia/Tokyo'] } };
    const unusableTokyo = { reason: 'unusable', zone: 'Asia/Tokyo' } as const;
    expect(eventZonesToSave(unusable, changed)?.refusal).toEqual(unusableTokyo);
    expect(zoneSaveStep(unusable, changed, fields, WEEKLY)).toEqual(waitsOver(unusableTokyo));
    const kept = keepRuleZoneStep(unusable, fields)!;
    expect(zoneSaveStep({ ...unusable, state: kept.state }, changed, kept.fields, WEEKLY)).toEqual({
      kind: 'write',
      saved: { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' },
    });
    // Moved to a calendar that stores only Berlin: Tokyo is not stored there.
    const berlinOnly: EventZoneForm = {
      ...waits,
      calendar: { time_zones: ['Europe/Berlin'], end_zone: true, occurrence_zone: true, clears_zone: true },
      now: { ...waits.now, calendarMoved: true },
    };
    const notStorable = { reason: 'not_storable', edge: 'start', zone: 'Asia/Tokyo' } as const;
    expect(eventZonesToSave(berlinOnly, changed)?.refusal).toEqual(notStorable);
    expect(zoneSaveStep(berlinOnly, changed, fields, WEEKLY)).toEqual(waitsOver(notStorable));
    // Where Berlin would be refused too, neither saves.
    const neither: EventZoneForm = {
      ...waits,
      device: { zone: 'Europe/Berlin', unusable: ['Asia/Tokyo', 'Europe/Berlin'] },
    };
    expect(zoneSaveStep(neither, changed, fields, WEEKLY)).toEqual({
      kind: 'keepRefused',
      refusal: { reason: 'unusable', zone: 'Europe/Berlin' },
      ruleZone: 'Europe/Berlin',
      undo: 'start',
    });
  });

  it('a refusal at an end that can still be picked comes first, as it can be met there', () => {
    // A series from Berlin to New York, its end on its own zone: Tokyo picked
    // at the start alone, the start moved, then moved to a calendar that
    // stores Berlin and Tokyo only. Keeping Berlin leaves New York at the
    // end, whose picker does not wait.
    const waits = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const form: EventZoneForm = {
      ...waits,
      opened: { ...waits.opened!, end_tzid: 'America/New_York' },
      calendar: {
        time_zones: ['Europe/Berlin', 'Asia/Tokyo'],
        end_zone: true,
        occurrence_zone: true,
        clears_zone: true,
      },
      now: { ...waits.now, calendarMoved: true },
      state: {
        ...waits.state,
        start: { chosen: { tzid: 'Asia/Tokyo' }, alone: true },
        end: { chosen: null, alone: true },
      },
    };
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T15:00:00Z', TOKYO);
    const changed = { times: true, rule: false };
    const view = eventZoneView(form)!;
    expect([view.start.wait, view.end.wait, view.end.placement]).toEqual(['start', null, 'picker']);
    expect(zoneSaveStep(form, changed, fields, WEEKLY)).toEqual({
      kind: 'refused',
      refusal: { reason: 'not_storable', edge: 'end', zone: 'America/New_York' },
      readOnly: null,
    });
    // Met at the end, keeping Berlin saves: "Ohne neue Zeitzone speichern?".
    const picked = pickEdgeZone(form, 'end', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, WEEKLY);
    if (picked.kind !== 'picked') throw new Error(picked.kind);
    const after: EventZoneForm = { ...form, state: picked.state };
    expect(zoneSaveStep(after, changed, picked.fields, WEEKLY)).toEqual({
      kind: 'wait',
      wait: 'start',
      ruleZone: 'Europe/Berlin',
      refusal: null,
    });
    // Where the end waits with the start, nothing can be picked: neither
    // saves, and the start put back ends the wait.
    const linked: EventZoneForm = { ...form, state: { ...form.state, start: { ...form.state.start, alone: false } } };
    expect(eventZoneView(linked)!.end.wait).toBe('start');
    expect(zoneSaveStep(linked, changed, fields, WEEKLY)).toEqual({
      kind: 'keepRefused',
      refusal: { reason: 'not_storable', edge: 'end', zone: 'America/New_York' },
      ruleZone: 'Europe/Berlin',
      undo: 'start',
    });
  });

  it('a kept refusal the end cannot meet as it shows says to put the start back, never loops', () => {
    // As above, in a calendar that keeps no end zone of its own (an iPhone
    // calendar). Kept, the end is compared with Berlin, which no field
    // shows: picking the start's Tokyo at the end, as the refusal's words
    // say, would meet it again. So keeping is refused, and the start put
    // back ends the wait.
    const waits = formOf('save-after-a-switch-waits-and-names-the-rule-zone');
    const form: EventZoneForm = {
      ...waits,
      opened: { ...waits.opened!, end_tzid: 'America/New_York' },
      calendar: { time_zones: 'all', end_zone: false, occurrence_zone: true, clears_zone: true },
      now: { ...waits.now, calendarMoved: true },
      state: {
        ...waits.state,
        start: { chosen: { tzid: 'Asia/Tokyo' }, alone: true },
        end: { chosen: null, alone: true },
      },
    };
    const fields = fieldsAt('2026-12-07T09:30:00Z', '2026-12-07T15:00:00Z', TOKYO);
    const changed = { times: true, rule: false };
    expect(eventZonesToSave(form, changed)?.refusal).toEqual({ reason: 'end_zone' });
    const putBack = {
      kind: 'keepRefused',
      refusal: { reason: 'end_zone' },
      ruleZone: 'Europe/Berlin',
      undo: 'start',
    };
    expect(zoneSaveStep(form, changed, fields, WEEKLY)).toEqual(putBack);
    // The end matched to the start's Tokyo: the form as it stands saves,
    // keeping still does not, and the step says so again, not "Wähle für
    // Beginn und Ende dieselbe Zeitzone".
    const matched = pickEdgeZone(form, 'end', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, WEEKLY);
    if (matched.kind !== 'picked') throw new Error(matched.kind);
    const after: EventZoneForm = { ...form, state: matched.state };
    expect(eventZonesToSave(after, changed)?.refusal).toBeUndefined();
    expect(zoneSaveStep(after, changed, matched.fields, WEEKLY)).toEqual(putBack);

    // A calendar that stores only Berlin and Tokyo: New York at the end is
    // refused as it stands and kept alike, and can be met there; the end on
    // Tokyo then leaves keeping refused for the end alone.
    const listed: EventZoneForm = {
      ...form,
      calendar: { ...form.calendar!, time_zones: ['Europe/Berlin', 'Asia/Tokyo'] },
    };
    const newYork = { reason: 'not_storable', edge: 'end', zone: 'America/New_York' } as const;
    expect(eventZonesToSave(listed, changed)?.refusal).toEqual(newYork);
    expect(zoneSaveStep(listed, changed, fields, WEEKLY)).toEqual({ kind: 'refused', refusal: newYork, readOnly: null });
    const met = pickEdgeZone(listed, 'end', { kind: 'zone', zone: 'Asia/Tokyo' }, fields, WEEKLY);
    if (met.kind !== 'picked') throw new Error(met.kind);
    expect(zoneSaveStep({ ...listed, state: met.state }, changed, met.fields, WEEKLY)).toEqual(putBack);

    // A calendar that stores Berlin alone: the form as it stands is refused
    // for Tokyo at the start, keeping for New York at the end. The end comes
    // first, as it can be met; Berlin there leaves the question that keeping
    // cures the start's refusal.
    const berlin: EventZoneForm = { ...listed, calendar: { ...listed.calendar!, time_zones: ['Europe/Berlin'] } };
    expect(eventZonesToSave(berlin, changed)?.refusal).toEqual({
      reason: 'not_storable',
      edge: 'start',
      zone: 'Asia/Tokyo',
    });
    expect(zoneSaveStep(berlin, changed, fields, WEEKLY)).toEqual({ kind: 'refused', refusal: newYork, readOnly: null });
    const home = pickEdgeZone(berlin, 'end', { kind: 'zone', zone: 'Europe/Berlin' }, fields, WEEKLY);
    if (home.kind !== 'picked') throw new Error(home.kind);
    expect(zoneSaveStep({ ...berlin, state: home.state }, changed, home.fields, WEEKLY)).toEqual({
      kind: 'wait',
      wait: 'start',
      ruleZone: 'Europe/Berlin',
      refusal: { reason: 'not_storable', edge: 'start', zone: 'Asia/Tokyo' },
    });
  });

  it('the weekday question at the save says where keeping the series\' zone would be refused', () => {
    // Mondays and Thursdays at 21:00 in Berlin, Tokyo picked, moved to a
    // calendar that stores only Tokyo: Berlin could not be saved there.
    const form: EventZoneForm = {
      ...askForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z'),
      calendar: { time_zones: ['Asia/Tokyo'], end_zone: true, occurrence_zone: true, clears_zone: true },
    };
    const late: EventZoneForm = { ...form, now: { ...form.now, calendarMoved: true } };
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const rule = { ...WEEKLY, rrule: 'FREQ=WEEKLY;BYDAY=MO,TH' };
    const step = zoneSaveStep(late, { times: false, rule: false }, fields, rule);
    if (step.kind !== 'ask') throw new Error(step.kind);
    expect([step.ruleZone, step.keepRefusal]).toEqual([
      'Europe/Berlin',
      { reason: 'not_storable', edge: 'start', zone: 'Europe/Berlin' },
    ]);
  });

  it("an answer's own moves are no change of the user's (26a)", () => {
    // Tokyo is a zone this device cannot use: the fields stand on UTC, and
    // changed times or a changed rule are refused there (26a). Mondays and
    // Thursdays at 21:00 in Berlin fall on Tuesdays and Fridays in Tokyo.
    const utc: FieldClock = { kind: 'zone', tzid: null };
    const form: EventZoneForm = {
      ...askForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z'),
      device: { zone: 'Europe/Berlin', unusable: ['Asia/Tokyo'] },
    };
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', utc);
    const rule = { ...WEEKLY, rrule: 'FREQ=WEEKLY;BYDAY=MO,TH' };
    const opened: ZoneReference = { times: { start: fields.start.at!, end: fields.end.at! }, rrule: rule.rrule };
    const changesOf = (f: ClockFields, rrule: string, reference: ZoneReference) =>
      zoneChangesOf({ fields: f, reference, allDay: false, openedAllDay: false, rrule });
    const step = zoneSaveStep(form, changesOf(fields, rule.rrule, opened), fields, rule);
    if (step.kind !== 'ask') throw new Error(step.kind);
    expect(step.question.rrule).toBe(rule.rrule);
    // "Wie die Regel sagt" moves the start a day back; "wo die Termine jetzt
    // liegen" rewrites the rule to Tuesdays and Fridays.
    const asRule = appliedAnswer(step.state, fields, step.question.change.asRule, step.question)!;
    const asNow = appliedAnswer(step.state, fields, step.question.change.asNow, step.question)!;
    expect([asRule.startMoved, asNow.series?.rrule]).toEqual([true, 'FREQ=WEEKLY;BYDAY=TU,FR']);
    for (const applied of [asRule, asNow]) {
      const rrule = applied.series!.rrule;
      const after: EventZoneForm = {
        ...form,
        now: { ...form.now, rrule },
        instants: zoneInstants(applied.fields, applied.baselineStart),
        state: applied.state,
      };
      const saveWith = (reference: ZoneReference) =>
        zoneSaveStep(after, changesOf(applied.fields, rrule, reference), applied.fields, { ...rule, rrule });
      // Measured against the opened form, the answer's own moves would be
      // refused as changes; against the reference it moved, they are none.
      expect(saveWith(opened)).toEqual({
        kind: 'refused',
        refusal: { reason: 'unusable', zone: 'Asia/Tokyo' },
        readOnly: null,
      });
      const reference = answeredReference(opened, applied);
      expect(changesOf(applied.fields, rrule, reference)).toEqual({ times: false, rule: false });
      expect(saveWith(reference)).toEqual({ kind: 'write', saved: { tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' } });
    }
    // A time or a rule changed before the answer stays changed.
    const typed: ZoneReference = { ...opened, times: { start: '2026-12-07T19:00:00Z', end: opened.times!.end } };
    expect(answeredReference(typed, asRule).times).toEqual(typed.times);
    const ruled: ZoneReference = { ...opened, rrule: 'FREQ=WEEKLY;BYDAY=MO' };
    expect(answeredReference(ruled, asNow)).toEqual({ times: asNow.moved!.to.times, rrule: ruled.rrule });
    // A pick or a keep that applied no answer moves nothing.
    const kept = keepRuleZoneStep(form, fields)!;
    expect([kept.moved, answeredReference(opened, kept)]).toEqual([null, opened]);
  });

  it('a refusal under lines to read says why they are only read', () => {
    // The tail moved into a calendar that cannot keep the series' zone has
    // pickers (K8): the words say to choose another zone.
    const name = 'save-a-moved-tail-the-calendar-cannot-keep-is-refused';
    const row = contract.rows.find((r) => r.name === name)!;
    const { form, changed } = row.question as unknown as { form: EventZoneForm; changed?: ZoneChanges };
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', BERLIN);
    const step = zoneSaveStep(form, changed ?? { times: false, rule: false }, fields, WEEKLY);
    expect(step.kind === 'refused' && step.readOnly).toBeNull();
    // An invitation from a file, only shown, into that calendar: no zone
    // can be chosen there, so the words name another calendar.
    const shown: EventZoneForm = {
      ...form,
      editor: { isEdit: false, isOccurrence: false, scope: 'occurrence', imported: true, readOnly: true },
      opened: { tzid: 'Asia/Kathmandu', end_tzid: 'Asia/Kathmandu', all_day: false, recurrence: null },
      now: { ...form.now, rrule: null, calendarMoved: false },
    };
    const refused = zoneSaveStep(shown, { times: false, rule: false }, fields, WEEKLY);
    expect(refused.kind === 'refused' && refused.readOnly).toBe('fixed');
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

describe('a switch between the whole series and its tail drops the answer (H11, K8)', () => {
  it('the tail settles the clock change from the series zone, and the whole series again', () => {
    const name = 'switch-from-the-whole-series-to-its-tail-drops-the-answer';
    const row = contract.rows.find((r) => r.name === name)!;
    const to = (row.question as unknown as { to: Parameters<typeof switchEdgeZones>[1] }).to;
    const form = formOf(name);
    // The answer put the fields on Tokyo; the pick stays and applies at the
    // tail, which is asked at its own start.
    const fields = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const switched = switchEdgeZones(form, to, fields)!;
    expect([switched.dropsAnswer, switched.unapplied]).toEqual([true, []]);
    expect([switched.fields.startClock, switched.fields.endClock]).toEqual([TOKYO, TOKYO]);
    const tail: EventZoneForm = { ...form, ...to, state: switched.state };
    const unchanged = { times: false, rule: false };
    // Monday 10:00 in Berlin is Monday 18:00 in Tokyo: the day stays, so the
    // answer applies without a question, as at the first pick.
    expect(zoneSaveStep(tail, unchanged, switched.fields, WEEKLY).kind).toBe('apply');
    // Back at the whole series nothing was answered at the tail: nothing
    // goes, and the save settles the clock change again.
    const whole = { ...to, editor: { ...to.editor, scope: 'series' as const } };
    const back = switchEdgeZones(tail, whole, switched.fields)!;
    expect([back.dropsAnswer, back.unapplied]).toEqual([false, []]);
    expect([back.fields.startClock, back.fields.endClock]).toEqual([TOKYO, TOKYO]);
    const again = zoneSaveStep({ ...tail, ...whole, state: back.state }, unchanged, back.fields, WEEKLY);
    expect(again.kind).toBe('apply');
    // The fields kept from before the first answer play no part where the
    // switch drops nothing.
    const kept = fieldsAt('2026-12-07T08:00:00Z', '2026-12-07T09:00:00Z', BERLIN);
    const backKept = switchEdgeZones(tail, whole, switched.fields, kept)!;
    expect(backKept.timesBack).toBe(false);
    expect(backKept.fields).toEqual(back.fields);
  });

  it('the times from before the first answer come back, onto the clocks the fields stand on (H11)', () => {
    const name = 'switch-from-the-whole-series-to-its-tail-drops-the-answer';
    const row = contract.rows.find((r) => r.name === name)!;
    const to = (row.question as unknown as { to: Parameters<typeof switchEdgeZones>[1] }).to;
    const form = formOf(name);
    // The answer moved the series an hour and put the fields on Tokyo; before
    // it they stood at 08:00 UTC on Berlin.
    const answered = fieldsAt('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', TOKYO);
    const unanswered = fieldsAt('2026-12-07T08:00:00Z', '2026-12-07T09:00:00Z', BERLIN);
    // Without the fields kept, the answer's times stay where they are.
    const plain = switchEdgeZones(form, to, answered)!;
    expect(plain.timesBack).toBe(false);
    expect([plain.fields.start.date, plain.fields.start.time]).toEqual(['2026-12-07', '18:00']);
    // Kept, the instants come back onto Tokyo, where the pick keeps the
    // fields at the tail.
    const switched = switchEdgeZones(form, to, answered, unanswered)!;
    expect(switched.timesBack).toBe(true);
    expect([switched.fields.startClock, switched.fields.endClock]).toEqual([TOKYO, TOKYO]);
    expect([switched.fields.start.date, switched.fields.start.time]).toEqual(['2026-12-07', '17:00']);
    expect([switched.fields.end.date, switched.fields.end.time]).toEqual(['2026-12-07', '18:00']);
  });

  it('an all-day form gets its dates back, not its instants (H11)', () => {
    const name = 'switch-from-the-whole-series-to-its-tail-drops-the-answer';
    const row = contract.rows.find((r) => r.name === name)!;
    const raw = (row.question as unknown as { to: Parameters<typeof switchEdgeZones>[1] }).to;
    const timed = formOf(name);
    const form: EventZoneForm = { ...timed, now: { ...timed.now, allDay: true } };
    const to = { ...raw, now: { ...raw.now, allDay: true } };
    // Before the answer the form showed Monday on Tokyo, Sunday evening in
    // Berlin, where the fields stand now: the dates stay, not the instants.
    const answered = fieldsAt('2026-12-07T15:00:00Z', '2026-12-08T15:00:00Z', BERLIN);
    const unanswered = fieldsAt('2026-12-06T20:00:00Z', '2026-12-07T20:00:00Z', TOKYO);
    const switched = switchEdgeZones(form, to, answered, unanswered)!;
    expect(switched.timesBack).toBe(true);
    // An all-day form's edges move nowhere at a switch: the days come back
    // onto the clocks the fields stand on, which only the hull puts them on.
    expect([switched.fields.startClock, switched.fields.endClock]).toEqual([BERLIN, BERLIN]);
    expect([switched.fields.start.date, switched.fields.end.date]).toEqual(['2026-12-07', '2026-12-08']);
  });
});

describe('a whole series opened from an occurrence (2d-2)', () => {
  const ASK = { fromTzid: 'Europe/Berlin', toTzid: 'Asia/Tokyo', typedEnd: false };
  const at = (iso: string | null | undefined) => (iso == null ? null : new Date(iso).toISOString());
  const series = (rrule: string, seriesStart: string, changed = false): RuleFacts => ({
    rrule,
    exceptions: [],
    endsByDate: false,
    fromOccurrence: { seriesStart, changed },
  });

  /** The whole series opened from the occurrence at `start`: as opened
   *  (`chosen` false), or after the occurrence's own pick of Tokyo and the
   *  switch to the whole series. */
  const occurrenceForm = (start: string, end: string, chosen: boolean): EventZoneForm => {
    const form = formOf('save-after-a-switch-asks-the-series-clock-change');
    return {
      ...form,
      instants: { ...form.instants, startAt: start, endAt: end, baselineStart: start },
      ...(chosen ? {} : { state: openEventZones(form.opened) }),
    };
  };
  const pickTokyo = (start: string, end: string, rule: RuleFacts) =>
    pickEdgeZone(
      occurrenceForm(start, end, false),
      'start',
      { kind: 'zone', zone: 'Asia/Tokyo' },
      fieldsAt(start, end, BERLIN),
      rule,
    );

  it("a pick asks about the series' own start and moves the occurrence as the series moves it", () => {
    // Mondays at 16:30 in Berlin since July: in Tokyo 23:30 the same Monday.
    // Its occurrence of 7 December (winter, 15:30Z) falls on a Tuesday there.
    const head = '2026-07-06T14:30:00Z';
    const mondays = series('FREQ=WEEKLY;BYDAY=MO', head);
    const step = pickTokyo('2026-12-07T15:30:00Z', '2026-12-07T16:30:00Z', mondays);
    if (step.kind !== 'picked') throw new Error(step.kind);
    // The series' start keeps its Monday in Tokyo: nothing is asked, and the
    // rule keeps its day.
    expect(step.question).toBeNull();
    const answer = clockChangeOf(ASK, head, mondays)!.asNow;
    expect(step.applied?.answer).toEqual(answer);
    expect(step.applied?.series?.rrule).toBe('FREQ=WEEKLY;BYDAY=MO');
    // Every Monday stands at 23:30 in Tokyo now, the occurrence too: an hour
    // earlier than its winter instant, its length kept. Said as moved, and
    // the form is measured against its new place.
    expect([at(step.applied?.fields.start.at), at(step.applied?.fields.end.at)]).toEqual([
      '2026-12-07T14:30:00.000Z',
      '2026-12-07T15:30:00.000Z',
    ]);
    expect(step.applied?.startMoved).toBe(true);
    expect(at(step.applied?.baselineStart)).toBe('2026-12-07T14:30:00.000Z');
    // Asked about the occurrence instead, the rule would move to Tuesdays.
    const wrong = pickTokyo('2026-12-07T15:30:00Z', '2026-12-07T16:30:00Z', { ...mondays, fromOccurrence: null });
    if (wrong.kind !== 'picked') throw new Error(wrong.kind);
    expect(wrong.applied?.series?.rrule).toBe('FREQ=WEEKLY;BYDAY=TU');
  });

  it("the save asks about the series' own start, and an answer moves the occurrence with it", () => {
    // Mondays and Thursdays at 21:00 in Berlin since November: in Tokyo the
    // series starts on a Tuesday, 05:00.
    const head = '2026-11-02T20:00:00Z';
    const rule = series('FREQ=WEEKLY;BYDAY=MO,TH', head);
    const form = occurrenceForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', true);
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const step = zoneSaveStep(form, { times: false, rule: false }, fields, rule);
    if (step.kind !== 'ask') throw new Error(step.kind);
    expect(step.question.change).toEqual(clockChangeOf(ASK, head, rule));
    // The question's words name the series' start.
    expect(step.question.start).toBe(head);
    expect(step.question.occurrenceOf?.start).toBe(head);
    // "Wie die Regel sagt": Mondays at 05:00 in Tokyo; the series' start and
    // the occurrence each move to their Monday.
    const asRule = step.question.change.asRule;
    if (asRule.outcome !== 'changed') throw new Error(asRule.outcome);
    const applied = appliedAnswer(step.state, fields, asRule, step.question);
    expect(applied?.answer).toEqual(asRule);
    expect([at(applied?.fields.start.at), at(applied?.fields.end.at)]).toEqual([
      '2026-12-06T20:00:00.000Z',
      '2026-12-06T21:00:00.000Z',
    ]);
    expect([applied?.startMoved, at(applied?.baselineStart)]).toEqual([true, '2026-12-06T20:00:00.000Z']);
    // "Wo die Termine jetzt liegen": the occurrence stays where it is.
    const asNow = appliedAnswer(step.state, fields, step.question.change.asNow, step.question);
    expect(at(asNow?.fields.start.at)).toBe('2026-12-07T20:00:00.000Z');
    expect([asNow?.startMoved, at(asNow?.baselineStart)]).toEqual([false, '2026-12-07T20:00:00.000Z']);
    // Without the series, the occurrence would jump to the series' start.
    const plain = { ...step.question, occurrenceOf: null };
    expect(at(appliedAnswer(step.state, fields, asRule, plain)?.fields.start.at)).toBe(at(asRule.start));
  });

  it("the series' first occurrence goes where the answer puts the series' start", () => {
    // Weekdays at 21:00 in Berlin since Monday 2 November: in Tokyo the
    // series starts on Tuesday, 05:00. "Wie die Regel sagt" keeps that start
    // where it is and moves every other occurrence back a day.
    const head = '2026-11-02T20:00:00Z';
    const rule = series('FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR', head);
    const ask = (start: string, end: string) => {
      const fields = fieldsAt(start, end, TOKYO);
      const step = zoneSaveStep(occurrenceForm(start, end, true), { times: false, rule: false }, fields, rule);
      if (step.kind !== 'ask') throw new Error(step.kind);
      const asRule = step.question.change.asRule;
      if (asRule.outcome !== 'changed') throw new Error(asRule.outcome);
      return { asRule, applied: appliedAnswer(step.state, fields, asRule, step.question) };
    };
    const first = ask(head, '2026-11-02T21:00:00Z');
    expect(at(first.asRule.start)).toBe(at(head));
    expect([at(first.applied?.fields.start.at), first.applied?.startMoved]).toEqual([at(head), false]);
    // The Wednesday after it moves to the Wednesday at 05:00 in Tokyo.
    const wednesday = ask('2026-11-04T20:00:00Z', '2026-11-04T21:00:00Z');
    expect(at(wednesday.applied?.fields.start.at)).toBe('2026-11-03T20:00:00.000Z');
  });

  it('a changed occurrence keeps its own times; the others move', () => {
    // Daily at 10:00 in Berlin since July: in Tokyo 17:00. Moved there, every
    // winter occurrence stands an hour earlier; a changed one keeps its own
    // times, as the save moves only its slot (95a).
    const head = '2026-07-01T08:00:00Z';
    const changed = pickTokyo('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', series('FREQ=DAILY', head, true));
    if (changed.kind !== 'picked') throw new Error(changed.kind);
    expect(at(changed.applied?.fields.start.at)).toBe('2026-12-07T09:00:00.000Z');
    expect([changed.applied?.startMoved, at(changed.applied?.baselineStart)]).toEqual([
      false,
      '2026-12-07T09:00:00.000Z',
    ]);
    const plain = pickTokyo('2026-12-07T09:00:00Z', '2026-12-07T10:00:00Z', series('FREQ=DAILY', head));
    if (plain.kind !== 'picked') throw new Error(plain.kind);
    expect(at(plain.applied?.fields.start.at)).toBe('2026-12-07T08:00:00.000Z');
  });

  it('an answer that cannot be written applies nothing', () => {
    const fields = fieldsAt('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', TOKYO);
    const form = occurrenceForm('2026-12-07T20:00:00Z', '2026-12-07T21:00:00Z', true);
    const question = { rrule: 'FREQ=DAILY', occurrenceOf: null };
    expect(appliedAnswer(form.state, fields, { outcome: 'refused', reason: 'skipped_time' }, question)).toBeNull();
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
        fromOccurrence: null,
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
