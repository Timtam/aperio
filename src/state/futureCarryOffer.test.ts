import { describe, expect, it } from 'vitest';

import i18n from '../i18n';
import {
  carryOfferFor,
  carryOfferText,
  carryTargetKey,
  carryZonesNamed,
  futureCarryFor,
  futureCopiesBeforeOffer,
  futureKindOf,
  futureOffer,
  type CarryableFields,
  type CarryField,
  type CarryPlan,
  type CarryTarget,
  type FutureCopiesAsked,
  type FutureKind,
  type FutureZoneVerdict,
  type ShiftRefusal,
} from '@aperio/shared';

/**
 * "Diesen und alle folgenden" carried to its copies, before anything is
 * written (DESIGN-event-time-zone.md, stage 3, step 3.9d-1): each copy is
 * asked what the carry does to it from the cut (`futureCarryFor`, through
 * `futureCopiesBeforeOffer`), and the offer cuts every copy with an
 * occurrence from there, names a copy with none, or whose rule cannot move,
 * once, and names the ones that do not get the zones with their reason.
 */

const de = i18n.getFixedT('de') as unknown as (key: string, values?: Record<string, unknown>) => string;
const NAMES: Record<string, string> = { a: 'Arbeit', b: 'Familie', c: 'Verein' };
const calendarName = (id: string) => NAMES[id] ?? id;

const target = (calendar_id: string): CarryTarget => ({
  calendar_id,
  event_id: `ev-${calendar_id}`,
  title: 'Wochenplanung',
  writable: true,
});
const plan = (changed: CarryField[], targets: CarryTarget[], skipped: CarryTarget[] = []): CarryPlan => ({
  changed,
  targets,
  skipped,
  worth_carrying: true,
});
/** Each copy's kind as asked, its zone verdict and its rule's refusal where
 *  given. */
const asked = (
  pairs: [CarryTarget, FutureKind][],
  verdicts: [CarryTarget, FutureZoneVerdict][] = [],
  rules: [CarryTarget, ShiftRefusal][] = [],
): Omit<FutureCopiesAsked, 'repeats'> => ({
  lost: {},
  kinds: Object.fromEntries(pairs.map(([copy, kind]) => [carryTargetKey(copy), kind])),
  verdicts: Object.fromEntries(verdicts.map(([copy, verdict]) => [carryTargetKey(copy), verdict])),
  rules: Object.fromEntries(rules.map(([copy, rule]) => [carryTargetKey(copy), rule])),
});

const BERLIN = 'Europe/Berlin';
const LONDON = 'Europe/London';
const NEW_YORK = 'America/New_York';
/** The series' cut: its third Monday, 10:00 in Berlin. */
const CUT = '2026-11-16T09:00:00.000Z';
const TODAY = '2026-11-28T12:00:00Z';
const device = { zone: BERLIN, unusable: [] };

const STOOD: CarryableFields = {
  title: 'Wochenplanung',
  start: CUT,
  end: '2026-11-16T10:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
  zone: { tzid: BERLIN, end_tzid: BERLIN },
};
/** The tail's end moved onto London alone (E7). */
const END_LONDON: CarryableFields = { ...STOOD, zone: { tzid: BERLIN, end_tzid: LONDON } };
/** The tail, all-day before, now at 15:00 in New York (T10). */
const TIMED: CarryableFields = {
  ...STOOD,
  start: '2026-11-16T20:00:00.000Z',
  end: '2026-11-16T21:00:00.000Z',
  zone: { tzid: NEW_YORK, end_tzid: NEW_YORK },
};
const TURNING: CarryField[] = ['start', 'end', 'all_day'];

const a = target('a');
const b = target('b');
const c = target('c');

