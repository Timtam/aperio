import { describe, expect, it } from 'vitest';

import { occurrenceCarryFor, type CarryableFields, type CarryField } from '@aperio/shared';

/**
 * "Nur diesen Termin", carried to one copy (DESIGN-event-time-zone.md, 3.8b:
 * K5, K9 to K12), through the real core: which occurrence of the copy stands
 * for the changed one, how it is written (inside its series or carved out,
 * 79b), what a single copy and a series without that occurrence get, and the
 * zones each writes. Until now every copy was carved out at the changed
 * occurrence's slot.
 */

const SLOT = '2026-08-24T08:00:00.000Z';
const BERLIN = 'Europe/Berlin';
const NEW_YORK = 'America/New_York';
const LONDON = 'Europe/London';

interface Row extends CarryableFields {
  id: string;
  recurrence: { rrule: string; exceptions: string[] } | null;
  tzid?: string | null;
  end_tzid?: string | null;
  cancelled?: boolean;
  zones_read_only?: boolean;
  reminders?: string[];
}

/** The copy: a weekly Monday series at 08:00 UTC on Berlin, with a reminder
 *  of its own. */
const copy = (over: Partial<Row> = {}): Row => ({
  id: 'copy-1',
  title: 'Wochenplanung',
  start: '2026-08-03T08:00:00.000Z',
  end: '2026-08-03T09:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
  recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [] },
  tzid: BERLIN,
  end_tzid: BERLIN,
  reminders: ['-PT30M'],
  ...over,
});

/** The changed occurrence after its save: renamed, onto New York. */
const after = (over: Partial<CarryableFields> = {}): CarryableFields => ({
  title: 'Wochenplanung kurz',
  start: SLOT,
  end: '2026-08-24T09:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
  zone: { tzid: NEW_YORK, end_tzid: NEW_YORK },
  ...over,
});

/** The changed occurrence as it stood before the edit. */
const before = (over: Partial<CarryableFields> = {}): CarryableFields => ({
  title: 'Wochenplanung',
  start: SLOT,
  end: '2026-08-24T09:00:00.000Z',
  all_day: false,
  location: 'Raum 3',
  description: null,
  zone: { tzid: BERLIN, end_tzid: BERLIN },
  ...over,
});

const TITLE_AND_ZONE: CarryField[] = ['start_zone', 'end_zone', 'title'];

/** CalDAV, Google: a changed occurrence stays in its series, on its own zone. */
const keepsOccurrences = { stores_occurrence_exceptions: true, occurrence_zone: true };
/** Exchange, the device's calendar: a changed occurrence is carved out. */
const carvesOut = { stores_occurrence_exceptions: false, occurrence_zone: false };

const device = { zone: BERLIN, unusable: [] };

