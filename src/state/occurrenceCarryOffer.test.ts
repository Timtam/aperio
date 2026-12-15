import { describe, expect, it } from 'vitest';

import i18n from '../i18n';
import {
  carryOfferFor,
  carryOfferText,
  carryTargetKey,
  carryZonesNamed,
  deviceZoneFacts,
  occurrenceCopiesBeforeOffer,
  occurrenceKindOf,
  occurrenceOffer,
  overrideIdFor,
  seriesAllDayOf,
  type CarryableFields,
  type CarryField,
  type CarryPlan,
  type CarryTarget,
  type CopyZones,
  type OccurrenceCopiesAsked,
  type OccurrenceKind,
} from '@aperio/shared';

/**
 * "Nur diesen Termin" carried to its copies, before anything is written
 * (DESIGN-event-time-zone.md, stage 3, step 3.9b: K9 to K11): each copy is
 * asked what the carry does to it (`occurrenceCarryFor`, through
 * `occurrenceCopiesBeforeOffer`), and the offer names a copy with no
 * occurrence there once and leaves it out of the ones it writes.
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
/** Each copy's kind as asked, and its zone verdict where one is given. */
const kinds = (
  pairs: [CarryTarget, OccurrenceKind][],
  verdicts: [CarryTarget, CopyZones][] = [],
): Pick<OccurrenceCopiesAsked, 'kinds' | 'verdicts'> => ({
  kinds: Object.fromEntries(pairs.map(([copy, kind]) => [carryTargetKey(copy), kind])),
  verdicts: Object.fromEntries(verdicts.map(([copy, verdict]) => [carryTargetKey(copy), verdict])),
});

const SLOT = '2026-08-24T08:00:00.000Z';
const STOOD: CarryableFields = {
  title: 'Wochenplanung',
  start: SLOT,
  end: '2026-08-24T09:00:00.000Z',
  all_day: false,
  location: null,
  description: null,
};
const MOVED: CarryableFields = { ...STOOD, start: '2026-08-24T09:00:00.000Z', end: '2026-08-24T10:00:00.000Z' };
/** The changed occurrence's zones after the save: London's, both edges. */
const LONDON = { tzid: 'Europe/London', end_tzid: 'Europe/London' };

/** A weekly series from 17 August at 08:00 UTC, in `calendar_id`. */
const series = (calendar_id: string, over: Record<string, unknown> = {}) => ({
  id: `ev-${calendar_id}`,
  calendar_id,
  title: 'Wochenplanung',
  description: null,
  location: null,
  start: '2026-08-17T08:00:00.000Z',
  end: '2026-08-17T09:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] as string[] },
  tzid: null as string | null,
  end_tzid: null as string | null,
  ...over,
});