describe('futureOffer', () => {
  it('cuts every copy with an occurrence from the cut, one nothing else reaches too, and is never silent', () => {
    const offer = futureOffer(
      plan(['end_zone'], [a, b, c]),
      asked(
        [
          [a, 'split'],
          [b, 'whole'],
          [c, 'single'],
        ],
        [
          [a, { outcome: 'unchanged' }],
          [b, { outcome: 'changed', tzid: BERLIN, end_tzid: LONDON }],
          [c, { outcome: 'refused', reason: 'not_a_series' }],
        ],
      ),
      END_LONDON,
      false,
    );
    expect(offer).toMatchObject({
      from: 'future',
      targets: [a, b, c],
      refused: [],
      // A single where the tail is a series: named once (K4), cut all the
      // same.
      notASeries: [c],
      noOccurrence: [],
      ruleCannotMove: [],
      nothingToCarry: false,
      silent: false,
    });
  });

  it('says in which copies occurrences changed on their own are lost', () => {
    const kinds: [CarryTarget, FutureKind][] = [
      [a, 'split'],
      [b, 'split'],
      [c, 'split'],
    ];
    const lost = { [carryTargetKey(a)]: 1, [carryTargetKey(c)]: 3 };
    const copies = plan(['title'], [a, b, c]);
    const offer = futureOffer(copies, { ...asked(kinds), lost }, STOOD, false);
    expect(offer.targets).toEqual([a, b, c]);
    const { offerMessage, zoneReasons } = carryOfferText({
      plan: copies,
      offer,
      zonesTo: null,
      ownClock: false,
      calendarName,
      t: de,
    });
    expect(offerMessage).toContain('In 2 Kopien gehen Änderungen an einzelnen Terminen verloren.');
    expect(zoneReasons).toEqual([
      'In Arbeit geht die Änderung an einem einzeln geänderten Termin verloren.',
      'In Verein gehen die Änderungen an 3 einzeln geänderten Terminen verloren.',
    ]);
  });

  it('names a copy with no occurrence from the cut, and one whose rule cannot move, once, and writes neither', () => {
    const offer = futureOffer(
      plan(['start', 'end'], [a, b, c]),
      asked(
        [
          [a, 'no_occurrence'],
          [b, 'rule_cannot_move'],
          [c, 'split'],
        ],
        [
          [b, { outcome: 'unchanged' }],
          [c, { outcome: 'unchanged' }],
        ],
        [[b, 'ordinal_weekday']],
      ),
      STOOD,
      false,
    );
    expect(offer).toMatchObject({
      targets: [c],
      noOccurrence: [a],
      ruleCannotMove: [{ target: b, rule: 'ordinal_weekday' }],
      nothingToCarry: false,
    });
    // Neither of them can be written: the offer can only close.
    expect(
      futureOffer(
        plan(['start', 'end'], [a, b]),
        asked(
          [
            [a, 'no_occurrence'],
            [b, 'rule_cannot_move'],
          ],
          [],
          [[b, 'ordinal_weekday']],
        ),
        STOOD,
        false,
      ),
    ).toMatchObject({ targets: [], nothingToCarry: true, silent: false });
  });

  it('keeps a copy whose read failed, or whose cut cannot be read, among the ones it writes', () => {
    // The carry reads each again and reports it.
    const offer = futureOffer(plan(['title'], [a, b]), asked([[b, 'unreadable']]), STOOD, false);
    expect(offer.targets).toEqual([a, b]);
    expect(offer.nothingToCarry).toBe(false);
  });

  it("keeps a series' times where it would turn timed without the zones, not a single's (K12)", () => {
    const p = plan(TURNING, [a, b]);
    const offer = futureOffer(
      p,
      asked(
        [
          [a, 'split'],
          [b, 'single'],
        ],
        [
          [a, { outcome: 'refused', reason: 'zone_not_storable' }],
          [b, { outcome: 'refused', reason: 'zones_read_only' }],
        ],
      ),
      TIMED,
      false,
    );
    expect(offer.refused).toEqual([
      { target: a, verdict: { outcome: 'refused', reason: 'zone_not_storable' }, timesStay: true },
      { target: b, verdict: { outcome: 'refused', reason: 'zones_read_only' }, timesStay: false },
    ]);
    const { zoneReasons } = carryOfferText({
      plan: p,
      offer,
      zonesTo: TIMED.zone ?? null,
      ownClock: false,
      calendarName,
      t: de,
    });
    // The series stays all-day with the texts; the single gets its times.
    expect(zoneReasons[0]).toContain('Die Kopie in Arbeit bekommt die Zeitzone nicht');
    expect(zoneReasons[0]).toContain('Ihre Zeiten bleiben.');
    expect(zoneReasons[1]).toContain('Die Kopie in Familie bekommt die Zeitzone nicht');
    expect(zoneReasons[1]).not.toContain('Ihre Zeiten bleiben');
  });

  it("names a single on a new event's zone with it (K12), unless that is the tail's clock", () => {
    const onBerlin = asked(
      [[a, 'single']],
      [[a, { outcome: 'onDefault', tzid: BERLIN, end_tzid: BERLIN, reason: 'not_a_series' }]],
    );
    expect(futureOffer(plan(TURNING, [a]), onBerlin, TIMED, false).onDefault).toHaveLength(1);
    expect(
      futureOffer(
        plan(TURNING, [a]),
        onBerlin,
        { ...TIMED, zone: { tzid: BERLIN, end_tzid: BERLIN } },
        false,
      ).onDefault,
    ).toEqual([]);
  });
});

