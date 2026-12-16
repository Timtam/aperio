import { describe, expect, it } from 'vitest';

import i18n from '../i18n';
import {
  carryOfferFor,
  carryOfferText,
  carryTargetKey,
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
const kinds = (pairs: [CarryTarget, OccurrenceKind][]) =>
  new Map(pairs.map(([copy, kind]) => [carryTargetKey(copy), kind]));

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
    );
    expect(offer.from).toBe('occurrences');
    expect(offer.targets).toEqual([a, c]);
    expect(offer.noOccurrence).toEqual([b]);
    expect(offer.nothingToCarry).toBe(false);
    expect(offer.silent).toBe(false);
  });

  it('keeps a copy without a kind, or whose occurrence cannot be read, as one the carry reads again', () => {
    const offer = occurrenceOffer(plan(['title'], [a, b]), kinds([[b, 'unreadable']]));
    expect(offer.targets).toEqual([a, b]);
    expect(offer.noOccurrence).toEqual([]);
  });

  it('can only close where no copy has an occurrence there', () => {
    const offer = occurrenceOffer(plan(['title'], [a]), kinds([[a, 'no_occurrence']]));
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
    };
    const occurrences = { slotAllDay: false, kinds: { [carryTargetKey(a)]: 'no_occurrence' as const } };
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
      offer: occurrenceOffer(p, kinds([[b, 'no_occurrence']])),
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
      offer: occurrenceOffer(p, new Map()),
      zonesTo: null,
      ownClock: false,
      calendarName,
      t: de,
    });
    expect(offerMessage).not.toContain('Zeitzone');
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
    // A single has no series' rows to read.
    expect(read).toEqual(['ev-a', 'ev-b']);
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