describe('the offer of "Nur diesen Termin" (occurrenceOffer)', () => {
  const a = target('a');
  const b = target('b');
  const c = target('c');

  it('names a copy with no occurrence there once, and writes the rest (K11)', () => {
    const offer = occurrenceOffer(
      plan(['start', 'end'], [a, b, c]),
      kinds([
        [a, 'in-place'],
        [b, 'no_occurrence'],
        [c, 'single'],
      ]),
      MOVED,
    );
    expect(offer.from).toBe('occurrences');
    expect(offer.targets).toEqual([a, c]);
    expect(offer.noOccurrence).toEqual([b]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it('keeps a copy without a kind, or whose occurrence cannot be read, as one the carry reads again', () => {
    const offer = occurrenceOffer(plan(['title'], [a, b]), kinds([[b, 'unreadable']]), MOVED);
    expect(offer.targets).toEqual([a, b]);
    expect(offer.noOccurrence).toEqual([]);
  });

  it('can only close where no copy has an occurrence there', () => {
    const offer = occurrenceOffer(plan(['title'], [a]), kinds([[a, 'no_occurrence']]), MOVED);
    expect(offer.targets).toEqual([]);
    expect(offer.nothingToCarry).toBe(true);
  });

  it('is the offer for "Nur diesen Termin" only, where the copies were asked', () => {
    const input = {
      plan: plan(['title'], [a]),
      after: MOVED,
      zoneMoved: false,
      zoneVerdicts: null,
      copyZones: null,
      future: null,
    };
    const occurrences = {
      slotAllDay: false,
      kinds: { [carryTargetKey(a)]: 'no_occurrence' as const },
      verdicts: {},
    };
    expect(carryOfferFor({ ...input, scope: 'occurrence', occurrences })?.noOccurrence).toEqual([a]);
    expect(carryOfferFor({ ...input, scope: 'occurrence', occurrences: null })).toBeNull();
    expect(carryOfferFor({ ...input, scope: 'series', occurrences })).toBeNull();
    expect(carryOfferFor({ ...input, scope: 'future', occurrences })).toBeNull();
  });
});

describe('what the offer of "Nur diesen Termin" says (carryOfferText)', () => {
  const a = target('a');
  const b = target('b');

  it('counts the copies it writes, and names the ones with no occurrence there', () => {
    const p = plan(['start', 'end'], [a, b]);
    const { offerMessage, zoneReasons } = carryOfferText({
      plan: p,
      offer: occurrenceOffer(p, kinds([[b, 'no_occurrence']]), MOVED),
      zonesTo: null,
      ownClock: false,
      calendarName,
      t: de,
    });
    // The question counts the one copy written, not the one left alone.
    expect(offerMessage).toContain('ein weiteres Mal');
    expect(offerMessage).toContain('Eine Kopie hat dort keinen Termin.');
    expect(offerMessage).not.toContain('Zeitzone');
    expect(zoneReasons).toEqual([
      'Die Kopie in Familie hat keinen Termin, der diesem entspricht; sie bleibt, wie sie ist.',
    ]);
  });

  it('names a skipped copy as skipped, never as one without the time zone', () => {
    const p = plan(['title'], [a], [b]);
    const { offerMessage } = carryOfferText({
      plan: p,
      offer: occurrenceOffer(p, kinds([]), MOVED),
      zonesTo: null,
      ownClock: false,
      calendarName,
      t: de,
    });
    expect(offerMessage).not.toContain('Zeitzone');
  });
});

describe('the zone of "Nur diesen Termin" in the offer (3.9c: K5, E11, K12)', () => {
  const a = target('a');
  const b = target('b');
  const c = target('c');
  const ZONES: CarryField[] = ['start_zone', 'end_zone'];
  const ZONED: CarryableFields = { ...STOOD, zone: LONDON };
  const takes: CopyZones = { outcome: 'changed', ...LONDON };
  const keepsSeries: CopyZones = { outcome: 'refused', reason: 'occurrence_zone' };
  const stands: CopyZones = { outcome: 'unchanged' };
  const text = (p: CarryPlan, offer: ReturnType<typeof occurrenceOffer>, after = ZONED) =>
    carryOfferText({ plan: p, offer, zonesTo: after.zone ?? null, ownClock: true, calendarName, t: de });

  it('writes a copy whose occurrence takes the zones, and names one whose calendar keeps its series\' zone', () => {
    const p = plan(ZONES, [a, b]);
    const offer = occurrenceOffer(
      p,
      kinds(
        [
          [a, 'in-place'],
          [b, 'in-place'],
        ],
        [
          [a, takes],
          [b, keepsSeries],
        ],
      ),
      ZONED,
    );
    expect(offer.targets).toEqual([a, b]);
    expect(offer.refused).toEqual([{ target: b, verdict: keepsSeries }]);
    // Whatever its zones, a copy's occurrence gets every other change.
    expect(offer.timesStay).toBe(false);
    expect(offer.nothingToCarry).toBe(false);
    const { offerMessage, zoneReasons } = text(p, offer);
    expect(offerMessage).toContain('Zeitzone: London');
    expect(offerMessage).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    expect(zoneReasons).toEqual([
      'Die Kopie in Familie bekommt die Zeitzone nicht: dieser Kalender hält einen Termin einer Serie auf der Zeitzone der Serie.',
    ]);
  });

  it('can only close where only the zones changed and no copy takes them', () => {
    const p = plan(ZONES, [a]);
    const offer = occurrenceOffer(
      p,
      kinds([[a, 'carve-out']], [[a, { outcome: 'refused', reason: 'carved_out' }]]),
      ZONED,
    );
    expect(offer.targets).toEqual([a]);
    expect(offer.nothingToCarry).toBe(true);
    expect(offer.silent).toBe(false);
  });

  it('writes a copy that does not get the zones where something else changed too', () => {
    const offer = occurrenceOffer(plan(['title', ...ZONES], [a]), kinds([[a, 'in-place']], [[a, keepsSeries]]), ZONED);
    expect(offer.targets).toEqual([a]);
    expect(offer.nothingToCarry).toBe(false);
  });

  it('leaves out a copy standing on the zones already, and asks nothing where every copy does', () => {
    const both = (verdictA: CopyZones, verdictB: CopyZones, p = plan(ZONES, [a, b])) =>
      occurrenceOffer(
        p,
        kinds(
          [
            [a, 'in-place'],
            [b, 'single'],
          ],
          [
            [a, verdictA],
            [b, verdictB],
          ],
        ),
        ZONED,
      );
    expect(both(stands, takes).targets).toEqual([b]);
    expect(both(stands, takes).silent).toBe(false);
    expect(both(stands, stands).silent).toBe(true);
    // Something else changed, a copy was skipped, or one has no occurrence
    // there: still asked.
    expect(both(stands, stands, plan(['title', ...ZONES], [a, b])).silent).toBe(false);
    expect(both(stands, stands, plan(ZONES, [a, b], [c])).silent).toBe(false);
    const none = occurrenceOffer(
      plan(ZONES, [a, b]),
      kinds(
        [
          [a, 'in-place'],
          [b, 'no_occurrence'],
        ],
        [[a, stands]],
      ),
      ZONED,
    );
    expect(none.silent).toBe(false);
    expect(none.noOccurrence).toEqual([b]);
  });

  it('keeps a copy without a verdict as one the carry asks again', () => {
    const offer = occurrenceOffer(plan(ZONES, [a]), kinds([[a, 'in-place']]), ZONED);
    expect(offer.targets).toEqual([a]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it("names a copy turning timed on a new event's zone, unless that is the changed occurrence's clock (K12)", () => {
    const p = plan(['all_day', 'start', 'end', ...ZONES], [a, b]);
    const berlin: CopyZones = {
      outcome: 'onDefault',
      tzid: 'Europe/Berlin',
      end_tzid: 'Europe/Berlin',
      reason: 'carved_out',
    };
    const london: CopyZones = { ...berlin, ...LONDON };
    const offer = occurrenceOffer(
      p,
      kinds(
        [
          [a, 'carve-out'],
          [b, 'carve-out'],
        ],
        [
          [a, berlin],
          [b, london],
        ],
      ),
      ZONED,
    );
    expect(offer.onDefault).toEqual([{ target: a, verdict: berlin }]);
    expect(offer.targets).toEqual([a, b]);
    expect(text(p, offer).zoneReasons).toEqual([
      'Die Kopie in Arbeit bekommt die Zeitzone nicht: dieser Kalender löst einen einzeln geänderten Termin als eigenen Termin aus der Serie heraus. Ihre Uhrzeiten stehen auf Berlin, wie bei einem neuen Termin dort.',
    ]);
  });

  it("names an edge without a zone as the device's clock, not as UTC (E10)", () => {
    const after: CarryableFields = { ...STOOD, zone: { tzid: 'Europe/London', end_tzid: null } };
    const p = plan(ZONES, [a]);
    const offer = occurrenceOffer(
      p,
      kinds([[a, 'in-place']], [[a, { outcome: 'changed', tzid: 'Europe/London', end_tzid: null }]]),
      after,
    );
    expect(text(p, offer, after).offerMessage).toContain('Zeitzone Beginn: London, Zeitzone Ende: keine eigene');
  });

  it("names the changed occurrence's zones, an edge without one as the device's clock (carryZonesNamed)", () => {
    const occurrences = { slotAllDay: false, kinds: {}, verdicts: {} };
    expect(
      carryZonesNamed({ zoneMove: null, copyZones: null, occurrences, future: null, after: ZONED }),
    ).toEqual({
      zonesTo: LONDON,
      ownClock: true,
    });
    // Not asked of its copies: no zones named.
    expect(
      carryZonesNamed({ zoneMove: null, copyZones: null, occurrences: null, future: null, after: ZONED }),
    ).toEqual({
      zonesTo: null,
      ownClock: false,
    });
  });

  it('counts a skipped copy among those without the zone only where a zone changed', () => {
    const zoned = plan(ZONES, [a], [b]);
    expect(text(zoned, occurrenceOffer(zoned, kinds([[a, 'in-place']], [[a, takes]]), ZONED)).offerMessage).toContain(
      'Eine Kopie bekommt die Zeitzone nicht.',
    );
    // Turned timed, the occurrence got zones to get (round 1 of 3.9c).
    const timed = plan(['start', 'end', 'all_day'], [a], [b]);
    expect(
      text(timed, occurrenceOffer(timed, kinds([[a, 'in-place']], [[a, takes]]), ZONED)).offerMessage,
    ).toContain('Eine Kopie bekommt die Zeitzone nicht.');
    const titled = plan(['title'], [a], [b]);
    expect(
      text(titled, occurrenceOffer(titled, kinds([[a, 'in-place']], [[a, stands]]), STOOD), STOOD).offerMessage,
    ).not.toContain('Zeitzone');
  });
});

describe('what "Nur diesen Termin" does to each copy, before the offer (occurrenceCopiesBeforeOffer)', () => {
  const a = target('a');
  const b = target('b');
  const c = target('c');
  const d = target('d');
  const copies: Record<string, ReturnType<typeof series>> = {
    a: series('a'),
    // Fortnightly: nothing on 24 August.
    b: series('b', { recurrence: { rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=5', exceptions: [] } }),
    // A single at the slot (K10).
    c: series('c', { recurrence: null, start: SLOT, end: STOOD.end }),
  };

  it("asks each copy with its series' rows, and leaves one whose read fails without a kind", async () => {
    const read: string[] = [];
    const asked = await occurrenceCopiesBeforeOffer({
      plan: plan(['start', 'end'], [a, b, c, d]),
      slot: SLOT,
      slotAllDay: false,
      before: STOOD,
      after: MOVED,
      calendarOf: (id) => (id === 'a' ? ({ stores_occurrence_exceptions: true } as never) : undefined),
      read: async (eventId) => {
        if (eventId === 'ev-d') throw new Error('offline');
        return copies[eventId.slice(3)];
      },
      rowsOf: async (copy) => {
        read.push(copy.id);
        return [];
      },
      device: deviceZoneFacts('Europe/Berlin', []),
    });
    expect(asked.slotAllDay).toBe(false);
    expect(asked.kinds).toEqual({
      [carryTargetKey(a)]: 'in-place',
      [carryTargetKey(b)]: 'no_occurrence',
      [carryTargetKey(c)]: 'single',
    });
    // No zone changed: each copy with an occurrence there stands as it is
    // (3.9c); one with none, or whose read failed, has no verdict.
    expect(asked.verdicts).toEqual({
      [carryTargetKey(a)]: { outcome: 'unchanged' },
      [carryTargetKey(c)]: { outcome: 'unchanged' },
    });
    // A single has no series' rows to read.
    expect(read).toEqual(['ev-a', 'ev-b']);
  });

  it("records how each copy's occurrence takes the changed one's zones (3.9c: E11, K9)", async () => {
    const asked = await occurrenceCopiesBeforeOffer({
      plan: plan(['start_zone', 'end_zone'], [a, b, c, d]),
      slot: SLOT,
      slotAllDay: false,
      before: { ...STOOD, zone: { tzid: null, end_tzid: null } },
      after: { ...STOOD, zone: LONDON },
      calendarOf: (id) =>
        ({
          // Keeps an occurrence's own zone inside its series.
          a: { stores_occurrence_exceptions: true, occurrence_zone: true },
          // Keeps it on the series' zone.
          b: { stores_occurrence_exceptions: true },
          // Carves it out.
          d: { stores_occurrence_exceptions: false },
        })[id] as never,
      read: async (eventId) => (eventId === 'ev-c' ? copies.c : series(eventId.slice(3))),
      rowsOf: async () => [],
      device: deviceZoneFacts('Europe/Berlin', []),
    });
    expect(asked.verdicts).toEqual({
      [carryTargetKey(a)]: { outcome: 'changed', ...LONDON },
      [carryTargetKey(b)]: { outcome: 'refused', reason: 'occurrence_zone' },
      [carryTargetKey(c)]: { outcome: 'changed', ...LONDON },
      [carryTargetKey(d)]: { outcome: 'refused', reason: 'carved_out' },
    });
  });

  it("asks with the rows read: an occurrence cancelled there is none (K11)", async () => {
    const cancelled = {
      ...series('a'),
      id: overrideIdFor('ev-a', SLOT),
      recurrence: null,
      cancelled: true,
    };
    const asked = await occurrenceCopiesBeforeOffer({
      plan: plan(['title'], [a]),
      slot: SLOT,
      slotAllDay: false,
      before: STOOD,
      after: MOVED,
      calendarOf: () => ({ stores_occurrence_exceptions: true }) as never,
      read: async () => copies.a,
      rowsOf: async () => [cancelled] as never,
      device: deviceZoneFacts('Europe/Berlin', []),
    });
    expect(asked.kinds).toEqual({ [carryTargetKey(a)]: 'no_occurrence' });
  });

  it("leaves a copy whose series' rows cannot be read without a kind", async () => {
    const asked = await occurrenceCopiesBeforeOffer({
      plan: plan(['title'], [a]),
      slot: SLOT,
      slotAllDay: false,
      before: STOOD,
      after: MOVED,
      calendarOf: () => undefined,
      read: async () => copies.a,
      rowsOf: async () => {
        throw new Error('offline');
      },
      device: deviceZoneFacts('Europe/Berlin', []),
    });
    expect(asked.kinds).toEqual({});
  });

  it('says why a copy gets nothing as its kind', () => {
    expect(occurrenceKindOf({ kind: 'none', reason: 'unreadable' })).toBe('unreadable');
    expect(occurrenceKindOf({ kind: 'none', reason: 'no_occurrence' })).toBe('no_occurrence');
  });
});

describe("whether the changed occurrence's series is all-day (seriesAllDayOf)", () => {
  const master = series('a', { all_day: true, start: '2026-08-17T00:00:00.000Z', end: '2026-08-18T00:00:00.000Z' });
  // The provider keeps this occurrence changed: made timed, earlier.
  const kept = { ...master, id: overrideIdFor('ev-a', '2026-08-24T00:00:00.000Z'), recurrence: null, all_day: false };

  it("reads the series of an occurrence the provider keeps changed, its own where that fails", async () => {
    const asked: string[][] = [];
    expect(
      await seriesAllDayOf(kept, async (eventId, calendarId) => {
        asked.push([eventId, calendarId]);
        return eventId === 'ev-a' ? master : kept;
      }),
    ).toBe(true);
    // Its series, in its calendar: not the occurrence itself.
    expect(asked).toEqual([['ev-a', kept.calendar_id]]);
    expect(await seriesAllDayOf(kept, async () => null)).toBe(false);
    expect(
      await seriesAllDayOf(kept, async () => {
        throw new Error('offline');
      }),
    ).toBe(false);
  });

  it('takes the occurrence as opened from the series as it is, without a read', async () => {
    let reads = 0;
    const opened = { ...master, start: '2026-08-24T00:00:00.000Z', end: '2026-08-25T00:00:00.000Z' };
    expect(
      await seriesAllDayOf(opened, async () => {
        reads += 1;
        return null;
      }),
    ).toBe(true);
    expect(reads).toBe(0);
  });
});