describe('futureOffer after a zone picked for the tail (3.9d-2: K5, K8, K13)', () => {
  /** A copy's tail moved onto New York, its first occurrence `zoneDays`
   *  days on. */
  const onNewYork = (zoneDays: number): FutureZoneVerdict => ({
    outcome: 'changed',
    rrule: 'FREQ=WEEKLY;COUNT=8',
    start: CUT,
    end: '2026-11-16T10:00:00.000Z',
    exceptions: [],
    tzid: NEW_YORK,
    end_tzid: NEW_YORK,
    shiftMinutes: -360,
    zoneDays,
  });
  const TAIL_NY: CarryableFields = { ...STOOD, zone: { tzid: NEW_YORK, end_tzid: NEW_YORK } };
  const PICKED: CarryField[] = ['start_zone', 'end_zone'];

  it('says how many days each copy moves, keeps the times of a series that does not take the zone, and names a single once', () => {
    const d = target('d');
    const offer = futureOffer(
      plan(PICKED, [a, b, c, d]),
      asked(
        [
          [a, 'split'],
          [b, 'whole'],
          [c, 'split'],
          [d, 'single'],
        ],
        [
          [a, onNewYork(-1)],
          [b, onNewYork(-1)],
          [c, { outcome: 'refused', reason: 'zone_not_storable' }],
          [d, { outcome: 'refused', reason: 'not_a_series' }],
        ],
      ),
      TAIL_NY,
      true,
    );
    expect(offer).toMatchObject({
      from: 'future',
      // Every copy is cut, the one that does not take the zone too.
      targets: [a, b, c, d],
      days: [{ days: -1, count: 2 }],
      // Its occurrences stay where they are: it gets the texts only (146a).
      refused: [{ target: c, timesStay: true }],
      // A single gets your own move, not the zone (K13).
      notASeries: [d],
      silent: false,
    });
    const { offerMessage, zoneReasons } = carryOfferText({
      plan: plan(PICKED, [a, b, c, d]),
      offer,
      zonesTo: TAIL_NY.zone ?? null,
      ownClock: false,
      calendarName,
      t: de,
    });
    expect(offerMessage).toContain('Bei 2 Kopien liegen die Termine danach einen Tag früher.');
    expect(offerMessage).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    expect(zoneReasons[0]).toMatch(/^Die Kopie in Verein bekommt die Zeitzone nicht: .*\. Ihre Zeiten bleiben\.$/);
    expect(zoneReasons).toContain('Die Kopie in d ist dort keine Serie; die Zeitzone gilt für sie nicht.');
  });

  it('keeps no times where no zone was picked and the tail did not turn timed', () => {
    const offer = futureOffer(
      plan(['end_zone'], [c]),
      asked([[c, 'split']], [[c, { outcome: 'refused', reason: 'end_zone' }]]),
      END_LONDON,
      false,
    );
    expect(offer.refused).toEqual([
      { target: c, verdict: { outcome: 'refused', reason: 'end_zone' }, timesStay: false },
    ]);
  });
});