describe('occurrenceCarryFor', () => {
  it("writes inside the copy's series where its calendar keeps the occurrence (K9, K5)", () => {
    const carry = occurrenceCarryFor({
      copy: copy(),
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: keepsOccurrences,
      before: before(),
      after: after(),
      changed: TITLE_AND_ZONE,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'in-place',
      id: 'copy-1::rid::2026-08-24T08:00:00Z',
      slot: SLOT,
      zones: { tzid: NEW_YORK, end_tzid: NEW_YORK },
      verdict: { outcome: 'changed' },
    });
    if (carry.kind !== 'in-place') throw new Error('in place');
    expect(carry.row).toMatchObject({
      id: 'copy-1::rid::2026-08-24T08:00:00Z',
      title: 'Wochenplanung kurz',
      start: SLOT,
      end: '2026-08-24T09:00:00.000Z',
      location: 'Raum 3',
      recurrence: null,
      reminders: ['-PT30M'],
    });
  });

  it('carves out where its calendar keeps none, on the series zones (K9, E6)', () => {
    const carry = occurrenceCarryFor({
      copy: copy(),
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: carvesOut,
      before: before(),
      after: after(),
      changed: TITLE_AND_ZONE,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'carve-out',
      seriesId: 'copy-1',
      slot: SLOT,
      zones: { tzid: BERLIN, end_tzid: BERLIN },
      verdict: { outcome: 'refused', reason: 'carved_out' },
    });
    if (carry.kind !== 'carve-out') throw new Error('carved out');
    expect(carry.row).toMatchObject({ title: 'Wochenplanung kurz', start: SLOT, recurrence: null });
  });

  it('writes an occurrence changed before through its own id, on its own zone (E11)', () => {
    // Exchange keeps it as a row of its own and lists its slot among the
    // exceptions; Outlook moved it to 10:00.
    const series = copy({ recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [SLOT] } });
    const changedBefore: Row = {
      ...copy(),
      id: 'copy-1::rid::2026-08-24T08:00:00Z',
      start: '2026-08-24T10:00:00.000Z',
      end: '2026-08-24T11:00:00.000Z',
      recurrence: null,
    };
    const carry = occurrenceCarryFor({
      copy: series,
      slot: SLOT,
      slotAllDay: false,
      rows: [changedBefore],
      calendar: carvesOut,
      before: before(),
      after: after(),
      changed: TITLE_AND_ZONE,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'in-place',
      id: 'copy-1::rid::2026-08-24T08:00:00Z',
      zones: { tzid: BERLIN, end_tzid: BERLIN },
      verdict: { outcome: 'refused', reason: 'occurrence_zone' },
    });
    if (carry.kind !== 'in-place') throw new Error('in place');
    // Its own time stays: only the title changed besides the zone.
    expect(carry.row).toMatchObject({
      title: 'Wochenplanung kurz',
      start: '2026-08-24T10:00:00.000Z',
      end: '2026-08-24T11:00:00.000Z',
    });
  });

  it('keeps a copy own time a little apart, unless the edit moved it', () => {
    const early = copy({ start: '2026-08-03T07:45:00.000Z', end: '2026-08-03T09:00:00.000Z' });
    const kept = occurrenceCarryFor({
      copy: early,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: keepsOccurrences,
      before: before(),
      after: after({ zone: undefined }),
      changed: ['title'],
    });
    expect(kept).toMatchObject({
      kind: 'in-place',
      slot: '2026-08-24T07:45:00.000Z',
      row: { start: '2026-08-24T07:45:00.000Z', end: '2026-08-24T09:00:00.000Z' },
      verdict: { outcome: 'unchanged' },
    });
    const moved = occurrenceCarryFor({
      copy: early,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: keepsOccurrences,
      before: before(),
      after: after({ start: '2026-08-24T10:00:00.000Z', end: '2026-08-24T11:00:00.000Z', zone: undefined }),
      changed: ['start', 'end'],
    });
    expect(moved).toMatchObject({
      kind: 'in-place',
      row: { start: '2026-08-24T10:00:00.000Z', end: '2026-08-24T11:00:00.000Z' },
    });
  });

  it('writes a single near the occurrence as the single it is (K10)', () => {
    const single = copy({
      id: 'single-1',
      start: '2026-08-24T07:45:00.000Z',
      end: '2026-08-24T09:00:00.000Z',
      recurrence: null,
    });
    const carry = occurrenceCarryFor({
      copy: single,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: carvesOut,
      before: before(),
      after: after(),
      changed: TITLE_AND_ZONE,
      device,
    });
    expect(carry).toMatchObject({
      kind: 'single',
      row: { id: 'single-1', title: 'Wochenplanung kurz', start: '2026-08-24T07:45:00.000Z' },
      zones: { tzid: NEW_YORK, end_tzid: NEW_YORK },
      verdict: { outcome: 'changed' },
    });
  });

  it('writes nothing to a single on another day, or a series without that occurrence (K11)', () => {
    const elsewhere = copy({
      start: '2026-08-31T08:00:00.000Z',
      end: '2026-08-31T09:00:00.000Z',
      recurrence: null,
    });
    const fortnightly = copy({ recurrence: { rrule: 'FREQ=WEEKLY;INTERVAL=2;COUNT=10', exceptions: [] } });
    const deleted = copy({ recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [SLOT] } });
    for (const one of [elsewhere, fortnightly, deleted]) {
      expect(
        occurrenceCarryFor({
          copy: one,
          slot: SLOT,
          slotAllDay: false,
          rows: [],
          calendar: keepsOccurrences,
          before: before(),
          after: after(),
          changed: TITLE_AND_ZONE,
          device,
        }),
      ).toEqual({ kind: 'none', reason: 'no_occurrence' });
    }
  });

  it('finds a single an earlier carry moved with the occurrence (K10)', () => {
    // The occurrence was moved to 22:00 before, and the single with it; its
    // slot stays 08:00, fourteen hours away.
    const moved = copy({
      id: 'single-1',
      start: '2026-08-24T22:00:00.000Z',
      end: '2026-08-24T23:00:00.000Z',
      recurrence: null,
    });
    const carry = occurrenceCarryFor({
      copy: moved,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: carvesOut,
      before: before({ start: '2026-08-24T22:00:00.000Z', end: '2026-08-24T23:00:00.000Z' }),
      after: after({ start: '2026-08-24T22:00:00.000Z', end: '2026-08-24T23:00:00.000Z', zone: undefined }),
      changed: ['title'],
    });
    expect(carry).toMatchObject({
      kind: 'single',
      row: { id: 'single-1', title: 'Wochenplanung kurz', start: '2026-08-24T22:00:00.000Z' },
    });
  });

  it('finds a single this carry wrote already, its answer lost (K10)', () => {
    // The occurrence moved to Tuesday; the first pass moved the single there
    // and lost the answer. A retry reads it a day from the slot and from
    // where the occurrence stood, and writes it again.
    const written = copy({
      id: 'single-1',
      start: '2026-08-25T08:00:00.000Z',
      end: '2026-08-25T09:00:00.000Z',
      recurrence: null,
    });
    const carry = occurrenceCarryFor({
      copy: written,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: carvesOut,
      before: before(),
      after: after({ start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z', zone: undefined }),
      changed: ['start', 'end'],
    });
    expect(carry).toMatchObject({
      kind: 'single',
      row: { id: 'single-1', start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' },
    });
  });

  it('gives a copy at its own hour both new instants where only one edge changed', () => {
    // An hour later than the changed one, which now ends at 08:30: its own
    // start with that end would end before it starts.
    const later = copy({ start: '2026-08-03T09:00:00.000Z', end: '2026-08-03T10:00:00.000Z' });
    const carry = occurrenceCarryFor({
      copy: later,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: keepsOccurrences,
      before: before(),
      after: after({ end: '2026-08-24T08:30:00.000Z', zone: undefined }),
      changed: ['end'],
    });
    expect(carry).toMatchObject({
      kind: 'in-place',
      slot: '2026-08-24T09:00:00.000Z',
      row: { start: SLOT, end: '2026-08-24T08:30:00.000Z' },
    });
  });

  it("gives an all-day series' occurrence carved out and turning timed a new event's zone (K9, K12)", () => {
    const local = (day: number) => new Date(2026, 7, day).toISOString();
    const allDay = copy({
      start: local(3),
      end: local(4),
      all_day: true,
      tzid: null,
      end_tzid: null,
    });
    const carry = occurrenceCarryFor({
      copy: allDay,
      slot: local(24),
      slotAllDay: true,
      rows: [],
      calendar: carvesOut,
      before: before({ start: local(24), end: local(25), all_day: true, zone: undefined }),
      after: after(),
      changed: ['start', 'end', 'all_day'],
      device,
    });
    expect(carry).toMatchObject({
      kind: 'carve-out',
      slot: local(24),
      row: { all_day: false, start: SLOT, end: '2026-08-24T09:00:00.000Z' },
      zones: { tzid: BERLIN, end_tzid: BERLIN },
      verdict: { outcome: 'onDefault', reason: 'carved_out' },
    });
  });

  it("pairs an all-day series with an afternoon's occurrence on its day", () => {
    // A meeting at 15:00 on this device, copied as a daily all-day series:
    // Monday's, not Tuesday's, whose midnight is nearer.
    const local = (day: number, hour = 0) => new Date(2026, 7, day, hour).toISOString();
    const allDay = copy({
      start: local(3),
      end: local(4),
      all_day: true,
      tzid: null,
      end_tzid: null,
      recurrence: { rrule: 'FREQ=DAILY;COUNT=60', exceptions: [] },
    });
    const carry = occurrenceCarryFor({
      copy: allDay,
      slot: local(24, 15),
      slotAllDay: false,
      rows: [],
      calendar: keepsOccurrences,
      before: before({ start: local(24, 15), end: local(24, 16) }),
      after: after({ start: local(24, 15), end: local(24, 16), zone: undefined }),
      changed: ['title'],
    });
    expect(carry).toMatchObject({ kind: 'in-place', slot: local(24), row: { all_day: true } });
  });

  it('reads the zones of an occurrence changed before, not its series (E11, E6)', () => {
    // Google keeps it inside the series, on a zone of its own, under an id
    // of its own making.
    const changedBefore: Row = {
      ...copy(),
      id: 'copy-1::rid::2026-08-24T08:00:00.000Z',
      tzid: LONDON,
      end_tzid: LONDON,
      recurrence: null,
    };
    const carry = occurrenceCarryFor({
      copy: copy(),
      slot: SLOT,
      slotAllDay: false,
      rows: [changedBefore],
      calendar: keepsOccurrences,
      before: before(),
      after: after({ zone: { tzid: LONDON, end_tzid: LONDON } }),
      changed: ['start_zone', 'end_zone', 'title'],
    });
    // Already on London: nothing travels, and it stays as it was read.
    expect(carry).toMatchObject({
      kind: 'in-place',
      id: 'copy-1::rid::2026-08-24T08:00:00.000Z',
      zones: { tzid: LONDON, end_tzid: LONDON },
      verdict: { outcome: 'unchanged' },
    });
  });

  it('names a slot that is no instant as unreadable', () => {
    expect(
      occurrenceCarryFor({
        copy: copy(),
        slot: 'irgendwann',
        slotAllDay: false,
        rows: [],
        calendar: keepsOccurrences,
        before: before(),
        after: after(),
        changed: TITLE_AND_ZONE,
      }),
    ).toEqual({ kind: 'none', reason: 'unreadable' });
  });

  it("gives an all-day single turning timed its calendar's zone for a new event (K12)", () => {
    const local = (day: number) => new Date(2026, 7, day).toISOString();
    const allDay = copy({
      id: 'single-1',
      start: local(24),
      end: local(25),
      all_day: true,
      recurrence: null,
      tzid: null,
      end_tzid: null,
    });
    const carry = occurrenceCarryFor({
      copy: allDay,
      slot: local(24),
      slotAllDay: true,
      rows: [],
      calendar: { ...carvesOut, time_zones: [BERLIN] },
      before: before({ start: local(24), end: local(25), all_day: true, zone: undefined }),
      after: after(),
      changed: ['start', 'end', 'all_day'],
      device,
    });
    expect(carry).toMatchObject({
      kind: 'single',
      row: { all_day: false, start: SLOT, end: '2026-08-24T09:00:00.000Z' },
      zones: { tzid: BERLIN, end_tzid: BERLIN },
      verdict: { outcome: 'onDefault', reason: 'zone_not_storable' },
    });
  });

  it('finds a single still at the slot where the occurrence stood elsewhere (K10)', () => {
    // The occurrence was moved to 22:00 before, the single not with it: it
    // still stands at the slot, fourteen hours from where the occurrence was.
    const single = copy({
      id: 'single-1',
      start: SLOT,
      end: '2026-08-24T09:00:00.000Z',
      recurrence: null,
    });
    const carry = occurrenceCarryFor({
      copy: single,
      slot: SLOT,
      slotAllDay: false,
      rows: [],
      calendar: carvesOut,
      before: before({ start: '2026-08-24T22:00:00.000Z', end: '2026-08-24T23:00:00.000Z' }),
      after: after({ start: '2026-08-24T22:00:00.000Z', end: '2026-08-24T23:00:00.000Z', zone: undefined }),
      changed: ['title'],
    });
    expect(carry).toMatchObject({ kind: 'single', row: { id: 'single-1', start: SLOT } });
  });

  it("reads the slot by its series' kind, not by an occurrence made all-day before", () => {
    // A series at 15:00 whose Monday was made all-day earlier, now renamed;
    // its slot is still Monday 15:00, not a day whose nearest midnight is
    // Tuesday's.
    const local = (day: number, hour = 0) => new Date(2026, 7, day, hour).toISOString();
    const daily = copy({
      start: local(3, 15),
      end: local(3, 16),
      recurrence: { rrule: 'FREQ=DAILY;COUNT=60', exceptions: [] },
    });
    const carry = occurrenceCarryFor({
      copy: daily,
      slot: local(24, 15),
      slotAllDay: false,
      rows: [],
      calendar: keepsOccurrences,
      before: before({ start: local(24), end: local(25), all_day: true, zone: undefined }),
      after: after({ start: local(24), end: local(25), all_day: true, zone: undefined }),
      changed: ['title'],
    });
    expect(carry).toMatchObject({ kind: 'in-place', slot: local(24, 15), row: { start: local(24, 15) } });
    // Nor does Tuesday's single at 15:00 stand for it.
    const tuesday = copy({ id: 'single-1', start: local(25, 15), end: local(25, 16), recurrence: null });
    expect(
      occurrenceCarryFor({
        copy: tuesday,
        slot: local(24, 15),
        slotAllDay: false,
        rows: [],
        calendar: keepsOccurrences,
        before: before({ start: local(24), end: local(25), all_day: true, zone: undefined }),
        after: after({ start: local(24), end: local(25), all_day: true, zone: undefined }),
        changed: ['title'],
      }),
    ).toEqual({ kind: 'none', reason: 'no_occurrence' });
  });

  it("pairs an all-day slot with the copy's earliest occurrence that day", () => {
    // Every six hours, the slot of a day spelled at its noon: the day's
    // first, not the nearest at 14:00.
    const local = (day: number, hour = 0) => new Date(2026, 7, day, hour).toISOString();
    const sixHourly = copy({
      start: local(3, 2),
      end: local(3, 3),
      recurrence: { rrule: 'FREQ=HOURLY;INTERVAL=6;COUNT=200', exceptions: [] },
    });
    const carry = occurrenceCarryFor({
      copy: sixHourly,
      slot: local(24, 12),
      slotAllDay: true,
      rows: [],
      calendar: keepsOccurrences,
      before: before({ start: local(24, 12), end: local(25, 12), all_day: true, zone: undefined }),
      after: after({ start: local(24, 12), end: local(25, 12), all_day: true, zone: undefined }),
      changed: ['title'],
    });
    expect(carry).toMatchObject({ kind: 'in-place', slot: local(24, 2) });
  });

  it('puts an all-day copy of a meeting on the day the meeting moved to', () => {
    const local = (month: number, day: number, hour = 0) =>
      new Date(2026, month - 1, day, hour).toISOString();
    const allDay = copy({
      start: local(8, 3),
      end: local(8, 4),
      all_day: true,
      tzid: null,
      end_tzid: null,
      recurrence: { rrule: 'FREQ=DAILY;COUNT=150', exceptions: [] },
    });
    const moved = (from: string, start: string, end: string, stood = from) =>
      occurrenceCarryFor({
        copy: allDay,
        slot: from,
        slotAllDay: false,
        rows: [],
        calendar: keepsOccurrences,
        before: before({ start: stood, end: stood, zone: undefined }),
        after: after({ start, end, zone: undefined }),
        changed: ['start'],
      });
    // An hour later the same day: it stays where it is, a whole day.
    expect(moved(local(8, 24, 15), local(8, 24, 16), local(8, 24, 17))).toMatchObject({
      kind: 'in-place',
      slot: local(8, 24),
      row: { all_day: true, start: local(8, 24), end: local(8, 25) },
    });
    // To the evening of that day, more than twelve hours on: still that day.
    expect(moved(local(8, 24, 9), local(8, 24, 21), local(8, 24, 22))).toMatchObject({
      row: { all_day: true, start: local(8, 24), end: local(8, 25) },
    });
    // To the next afternoon: the next day.
    expect(moved(local(8, 24, 15), local(8, 25, 16), local(8, 25, 17))).toMatchObject({
      kind: 'in-place',
      slot: local(8, 24),
      row: { all_day: true, start: local(8, 25), end: local(8, 26) },
    });
    // Two weeks on, past the end of summer time (Berlin, New York): that
    // day's midnight, not an hour before it.
    expect(moved(local(10, 20, 15), local(11, 3, 15), local(11, 3, 16))).toMatchObject({
      slot: local(10, 20),
      row: { all_day: true, start: local(11, 3), end: local(11, 4) },
    });
    // The meeting was moved to Thursday before, the copy not with it: now
    // on Friday, the copy goes to Friday, as a copy at the meeting's hour
    // would.
    expect(
      moved(local(8, 24, 15), local(8, 28, 15), local(8, 28, 16), local(8, 27, 15)),
    ).toMatchObject({ slot: local(8, 24), row: { start: local(8, 28), end: local(8, 29) } });
  });

  it('writes an all-day copy changed before onto the meeting\'s new day', () => {
    const local = (day: number, hour = 0) => new Date(2026, 7, day, hour).toISOString();
    const changedBefore: Row = {
      ...copy(),
      id: `copy-1::rid::${local(24)}`,
      start: local(24),
      end: local(25),
      all_day: true,
      tzid: null,
      end_tzid: null,
      recurrence: null,
    };
    const allDay = copy({
      start: local(3),
      end: local(4),
      all_day: true,
      tzid: null,
      end_tzid: null,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=10', exceptions: [local(24)] },
    });
    const carry = occurrenceCarryFor({
      copy: allDay,
      slot: local(24, 15),
      slotAllDay: false,
      rows: [changedBefore],
      calendar: carvesOut,
      before: before({ start: local(24, 15), end: local(24, 16), zone: undefined }),
      after: after({ start: local(26, 15), end: local(26, 16), zone: undefined }),
      changed: ['start', 'end'],
    });
    // Changed before, Exchange keeps it as a row of its own: written there.
    expect(carry).toMatchObject({
      kind: 'in-place',
      id: `copy-1::rid::${local(24)}`,
      row: { all_day: true, start: local(26), end: local(27) },
    });
  });

  it("moves a meeting copied from a day by the day's move, at its own hour", () => {
    const local = (day: number) => new Date(2026, 7, day).toISOString();
    const moveADay = (copyRow: Row) =>
      occurrenceCarryFor({
        copy: copyRow,
        slot: local(24),
        slotAllDay: true,
        rows: [],
        calendar: keepsOccurrences,
        before: before({ start: local(24), end: local(25), all_day: true, zone: undefined }),
        after: after({ start: local(25), end: local(26), all_day: true, zone: undefined }),
        changed: ['start', 'end'],
      });
    // Its own 08:00-09:00 (UTC), on the next day; not midnight to midnight.
    expect(moveADay(copy())).toMatchObject({
      kind: 'in-place',
      slot: SLOT,
      row: { all_day: false, start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' },
    });
    expect(
      moveADay(copy({ id: 'single-1', start: SLOT, end: '2026-08-24T09:00:00.000Z', recurrence: null })),
    ).toMatchObject({
      kind: 'single',
      row: { all_day: false, start: '2026-08-25T08:00:00.000Z', end: '2026-08-25T09:00:00.000Z' },
    });
  });
});