describe('carryOfferText for "Diesen und alle folgenden"', () => {
  it('says a copy with no occurrence from the cut, and one whose rule cannot move, in the question and by calendar', () => {
    const p = plan(['start', 'end'], [a, b, c]);
    const offer = futureOffer(
      p,
      asked(
        [
          [a, 'no_occurrence'],
          [b, 'rule_cannot_move'],
          [c, 'split'],
        ],
        [[c, { outcome: 'unchanged' }]],
        [[b, 'ordinal_weekday']],
      ),
      STOOD,
      false,
    );
    const { offerMessage, zoneReasons } = carryOfferText({
      plan: p,
      offer,
      zonesTo: STOOD.zone ?? null,
      ownClock: false,
      calendarName,
      t: de,
    });
    expect(offerMessage).toContain('Eine Kopie hat ab dieser Stelle keinen Termin mehr.');
    expect(offerMessage).toContain('Bei einer Kopie kann die Wiederholung nicht mitwandern.');
    expect(zoneReasons).toEqual([
      'Die Kopie in Arbeit hat ab dieser Stelle keinen Termin mehr; sie bleibt, wie sie ist.',
      `Die Kopie in Familie bleibt, wie sie ist, denn ihre Wiederholung kann nicht mit dem neuen Datum oder der neuen Uhrzeit wandern: ${de(
        'dialogs.moveScope.refusal.ordinal_weekday',
      )}.`,
    ]);
  });

  it('counts a skipped copy among the ones without the zone only where a zone changed', () => {
    const text = (changed: CarryField[], after: CarryableFields) => {
      const p = plan(changed, [a], [b]);
      return carryOfferText({
        plan: p,
        offer: futureOffer(p, asked([[a, 'split']], [[a, { outcome: 'unchanged' }]]), after, false),
        zonesTo: after.zone ?? null,
        ownClock: false,
        calendarName,
        t: de,
      }).offerMessage;
    };
    expect(text(['title'], { ...STOOD, title: 'Wochenplanung kurz' })).not.toContain(
      'bekommt die Zeitzone nicht',
    );
    expect(text(['end_zone'], END_LONDON)).toContain('Eine Kopie bekommt die Zeitzone nicht.');
  });
});

describe('futureCopiesBeforeOffer', () => {
  interface Row extends CarryableFields {
    id: string;
    calendar_id: string;
    recurrence: { rrule: string; exceptions: string[] } | null;
    tzid?: string | null;
    end_tzid?: string | null;
  }
  /** A weekly Monday series at 10:00 in Berlin, ten from 2 November. */
  const series = (over: Partial<Row> = {}): Row => ({
    id: 'copy',
    calendar_id: 'a',
    title: 'Wochenplanung',
    start: '2026-11-02T09:00:00.000Z',
    end: '2026-11-02T10:00:00.000Z',
    all_day: false,
    location: 'Raum 3',
    description: null,
    recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
    tzid: BERLIN,
    end_tzid: BERLIN,
    ...over,
  });

  it("asks each copy what the cut does to it, through the core, and leaves a failed read without a kind", async () => {
    const copies: Record<string, Row> = {
      a: series(),
      b: series({ id: 'single', calendar_id: 'b', start: CUT, end: STOOD.end, recurrence: null }),
      // Its two Mondays are over before the cut.
      c: series({ calendar_id: 'c', recurrence: { rrule: 'FREQ=WEEKLY;COUNT=2', exceptions: [] } }),
    };
    const d = target('d');
    const rowsRead: string[] = [];
    const future = await futureCopiesBeforeOffer({
      plan: plan(['end_zone'], [a, b, c, d]),
      cutoffIso: CUT,
      before: STOOD,
      after: END_LONDON,
      repeats: true,
      zoneMove: null,
      calendarOf: () => ({}),
      read: async (_eventId, calendarId) => {
        if (calendarId === 'd') throw new Error('offline');
        return copies[calendarId];
      },
      rowsOf: async (copy) => {
        rowsRead.push(copy.calendar_id);
        return [];
      },
      today: TODAY,
      device,
    });
    expect(future.repeats).toBe(true);
    expect(future.kinds).toEqual({
      [carryTargetKey(a)]: 'split',
      [carryTargetKey(b)]: 'single',
      [carryTargetKey(c)]: 'no_occurrence',
    });
    expect(future.verdicts).toEqual({
      [carryTargetKey(a)]: { outcome: 'changed', tzid: BERLIN, end_tzid: LONDON },
      [carryTargetKey(b)]: { outcome: 'refused', reason: 'not_a_series' },
    });
    expect(future.rules).toEqual({});
    // A single has no series' rows to read.
    expect(rowsRead).toEqual(['a', 'c']);
  });

  it('tells a series the zones of a tail that stopped repeating are not for it, and gives them to a single (K4)', async () => {
    const copies: Record<string, Row> = {
      a: series(),
      b: series({ id: 'single', calendar_id: 'b', start: CUT, end: STOOD.end, recurrence: null }),
    };
    const future = await futureCopiesBeforeOffer({
      plan: plan(['end_zone'], [a, b]),
      cutoffIso: CUT,
      before: STOOD,
      after: END_LONDON,
      repeats: false,
      zoneMove: null,
      calendarOf: () => ({}),
      read: async (_eventId, calendarId) => copies[calendarId],
      rowsOf: async () => [],
      today: TODAY,
      device,
    });
    expect(future.repeats).toBe(false);
    expect(future.verdicts).toEqual({
      [carryTargetKey(a)]: { outcome: 'refused', reason: 'a_series' },
      [carryTargetKey(b)]: { outcome: 'changed', tzid: BERLIN, end_tzid: LONDON },
    });
    // The series is named once as the other kind, and cut all the same.
    expect(futureOffer(plan(['end_zone'], [a, b]), future, END_LONDON, false)).toMatchObject({
      targets: [a, b],
      aSeries: [a],
      notASeries: [],
      refused: [],
    });
  });

  it('keeps why a rule cannot move with its new date (193)', async () => {
    // The second Monday of each month, moved a day on: no second Monday.
    const copy = series({
      start: '2026-11-09T09:00:00.000Z',
      end: '2026-11-09T10:00:00.000Z',
      recurrence: { rrule: 'FREQ=MONTHLY;BYDAY=2MO;COUNT=6', exceptions: [] },
    });
    const future = await futureCopiesBeforeOffer({
      plan: plan(['start', 'end'], [a]),
      cutoffIso: CUT,
      before: STOOD,
      after: { ...STOOD, start: '2026-11-17T09:00:00.000Z', end: '2026-11-17T10:00:00.000Z' },
      repeats: true,
      zoneMove: null,
      calendarOf: () => ({}),
      read: async () => copy,
      rowsOf: async () => [],
      today: TODAY,
      device,
    });
    expect(future.kinds).toEqual({ [carryTargetKey(a)]: 'rule_cannot_move' });
    expect(future.verdicts).toEqual({ [carryTargetKey(a)]: { outcome: 'unchanged' } });
    expect(future.rules[carryTargetKey(a)]).toBe('ordinal_weekday');
  });

  it('is the kind of `futureCarryFor` (futureKindOf)', () => {
    const carry = futureCarryFor({
      copy: series(),
      cutoffIso: 'no instant',
      rows: [],
      calendar: {},
      before: STOOD,
      after: STOOD,
      changed: ['title'],
      repeats: true,
      zoneMove: null,
      today: TODAY,
      device,
    });
    expect(futureKindOf(carry)).toBe('unreadable');
  });
});

describe('carryOfferFor and carryZonesNamed for "Diesen und alle folgenden"', () => {
  const future: FutureCopiesAsked = {
    repeats: true,
    kinds: { [carryTargetKey(a)]: 'split' },
    verdicts: {},
    rules: {},
    lost: {},
  };
  const input = {
    plan: plan(['title'], [a]),
    after: STOOD,
    zoneMoved: false,
    zoneVerdicts: null,
    copyZones: null,
    occurrences: null,
  };

  it('makes the offer where the copies were asked, and none past the tail', () => {
    expect(carryOfferFor({ ...input, scope: 'future', future })?.from).toBe('future');
    expect(carryOfferFor({ ...input, scope: 'future', future: null })).toBeNull();
    expect(carryOfferFor({ ...input, scope: 'series', future })).toBeNull();
    expect(carryOfferFor({ ...input, scope: 'occurrence', future })).toBeNull();
  });

  it("names the tail's zones, an edge without one as the device's clock where it stopped repeating", () => {
    const named = (asked: FutureCopiesAsked | null) =>
      carryZonesNamed({ zoneMove: null, copyZones: null, occurrences: null, future: asked, after: END_LONDON });
    expect(named(future)).toEqual({ zonesTo: END_LONDON.zone, ownClock: false });
    expect(named({ ...future, repeats: false })).toEqual({ zonesTo: END_LONDON.zone, ownClock: true });
    expect(named(null)).toEqual({ zonesTo: null, ownClock: false });
  });
});
