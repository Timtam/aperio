import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CalendarEvent } from '../api/types';
import {
  answerTargetId,
  seenToAnswer,
  asTypedEnd,
  carriedEnd,
  endIsADay,
  endsByDateOf,
  exceptionsAtSeriesTime,
  expandAll,
  expandEvent,
  importedRule,
  isExpandedOccurrence,
  isProviderOverride,
  isSeriesOccurrence,
  localTimeZone,
  movedSeriesUntil,
  movedTailRule,
  moveSeriesInstant,
  nthOccurrence,
  occurrenceCount,
  occurrenceIsoOf,
  seriesDayKey,
  seriesEndOf,
  seriesIdOf,
  settledEnd,
  shiftSeriesRule,
  splitRRuleForEdit,
  truncateRRuleBefore,
} from '@aperio/shared';

function mkEvent(overrides: Partial<CalendarEvent> = {}): CalendarEvent {
  const start = '2026-05-19T09:00:00.000Z';
  const end = '2026-05-19T10:00:00.000Z';
  return {
    id: 'evt-1',
    calendar_id: 'cal-1',
    title: 'Standup',
    description: null,
    location: null,
    start,
    end,
    all_day: false,
    recurrence: null,
    tzid: null,
    end_tzid: null,
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
    created_at: start,
    updated_at: start,
    etag: null,
    ...overrides,
  };
}

const ONE_DAY = 24 * 60 * 60 * 1000;

describe('expandEvent', () => {
  it('returns the event unchanged when there is no recurrence', () => {
    const ev = mkEvent();
    const out = expandEvent(ev, {
      start: new Date('2026-05-01'),
      end: new Date('2026-06-01'),
    });
    expect(out).toEqual([ev]);
  });

  it('expands a weekly rule into the right number of occurrences', () => {
    const ev = mkEvent({
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=TU',
        exceptions: [],
      },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-01'),
      end: new Date('2026-06-01'),
    });
    // dtstart is Tuesday 2026-05-19. Tuesdays in [dtstart, range end]
    // that fall in range: 19 and 26 May (2 June is past the range end).
    expect(out.length).toBe(2);
    out.forEach((occ) => expect(new Date(occ.start).getUTCDay()).toBe(2));
  });

  it('honours COUNT', () => {
    const ev = mkEvent({
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    expect(out.length).toBe(3);
  });

  it('honours UNTIL', () => {
    const ev = mkEvent({
      recurrence: {
        rrule: 'FREQ=DAILY;UNTIL=20260521T235959Z',
        exceptions: [],
      },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    // 19, 20, 21 — three occurrences.
    expect(out.length).toBe(3);
  });

  it('skips EXDATE entries', () => {
    const ev = mkEvent({
      recurrence: {
        rrule: 'FREQ=DAILY;COUNT=5',
        exceptions: ['2026-05-20T09:00:00.000Z'],
      },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    expect(out.length).toBe(4);
    expect(out.find((o) => o.start.startsWith('2026-05-20'))).toBeUndefined();
  });

  it('synthesises unique IDs and a series_id', () => {
    const ev = mkEvent({
      recurrence: { rrule: 'FREQ=DAILY;COUNT=2', exceptions: [] },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    expect(out[0].id).not.toBe(out[1].id);
    expect(isExpandedOccurrence(out[0])).toBe(true);
    if (isExpandedOccurrence(out[0])) {
      expect(out[0].series_id).toBe('evt-1');
    }
  });

  it('preserves event duration on every occurrence', () => {
    const ev = mkEvent({
      start: '2026-05-19T09:00:00.000Z',
      end: '2026-05-19T10:30:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    out.forEach((occ) => {
      const dur = new Date(occ.end).getTime() - new Date(occ.start).getTime();
      expect(dur).toBe(90 * 60 * 1000);
    });
  });

  it('falls back to the master event if the rule is invalid', () => {
    const ev = mkEvent({
      recurrence: { rrule: 'BOGUS=NOPE', exceptions: [] },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-01'),
      end: new Date('2026-06-01'),
    });
    expect(out).toEqual([ev]);
  });

  it('accepts a rule with an explicit RRULE: prefix', () => {
    const ev = mkEvent({
      recurrence: { rrule: 'RRULE:FREQ=DAILY;COUNT=2', exceptions: [] },
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    expect(out.length).toBe(2);
  });
});

describe('the occurrences of a series its provider has named', () => {
  const range = { start: new Date('2026-05-01'), end: new Date('2026-06-01') };
  const rule = { rrule: 'FREQ=WEEKLY;COUNT=2', exceptions: [] };

  it('go by the names they had before', () => {
    const waiting = expandEvent(mkEvent({ id: 'aperio-new-1', recurrence: rule }), range);
    const stands = expandEvent(
      mkEvent({ id: 'series-1', was: 'aperio-new-1', recurrence: rule }),
      range,
    );
    expect(stands).toHaveLength(2);
    expect(stands.map((row) => row.was)).toEqual(waiting.map((row) => row.id));
    expect(stands[0].id.startsWith('series-1@')).toBe(true);
  });

  it('have no other name where the series never had one', () => {
    const rows = expandEvent(mkEvent({ recurrence: rule }), range);
    expect(rows.map((row) => row.was ?? null)).toEqual([null, null]);
  });
});

describe('expandAll', () => {
  it('mixes single and recurring events, sorted chronologically', () => {
    const single = mkEvent({
      id: 'a',
      start: '2026-05-22T08:00:00.000Z',
      end: '2026-05-22T09:00:00.000Z',
    });
    const recurring = mkEvent({
      id: 'b',
      start: '2026-05-19T09:00:00.000Z',
      end: '2026-05-19T10:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;COUNT=4', exceptions: [] },
    });
    const out = expandAll([single, recurring], {
      start: new Date('2026-05-19'),
      end: new Date(Date.parse('2026-05-19') + 10 * ONE_DAY),
    });
    expect(out.length).toBe(5); // 4 daily + 1 single
    const starts = out.map((e) => e.start);
    const sorted = [...starts].sort();
    expect(starts).toEqual(sorted);
  });

  it('applies a RECURRENCE-ID override in place of the master occurrence', () => {
    const master = mkEvent({
      id: 'series',
      start: '2026-05-19T09:00:00.000Z',
      end: '2026-05-19T09:30:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;COUNT=4', exceptions: [] },
    });
    // The 2026-05-20 occurrence was moved to 14:00. It arrives as a separate
    // non-recurring event whose id carries the series id + the replaced
    // occurrence (the shape the CalDAV AND Google adapters mint — a bare series
    // id with no `|` is exactly what Google's `{master}::rid::{original}` uses).
    const override = mkEvent({
      id: 'series::rid::2026-05-20T09:00:00Z',
      start: '2026-05-20T14:00:00.000Z',
      end: '2026-05-20T14:30:00.000Z',
      title: 'Standup (moved)',
    });
    const out = expandAll([master, override], {
      start: new Date('2026-05-19'),
      end: new Date(Date.parse('2026-05-19') + 10 * ONE_DAY),
    });
    // 4 daily occurrences, but 05-20 09:00 is replaced by the override:
    // 3 master occurrences + 1 override = 4.
    expect(out.length).toBe(4);
    // The master's own 05-20 09:00 copy is gone…
    expect(
      out.find((o) => o.start === '2026-05-20T09:00:00.000Z'),
    ).toBeUndefined();
    // …and the moved instance stands in for it.
    const moved = out.find((o) => o.start === '2026-05-20T14:00:00.000Z');
    expect(moved?.title).toBe('Standup (moved)');
  });

  it('suppresses the master occurrence for a CANCELLED override too', () => {
    const master = mkEvent({
      id: 'series',
      start: '2026-05-19T09:00:00.000Z',
      end: '2026-05-19T09:30:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;COUNT=4', exceptions: [] },
    });
    // A DELETED single occurrence: Google surfaces it as a cancelled override at
    // the original slot (its id carries the RECURRENCE-ID). expandAll must still
    // drop the master's occurrence; the cancelled override is then hidden by the
    // show-cancelled filter downstream, so the deleted occurrence vanishes.
    const cancelledOverride = mkEvent({
      id: 'series::rid::2026-05-20T09:00:00Z',
      start: '2026-05-20T09:00:00.000Z',
      end: '2026-05-20T09:00:00.000Z',
      cancelled: true,
    });
    const out = expandAll([master, cancelledOverride], {
      start: new Date('2026-05-19'),
      end: new Date(Date.parse('2026-05-19') + 10 * ONE_DAY),
    });
    // The master's own 05-20 09:00 live copy is gone…
    expect(
      out.find((o) => o.start === '2026-05-20T09:00:00.000Z' && !o.cancelled),
    ).toBeUndefined();
    // …leaving 3 live occurrences (the cancelled override is filtered elsewhere).
    expect(out.filter((o) => !o.cancelled).length).toBe(3);
  });

  it('drops the cancelled override entirely so a deleted occurrence VANISHES', () => {
    // Regression: a user-deleted Google occurrence comes back as a cancelled
    // RECURRENCE-ID tombstone (empty, no title). With show-cancelled-events ON
    // (the default) it must NOT render — the occurrence should disappear, not show
    // as an empty cancelled row. expandAll drops it after using it to suppress.
    const master = mkEvent({
      id: 'series',
      start: '2026-05-19T09:00:00.000Z',
      end: '2026-05-19T09:30:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;COUNT=4', exceptions: [] },
    });
    const cancelledOverride = mkEvent({
      id: 'series::rid::2026-05-20T09:00:00Z',
      start: '2026-05-20T09:00:00.000Z',
      end: '2026-05-20T09:00:00.000Z',
      cancelled: true,
    });
    const out = expandAll([master, cancelledOverride], {
      start: new Date('2026-05-19'),
      end: new Date(Date.parse('2026-05-19') + 10 * ONE_DAY),
    });
    // Nothing at all remains on 05-20 — no live copy AND no cancelled tombstone.
    expect(out.some((o) => o.start.startsWith('2026-05-20'))).toBe(false);
    expect(out.some((o) => o.id.includes('::rid::'))).toBe(false);
    // The three other daily occurrences are untouched.
    expect(out.length).toBe(3);
  });

  it('suppresses a cancelled override on a DST-summer occurrence of a zoned master', () => {
    // Reproduces Lea's Google series: a weekly Monday 12:30 Europe/Berlin master
    // whose DTSTART is in WINTER (CET, +1 → 11:30Z) and a single SUMMER occurrence
    // (CEST, +2 → 10:30Z) deleted. Google surfaces the deletion as a cancelled
    // override whose RECURRENCE-ID is the occurrence's DST-correct instant
    // (10:30Z). Suppression only works if the master expands that Monday to the
    // same 10:30Z — i.e. DST-correctly — not to the DTSTART's flat 11:30Z.
    const master = mkEvent({
      id: 'series',
      start: '2026-01-05T11:30:00.000Z', // Mon 2026-01-05 12:30 Berlin (CET)
      end: '2026-01-05T12:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: [],
      },
      tzid: 'Europe/Berlin',
    });
    const cancelledOverride = mkEvent({
      id: 'series::rid::2026-07-13T10:30:00Z',
      start: '2026-07-13T10:30:00.000Z',
      end: '2026-07-13T10:30:00.000Z',
      cancelled: true,
    });
    const out = expandAll([master, cancelledOverride], {
      start: new Date('2026-07-06T00:00:00Z'),
      end: new Date('2026-07-20T00:00:00Z'),
    });
    // The deleted Monday (2026-07-13) must have NO live occurrence left.
    expect(
      out.find((o) => !o.cancelled && o.start.startsWith('2026-07-13')),
    ).toBeUndefined();
  });

  it("suppresses Lea's exact Google series shape (summer DTSTART + summer cancels)", () => {
    // The actual data from Lea's log: master 5nqo9avp8 — weekly Monday, tzid
    // Europe/Berlin, DTSTART 2025-08-11 10:30Z (= Mon 12:30 CEST), with cancelled
    // overrides on 2026-07-06 and 2026-07-13 (both 10:30Z). All three land at
    // 10:30Z, so suppression must drop BOTH Mondays.
    const master = mkEvent({
      id: '5nqo9avp8',
      start: '2025-08-11T10:30:00.000Z',
      end: '2025-08-11T11:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: [],
      },
      tzid: 'Europe/Berlin',
    });
    const cancel06 = mkEvent({
      id: '5nqo9avp8::rid::2026-07-06T10:30:00Z',
      start: '2026-07-06T10:30:00.000Z',
      end: '2026-07-06T10:30:00.000Z',
      cancelled: true,
    });
    const cancel13 = mkEvent({
      id: '5nqo9avp8::rid::2026-07-13T10:30:00Z',
      start: '2026-07-13T10:30:00.000Z',
      end: '2026-07-13T10:30:00.000Z',
      cancelled: true,
    });
    const out = expandAll([master, cancel06, cancel13], {
      start: new Date('2026-07-01T00:00:00Z'),
      end: new Date('2026-07-31T00:00:00Z'),
    });
    const liveMondays = out.filter(
      (o) =>
        !o.cancelled &&
        (o.start.startsWith('2026-07-06') || o.start.startsWith('2026-07-13')),
    );
    expect(liveMondays).toEqual([]);
  });
});

describe('expandEvent timezone (DST-correct)', () => {
  /** The local calendar day of an instant in a given IANA zone — system-TZ
   *  independent (uses Intl with an explicit timeZone). */
  const dayIn = (iso: string, tz: string) =>
    new Intl.DateTimeFormat('en-CA', { timeZone: tz }).format(new Date(iso));

  it('keeps a zoned monthly series on the right local day + time across DST (oagdu)', () => {
    // 2nd Sunday monthly, 19:00 America/New_York, authored in winter (EST):
    // 2025-12-14 19:00 EST = 2025-12-15T00:00:00Z.
    const ev = mkEvent({
      id: 'oagdu',
      start: '2025-12-15T00:00:00.000Z',
      end: '2025-12-15T01:00:00.000Z',
      recurrence: {
        rrule: 'FREQ=MONTHLY;BYDAY=2SU',
        exceptions: [],
      },
      tzid: 'America/New_York',
    });
    const out = expandEvent(ev, {
      start: new Date('2026-07-01T00:00:00Z'),
      end: new Date('2026-08-01T00:00:00Z'),
    });
    expect(out.length).toBe(1);
    // 19:00 EDT (UTC-4) on Sunday the 12th = 23:00Z — NOT 00:00Z (which is
    // Saturday the 11th, the pre-fix bug that hid the event from Sunday).
    expect(out[0].start).toBe('2026-07-12T23:00:00.000Z');
    expect(dayIn(out[0].start, 'America/New_York')).toBe('2026-07-12');
  });

  it('preserves wall-clock time across the spring-forward boundary', () => {
    // Weekly Monday 09:00 America/New_York, dtstart in winter (09:00 EST = 14:00Z).
    const ev = mkEvent({
      id: 'wk',
      start: '2026-02-02T14:00:00.000Z',
      end: '2026-02-02T14:30:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO',
        exceptions: [],
      },
      tzid: 'America/New_York',
    });
    const out = expandEvent(ev, {
      start: new Date('2026-03-01T00:00:00Z'),
      end: new Date('2026-03-16T00:00:00Z'),
    });
    const starts = out.map((o) => o.start);
    // Mar 2 is still EST (09:00 = 14:00Z); Mar 9 is EDT after the Mar 8 change
    // (09:00 = 13:00Z, NOT 14:00Z which would be 10:00 EDT — the drift bug).
    expect(starts).toContain('2026-03-02T14:00:00.000Z');
    expect(starts).toContain('2026-03-09T13:00:00.000Z');
    // Every occurrence stays on Monday 09:00 local.
    out.forEach((o) =>
      expect(
        new Intl.DateTimeFormat('en-US', {
          timeZone: 'America/New_York',
          hour: '2-digit',
          hourCycle: 'h23',
        }).format(new Date(o.start)),
      ).toBe('09'),
    );
  });

  it('falls back to UTC expansion for an unresolvable tzid (no crash)', () => {
    const ev = mkEvent({
      id: 'bad',
      start: '2026-05-19T09:00:00.000Z',
      end: '2026-05-19T09:30:00.000Z',
      recurrence: {
        rrule: 'FREQ=DAILY;COUNT=3',
        exceptions: [],
      },
      tzid: 'Not/ARealZone',
    });
    const out = expandEvent(ev, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    // Degrades to the UTC path — still produces all occurrences, never drops.
    expect(out.length).toBe(3);
    expect(out[0].start).toBe('2026-05-19T09:00:00.000Z');
  });

  it('leaves a tzid-less recurring event on the unchanged UTC path', () => {
    const zoned = mkEvent({
      id: 'z',
      start: '2026-05-19T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY;COUNT=2', exceptions: [] },
    });
    const out = expandEvent(zoned, {
      start: new Date('2026-05-19'),
      end: new Date('2026-05-30'),
    });
    expect(out.map((o) => o.start)).toEqual([
      '2026-05-19T09:00:00.000Z',
      '2026-05-20T09:00:00.000Z',
    ]);
  });

  it('rounds a spring-forward gap occurrence forward to the first valid time', () => {
    // DAILY 02:30 America/New_York across 2026-03-08 (02:00 EST jumps to 03:00
    // EDT, so 02:30 does not exist that day). dtstart 02:30 EST = 07:30Z.
    const ev = mkEvent({
      id: 'gap',
      start: '2026-03-01T07:30:00.000Z',
      end: '2026-03-01T08:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
      tzid: 'America/New_York',
    });
    const out = expandEvent(ev, {
      start: new Date('2026-03-07T00:00:00Z'),
      end: new Date('2026-03-10T00:00:00Z'),
    });
    const onGapDay = out.find(
      (o) => dayIn(o.start, 'America/New_York') === '2026-03-08',
    );
    // Rounds forward to 03:30 EDT = 07:30Z (not 01:30 EST, the old behaviour).
    expect(onGapDay?.start).toBe('2026-03-08T07:30:00.000Z');
  });

  it('takes the first reading of a fall-back ambiguous occurrence', () => {
    // DAILY 01:30 America/New_York across 2026-11-01 (02:00 EDT falls back to
    // 01:00 EST, so 01:30 happens twice). dtstart 01:30 EDT = 05:30Z.
    const ev = mkEvent({
      id: 'overlap',
      start: '2026-10-01T05:30:00.000Z',
      end: '2026-10-01T06:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
      tzid: 'America/New_York',
    });
    const out = expandEvent(ev, {
      start: new Date('2026-10-31T00:00:00Z'),
      end: new Date('2026-11-03T00:00:00Z'),
    });
    const onFallDay = out.find(
      (o) => dayIn(o.start, 'America/New_York') === '2026-11-01',
    );
    // The FIRST 01:30 (EDT) = 05:30Z, not the second 01:30 (EST) = 06:30Z.
    expect(onFallDay?.start).toBe('2026-11-01T05:30:00.000Z');
  });
});

describe('which stored zones a series repeats on (cal_core::series_clock)', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  /** Sunday 23:30 UTC, weekly on Mondays: near midnight, where any clock other
   *  than UTC puts the occurrences on other days. */
  const nearMidnight = (tzid: string | null) =>
    mkEvent({
      id: `near-${tzid}`,
      start: '2026-10-18T23:30:00.000Z',
      end: '2026-10-19T00:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid,
    });
  const range = {
    start: new Date('2026-10-18T00:00:00Z'),
    end: new Date('2026-11-10T00:00:00Z'),
  };
  const starts = (tzid: string | null) =>
    expandEvent(nearMidnight(tzid), range).map((o) => o.start);

  /** Pretend the device reports `timeZone`, whatever zone the test machine is in. */
  const deviceZone = (timeZone: string) => {
    const real = new Intl.DateTimeFormat().resolvedOptions();
    vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockReturnValue({
      ...real,
      timeZone,
    });
  };

  it.each(['Etc/UTC', 'Zulu', 'etc/utc', 'GMT', 'Etc/GMT+0'])(
    'expands a series stored as %s in UTC, without asking Intl for a zone',
    (tzid) => {
      const onUtc = starts(null);
      const zoneReads = vi.spyOn(Intl.DateTimeFormat.prototype, 'formatToParts');
      expect(starts(tzid)).toEqual(onUtc);
      expect(zoneReads).not.toHaveBeenCalled();
    },
  );

  it('expands an offset stored as a zone in UTC, on the days UTC gives', () => {
    // Intl accepts "+05:30" and reads Sunday 23:30 UTC as Monday 05:00 there,
    // which would move every occurrence a day earlier.
    expect(starts('+05:30')).toEqual(starts(null));
    expect(starts('+05:30')[0]).toBe('2026-10-19T23:30:00.000Z');
  });

  it('reads days, moves and UNTIL on UTC for a UTC name and for an unknown name', () => {
    const at = '2026-10-18T23:30:00.000Z';
    const rule = 'FREQ=WEEKLY;UNTIL=20261231T233000Z';
    // GMT gives UTC's answers on the zoned path too (offset 0), so the path is
    // what separates the old rule from this one: no zone read at all.
    const zoneReads = vi.spyOn(Intl.DateTimeFormat.prototype, 'formatToParts');
    for (const tzid of ['GMT', '+05:30']) {
      expect(seriesDayKey(at, tzid, false)).toBe(seriesDayKey(at, null, false));
      expect(moveSeriesInstant(at, tzid, false, 1)).toBe(
        moveSeriesInstant(at, null, false, 1),
      );
      expect(movedSeriesUntil(rule, tzid, false, at, '2026-10-19T01:30:00.000Z')).toBe(
        movedSeriesUntil(rule, null, false, at, '2026-10-19T01:30:00.000Z'),
      );
    }
    expect(zoneReads).not.toHaveBeenCalled();
    expect(seriesDayKey(at, '+05:30', false)).toBe('2026-10-18');
  });

  it('moves exceptions on UTC for a series stored under a UTC name or an unknown one', () => {
    const recurrence = {
      rrule: 'FREQ=WEEKLY',
      exceptions: ['2026-10-25T23:30:00.000Z'],
    };
    const from = '2026-10-18T23:30:00.000Z';
    const to = '2026-10-19T00:30:00.000Z';
    const onUtc = exceptionsAtSeriesTime(recurrence, null, from, to, false)?.exceptions;
    const zoneReads = vi.spyOn(Intl.DateTimeFormat.prototype, 'formatToParts');
    for (const tzid of ['Etc/UTC', '+05:30']) {
      expect(exceptionsAtSeriesTime(recurrence, tzid, from, to, false)?.exceptions).toEqual(onUtc);
    }
    expect(zoneReads).not.toHaveBeenCalled();
  });

  it.each(['UTC', 'Etc/UTC', 'GMT', 'Zulu', 'Etc/Unknown', '+00:00'])(
    'reads a device reporting %s as having no zone',
    (zone) => {
      deviceZone(zone);
      expect(localTimeZone()).toBeNull();
    },
  );

  it.each(['Asia/Calcutta', 'Europe/Kiev', 'Europe/Berlin'])(
    'keeps the spelling a device reports for %s',
    (zone) => {
      deviceZone(zone);
      expect(localTimeZone()).toBe(zone);
    },
  );

  // A device that changes zone while Aperio runs reads its series of days on
  // the new one, as `Date` places the days (DESIGN-event-time-zone.md, „Nach
  // Stufe 3: kleine Reste“, R2). Before, the first formatter's zone stayed
  // until the app started again. The runtime here is faked as browsers and
  // Node run it: a formatter keeps the zone it was built in, `Date` reads the
  // zone of now (or `device.clock`, for a `Date` that still holds an old
  // zone). Time stands still at `at` until a test moves it; each test stands
  // at its own instant, so its first read builds under its own fakes.
  function runningDevice(from: string, at: string) {
    // Minutes west of UTC in winter and in summer, and the day of the year
    // (0-based month, day) summer runs from and to.
    const zones: Record<string, { winter: number; summer: number; from: [number, number]; to: [number, number] }> = {
      'America/New_York': { winter: 300, summer: 240, from: [2, 8], to: [10, 1] },
      'Europe/Berlin': { winter: -60, summer: -120, from: [2, 29], to: [9, 25] },
      'Africa/Lagos': { winter: -60, summer: -60, from: [0, 1], to: [0, 1] },
      'Europe/Athens': { winter: -120, summer: -180, from: [2, 29], to: [9, 25] },
      'Africa/Cairo': { winter: -120, summer: -180, from: [3, 24], to: [9, 29] },
      'Africa/Johannesburg': { winter: -120, summer: -120, from: [0, 1], to: [0, 1] },
    };
    const device: { zone: string; clock: string | null } = { zone: from, clock: null };
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(at));
    const RealFormat = Intl.DateTimeFormat;
    const built = vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(((
      ...args: ConstructorParameters<typeof RealFormat>
    ) => {
      const zone = device.zone;
      const formatter = new RealFormat(...args);
      const options = formatter.resolvedOptions();
      return Object.assign(formatter, { resolvedOptions: () => ({ ...options, timeZone: zone }) });
    }) as unknown as typeof Intl.DateTimeFormat);
    vi.spyOn(Date.prototype, 'getTimezoneOffset').mockImplementation(function (this: Date) {
      const zone = zones[device.clock ?? device.zone];
      const day = [this.getUTCMonth(), this.getUTCDate()];
      const after = (a: number[], b: number[]) => a[0] > b[0] || (a[0] === b[0] && a[1] >= b[1]);
      return after(day, zone.from) && !after(day, zone.to) ? zone.summer : zone.winter;
    });
    // A device formatter is built without arguments; the zone formatters the
    // recheck reads offsets with are not counted.
    const deviceBuilds = () => built.mock.calls.filter((call) => call.length === 0).length;
    return { device, deviceBuilds };
  }

  afterEach(() => {
    vi.useRealTimers();
  });

  it.each([
    // Apart all year.
    ['America/New_York', 'Europe/Berlin', '2026-01-15T12:00:00Z'],
    // Alike now, in winter: apart in July.
    ['Europe/Berlin', 'Africa/Lagos', '2026-01-16T12:00:00Z'],
    // Alike on 1 January and 1 July: apart now, in April.
    ['Europe/Athens', 'Africa/Cairo', '2026-04-10T12:00:00Z'],
    // Alike now and on 1 July, in summer: apart on 1 January.
    ['Europe/Berlin', 'Africa/Johannesburg', '2026-07-15T12:00:00Z'],
  ])('follows the device from %s to %s at once, by the clock Date reads', (from, to, at) => {
    const { device } = runningDevice(from, at);
    expect(localTimeZone()).toBe(from);
    device.zone = to;
    expect(localTimeZone()).toBe(to);
  });

  it('keeps one formatter while nothing changes, and finds a change the clock hides a second after the last build', () => {
    // In December, Athens and Cairo read alike now, on 1 January and on 1
    // July; their days part from 29 March to 24 April and from 25 to 29
    // October.
    const { device, deviceBuilds } = runningDevice('Europe/Athens', '2026-12-10T12:00:00Z');
    expect(localTimeZone()).toBe('Europe/Athens');
    expect(localTimeZone()).toBe('Europe/Athens');
    expect(deviceBuilds()).toBe(1);
    device.zone = 'Africa/Cairo';
    expect(localTimeZone()).toBe('Europe/Athens');
    // Reads within the second share the formatter, and do not push the
    // recheck on: it counts from the build.
    vi.setSystemTime(new Date('2026-12-10T12:00:00.600Z'));
    expect(localTimeZone()).toBe('Europe/Athens');
    vi.setSystemTime(new Date('2026-12-10T12:00:00.999Z'));
    expect(localTimeZone()).toBe('Europe/Athens');
    expect(deviceBuilds()).toBe(1);
    vi.setSystemTime(new Date('2026-12-10T12:00:01Z'));
    expect(localTimeZone()).toBe('Africa/Cairo');
    expect(deviceBuilds()).toBe(2);
  });

  it('stays on the clock Date reads when only a fresh formatter has the new zone', () => {
    // A runtime whose `Date` still holds New York while `Intl` reads Berlin:
    // the views place the days on New York, so the series stays there.
    const { device } = runningDevice('America/New_York', '2026-01-20T12:00:00Z');
    expect(localTimeZone()).toBe('America/New_York');
    device.zone = 'Europe/Berlin';
    device.clock = 'America/New_York';
    vi.setSystemTime(new Date('2026-01-20T12:00:01Z'));
    expect(localTimeZone()).toBe('America/New_York');
    vi.setSystemTime(new Date('2026-01-20T12:00:02Z'));
    expect(localTimeZone()).toBe('America/New_York');
    // `Date` catches up: the series follows at once.
    device.clock = null;
    expect(localTimeZone()).toBe('Europe/Berlin');
  });
});

describe('truncateRRuleBefore', () => {
  it('sets UNTIL one second before the cutoff, keeping earlier occurrences', () => {
    const out = truncateRRuleBefore(
      'FREQ=WEEKLY;INTERVAL=2;BYDAY=TH',
      new Date('2026-08-06T12:00:00.000Z'),
    );
    expect(out).toBe('FREQ=WEEKLY;INTERVAL=2;BYDAY=TH;UNTIL=20260806T115959Z');
  });

  it('drops COUNT (a rule cannot carry both COUNT and UNTIL)', () => {
    const out = truncateRRuleBefore(
      'FREQ=DAILY;COUNT=10',
      new Date('2026-05-25T09:00:00.000Z'),
    );
    expect(out).toBe('FREQ=DAILY;UNTIL=20260525T085959Z');
  });

  it('never extends a series: an earlier existing UNTIL wins', () => {
    const out = truncateRRuleBefore(
      'FREQ=DAILY;UNTIL=20260510T090000Z',
      new Date('2026-08-06T12:00:00.000Z'),
    );
    expect(out).toBe('FREQ=DAILY;UNTIL=20260510T090000Z');
  });

  it('never spells the end of a UTC day, which reads as "through that date" (101b)', () => {
    // New York at 19:00 in winter is 00:00 UTC: one second before it is
    // exactly `…T235959Z`.
    const out = truncateRRuleBefore('FREQ=DAILY', new Date('2026-11-05T00:00:00.000Z'));
    expect(out).toBe('FREQ=DAILY;UNTIL=20261104T235958Z');
    // An earlier end the rule already had stays the end, spelled as before.
    expect(
      truncateRRuleBefore('FREQ=DAILY;UNTIL=20261101T235959Z', new Date('2026-11-05T00:00:00.000Z')),
    ).toBe('FREQ=DAILY;UNTIL=20261101T235959Z');
  });

  it('cuts a rule that repeats by the second one second before, as the core spells it (106a)', () => {
    // Two seconds before would drop the occurrence at 23:59:59.
    expect(truncateRRuleBefore('FREQ=SECONDLY', new Date('2026-11-08T00:00:00.000Z'))).toBe(
      'FREQ=SECONDLY;UNTIL=20261107T235959Z',
    );
  });

  it('tolerates a leading RRULE: prefix', () => {
    const out = truncateRRuleBefore(
      'RRULE:FREQ=DAILY',
      new Date('2026-05-25T09:00:00.000Z'),
    );
    expect(out).toBe('FREQ=DAILY;UNTIL=20260525T085959Z');
  });

  it('all-day series emits a date-only UNTIL (RFC-5545 value-type match)', () => {
    // LOCAL midnight, which is what an all-day instant actually holds
    // (adapter-caldav's `naive_date_to_utc`) and how the whole app reads such a
    // start back (`localDateKey`). The emitted day is read the same way — a UTC
    // reading names the cutoff day itself west of Greenwich, and a date-only
    // UNTIL is inclusive, so the occurrence being split away would stay.
    const out = truncateRRuleBefore('FREQ=WEEKLY;BYDAY=MO', new Date(2026, 5, 15), {
      allDay: true,
    });
    // A datetime UNTIL on a DATE-valued series is malformed and strict providers
    // (iCloud) drop the rule; the day before the cutoff is kept.
    expect(out).toBe('FREQ=WEEKLY;BYDAY=MO;UNTIL=20260614');
  });

  it('a same-date date-only existing UNTIL does not beat an earlier timed cutoff', () => {
    // "20260615" is a lexicographic prefix of "20260615T085959Z"; a naive string
    // compare would wrongly keep the whole-day bound. Compare on instants instead.
    const out = truncateRRuleBefore(
      'FREQ=DAILY;UNTIL=20260615',
      new Date('2026-06-15T09:00:00.000Z'),
    );
    expect(out).toBe('FREQ=DAILY;UNTIL=20260615T085959Z');
  });

  it('truncates a series so the cutoff occurrence and all after it fall away', () => {
    const master = mkEvent({
      start: '2026-07-06T09:00:00.000Z',
      end: '2026-07-06T09:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
      tzid: null,
    });
    const cutoff = new Date('2026-07-20T09:00:00.000Z'); // the 3rd Monday
    const truncated = {
      ...master,
      recurrence: {
        ...master.recurrence!,
        rrule: truncateRRuleBefore(master.recurrence!.rrule, cutoff),
      },
    };
    const starts = expandEvent(truncated, {
      start: new Date('2026-07-01T00:00:00.000Z'),
      end: new Date('2026-09-01T00:00:00.000Z'),
    }).map((o) => o.start);
    expect(starts).toEqual([
      '2026-07-06T09:00:00.000Z',
      '2026-07-13T09:00:00.000Z',
    ]);
  });
});

describe('splitRRuleForEdit', () => {
  const cutoff = new Date('2026-08-06T12:00:00.000Z');

  it('open-ended series: old truncated, new keeps the same open rule', () => {
    const { oldRule, newRule } = splitRRuleForEdit(
      'FREQ=WEEKLY;INTERVAL=2;BYDAY=TH',
      cutoff,
      3,
    );
    expect(oldRule).toBe('FREQ=WEEKLY;INTERVAL=2;BYDAY=TH;UNTIL=20260806T115959Z');
    expect(newRule).toBe('FREQ=WEEKLY;INTERVAL=2;BYDAY=TH');
  });

  it('UNTIL series: the new series carries the same absolute UNTIL', () => {
    const { newRule } = splitRRuleForEdit(
      'FREQ=DAILY;UNTIL=20261231T235959Z',
      cutoff,
      5,
    );
    expect(newRule).toBe('FREQ=DAILY;UNTIL=20261231T235959Z');
  });

  it('COUNT series: the new series gets the REMAINING count', () => {
    const { oldRule, newRule } = splitRRuleForEdit(
      'FREQ=WEEKLY;BYDAY=TH;COUNT=10',
      cutoff,
      3, // three occurrences kept on the old series
    );
    // old series drops COUNT for a hard UNTIL cutoff…
    expect(oldRule).toBe('FREQ=WEEKLY;BYDAY=TH;UNTIL=20260806T115959Z');
    // …the new series continues for the remaining 7.
    expect(newRule).toBe('FREQ=WEEKLY;BYDAY=TH;COUNT=7');
  });

  it('COUNT never drops below 1', () => {
    const { newRule } = splitRRuleForEdit('FREQ=DAILY;COUNT=3', cutoff, 5);
    expect(newRule).toBe('FREQ=DAILY;COUNT=1');
  });

  it('all-day option: oldRule carries a date-only UNTIL, new keeps remaining COUNT', () => {
    const { oldRule, newRule } = splitRRuleForEdit(
      'FREQ=WEEKLY;BYDAY=MO;COUNT=8',
      // LOCAL midnight — see the truncateRRuleBefore all-day test above.
      new Date(2026, 5, 15),
      2, // two occurrences kept on the old series
      { allDay: true },
    );
    expect(oldRule).toBe('FREQ=WEEKLY;BYDAY=MO;UNTIL=20260614');
    expect(newRule).toBe('FREQ=WEEKLY;BYDAY=MO;COUNT=6');
  });

  it('split count must ignore EXDATEs before the cutoff (RFC-5545 COUNT includes them)', () => {
    // Master: 10 Mondays; the 3rd (2026-07-20) is already deleted (EXDATE).
    const master = mkEvent({
      start: '2026-07-06T09:00:00.000Z',
      end: '2026-07-06T09:30:00.000Z',
      recurrence: {
        rrule: 'FREQ=WEEKLY;BYDAY=MO;COUNT=10',
        exceptions: ['2026-07-20T09:00:00.000Z'],
      },
      tzid: null,
    });
    const cut = new Date('2026-08-10T09:00:00.000Z'); // the 6th Monday
    // The caller counts RRULE slots with exceptions CLEARED, else the exdated
    // #3 undercounts and the tail gains a phantom 11th occurrence.
    const before = expandEvent(
      { ...master, recurrence: { ...master.recurrence!, exceptions: [] } },
      { start: new Date(master.start), end: new Date(cut.getTime() - 1) },
    ).length;
    expect(before).toBe(5); // Mondays #1..#5, INCLUDING the exdated #3
    const { newRule } = splitRRuleForEdit(master.recurrence!.rrule, cut, before);
    expect(newRule).toBe('FREQ=WEEKLY;BYDAY=MO;COUNT=5'); // #6..#10, no phantom
  });
});

describe('an override is an occurrence of its series', () => {
  /** What every adapter emits for a modified occurrence: a real row whose id
   *  is `{master}::rid::{the slot it replaces}`, carrying no rule of its own. */
  const override = mkEvent({
    id: 'master-1::rid::2026-05-26T09:00:00.000Z',
    start: '2026-05-26T14:00:00.000Z',
    end: '2026-05-26T15:00:00.000Z',
  });

  /** The bug Toni hit: an edited occurrence stopped being part of its series.
   *  The editor gates its scope prompt on this, so `false` here means the
   *  prompt silently disappears the moment an occurrence is edited once. */
  it('counts as a series occurrence', () => {
    expect(isSeriesOccurrence(override)).toBe(true);
  });

  /** …but is NOT the synthetic shape. The type guard has to stay narrow:
   *  an override has no `occurrence_start` field, so widening it would let
   *  callers read one that is not there. */
  it('is not an expanded occurrence', () => {
    expect(isExpandedOccurrence(override)).toBe(false);
  });

  /** "Whole series" has to reach the MASTER. This returned the override's own
   *  id, so acting on the series acted on the single row instead. */
  it('resolves to the master, not to itself', () => {
    expect(seriesIdOf(override)).toBe('master-1');
  });

  /** The instant an EXDATE must name is the slot the override REPLACES, not
   *  where the user moved it to — 09:00, not the 14:00 it now sits at. */
  it('reports the slot it replaces, not its own start', () => {
    expect(occurrenceIsoOf(override)).toBe('2026-05-26T09:00:00.000Z');
  });

  /** Editing "just this one" on it updates the override itself, by its own
   *  id. Desktop and phone both ask this; the phone used to open the series
   *  instead and replace the provider's exception with a detached copy. */
  it('is a provider override', () => {
    expect(isProviderOverride(override)).toBe(true);
  });

  /** A plain event is untouched by any of it. */
  it('leaves a standalone event alone', () => {
    const plain = mkEvent();
    expect(isSeriesOccurrence(plain)).toBe(false);
    expect(isProviderOverride(plain)).toBe(false);
    expect(seriesIdOf(plain)).toBe('evt-1');
    expect(occurrenceIsoOf(plain)).toBeNull();
  });

  /** A master keeps answering for itself — it IS the series. */
  it('leaves a master alone', () => {
    const master = mkEvent({
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
      tzid: null,
    });
    expect(isSeriesOccurrence(master)).toBe(false);
    expect(isProviderOverride(master)).toBe(false);
    expect(seriesIdOf(master)).toBe('evt-1');
  });

  /** An occurrence we expanded from a master is an occurrence, but not an
   *  override: "just this one" carves it out of the series. */
  it('does not take an expanded occurrence for an override', () => {
    const master = mkEvent({
      recurrence: { rrule: 'FREQ=DAILY;COUNT=3', exceptions: [] },
      tzid: null,
    });
    const [first] = expandEvent(master, {
      start: new Date('2026-05-18T00:00:00.000Z'),
      end: new Date('2026-05-25T00:00:00.000Z'),
    });
    expect(first).toBeDefined();
    expect(isSeriesOccurrence(first)).toBe(true);
    expect(isProviderOverride(first)).toBe(false);
  });
});

/**
 * Decision 48a: an all-day series repeats on the days of the DEVICE, so the
 * day its rule is read against is a day on that clock — not the UTC day, which
 * east of Greenwich is the day before.
 *
 * The device's zone is an input here, so the test answers it instead of
 * leaving it to the machine: these expectations would otherwise hold in Berlin
 * and fail on CI, which runs in UTC.
 */
describe('the day an all-day series is read on', () => {
  const DEVICE = 'Europe/Berlin';
  // The restore, not the spy: naming a spy's type here would name the type
  // of what it wraps, and `resolvedOptions` answers a shape of its own.
  let restoreZone: (() => void) | null = null;
  beforeEach(() => {
    const real = Intl.DateTimeFormat.prototype.resolvedOptions;
    const machine = real.call(new Intl.DateTimeFormat()).timeZone;
    const spy = vi
      .spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions')
      .mockImplementation(function (this: Intl.DateTimeFormat) {
        const options = real.call(this);
        // Only a formatter built without a zone asks "where am I".
        return options.timeZone === machine ? { ...options, timeZone: DEVICE } : options;
      });
    restoreZone = () => spy.mockRestore();
  });
  afterEach(() => {
    restoreZone?.();
  });

  it('names the local day, where UTC names the one before', () => {
    // Monday 2026-10-19 in Berlin begins at 22:00 UTC on the Sunday.
    const at = '2026-10-18T22:00:00.000Z';
    expect(seriesDayKey(at, null, true)).toBe('2026-10-19');
    // The same instant in a series WITH a time of day is read on UTC, as it
    // always was: it names an instant, not a day.
    expect(seriesDayKey(at, null, false)).toBe('2026-10-18');
  });

  it('keeps naming the local day after a clock change', () => {
    // Monday 2026-10-26, after the change to winter time: local midnight is
    // 23:00 UTC on the Sunday now.
    expect(seriesDayKey('2026-10-25T23:00:00.000Z', null, true)).toBe('2026-10-26');
  });
});

describe('occurrenceCount and nthOccurrence read a rule as expandEvent does', () => {
  // Weekly Monday 09:00 Berlin across the October clock change.
  const series = {
    id: 'count',
    start: '2026-10-05T07:00:00.000Z',
    end: '2026-10-05T08:00:00.000Z',
    all_day: false,
    recurrence: {
      rrule: 'FREQ=WEEKLY;BYDAY=MO;UNTIL=20261102T080000Z',
      exceptions: [] as string[],
    },
    tzid: 'Europe/Berlin',
  };
  const expanded = expandEvent(series, {
    start: new Date('2026-10-01T00:00:00Z'),
    end: new Date('2026-12-01T00:00:00Z'),
  }).map((occ) => occ.start);

  it('counts the same occurrences, its bound included', () => {
    expect(occurrenceCount(series, 100)).toBe(expanded.length);
    expect(expanded).toHaveLength(5);
  });

  it('stops counting past the limit', () => {
    expect(occurrenceCount(series, 3)).toBe(4);
    expect(
      occurrenceCount({ ...series, recurrence: { ...series.recurrence, rrule: 'FREQ=DAILY' } }, 10),
    ).toBe(11);
  });

  it('gives the nth occurrence as the instant the views show', () => {
    expect(nthOccurrence(series, 1)).toBe(expanded[0]);
    expect(nthOccurrence(series, 5)).toBe(expanded[4]);
    expect(nthOccurrence(series, 5)).toBe('2026-11-02T08:00:00.000Z');
    expect(nthOccurrence(series, 6)).toBeNull();
  });
});

describe('an all-day series ends on the day its UNTIL names (201)', () => {
  /** The device in `zone`, whatever zone the test machine is in. */
  const deviceIn = (zone: string) => {
    const real = new Intl.DateTimeFormat().resolvedOptions();
    return vi
      .spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions')
      .mockReturnValue({ ...real, timeZone: zone });
  };
  // Tuesday 29 December 2026 at the device's midnight, daily until the 31st.
  const midnights: Record<string, string[]> = {
    'Europe/Berlin': ['2026-12-28T23:00:00.000Z', '2026-12-29T23:00:00.000Z', '2026-12-30T23:00:00.000Z'],
    'America/New_York': ['2026-12-29T05:00:00.000Z', '2026-12-30T05:00:00.000Z', '2026-12-31T05:00:00.000Z'],
  };
  for (const [zone, days] of Object.entries(midnights)) {
    for (const rrule of [
      'FREQ=DAILY;UNTIL=20261231T235959Z',
      'FREQ=DAILY;UNTIL=20261231',
      'FREQ=DAILY;UNTIL=20261231T120000',
    ]) {
      it(`${rrule} on a device in ${zone}`, () => {
        const spy = deviceIn(zone);
        try {
          const series = {
            id: 'holiday',
            start: days[0],
            end: new Date(Date.parse(days[0]) + 86_400_000).toISOString(),
            all_day: true,
            recurrence: { rrule, exceptions: [] as string[] },
            tzid: null as string | null,
          };
          const shown = expandEvent(series, {
            start: new Date('2026-12-01T00:00:00Z'),
            end: new Date('2027-01-31T00:00:00Z'),
          }).map((o) => o.start);
          expect(shown).toEqual(days);
          // The counter the bound of a moved series is checked with agrees.
          expect(occurrenceCount(series, 10)).toBe(3);
        } finally {
          spy.mockRestore();
        }
      });
    }
  }

  it('ends on its day when a clock change skips the bound, as the reminders do', () => {
    // Nuuk springs from 23:00 to midnight on 28 March 2026: 23:59:59 that day
    // does not exist. The 28th is the last day here and in host-core.
    const spy = deviceIn('America/Nuuk');
    try {
      const shown = expandEvent(
        {
          id: 'spring',
          start: '2026-03-26T02:00:00.000Z',
          end: '2026-03-27T02:00:00.000Z',
          all_day: true,
          recurrence: { rrule: 'FREQ=DAILY;UNTIL=20260328', exceptions: [] as string[] },
          tzid: null,
        },
        { start: new Date('2026-03-01T00:00:00Z'), end: new Date('2026-04-30T00:00:00Z') },
      ).map((o) => o.start);
      expect(shown).toEqual([
        '2026-03-26T02:00:00.000Z',
        '2026-03-27T02:00:00.000Z',
        '2026-03-28T02:00:00.000Z',
      ]);
    } finally {
      spy.mockRestore();
    }
  });

  // Five days, Monday to Friday, moved a week on across the autumn clock
  // change: the bound's digits move by the same seven days. Moved as an
  // instant, they landed an hour into the next Saturday, and the series
  // gained a day.
  const autumn: Record<string, { from: string; to: string; until: string; moved: string }> = {
    'Europe/Berlin': {
      from: '2026-10-18T22:00:00.000Z',
      to: '2026-10-25T23:00:00.000Z',
      until: '20261023T235959Z',
      moved: '20261030T235959Z',
    },
    'America/New_York': {
      from: '2026-10-26T04:00:00.000Z',
      to: '2026-11-02T05:00:00.000Z',
      until: '20261030T235959Z',
      moved: '20261106T235959Z',
    },
  };
  for (const [zone, { from, to, until, moved }] of Object.entries(autumn)) {
    it(`a series moved across a clock change keeps its days, on a device in ${zone}`, () => {
      const spy = deviceIn(zone);
      try {
        const rrule = `FREQ=DAILY;UNTIL=${until}`;
        expect(movedSeriesUntil(rrule, null, true, from, to)).toBe(moved);
        const series = {
          id: 'week',
          start: to,
          end: new Date(Date.parse(to) + 86_400_000).toISOString(),
          all_day: true,
          recurrence: { rrule: `FREQ=DAILY;UNTIL=${moved}`, exceptions: [] as string[] },
          tzid: null,
        };
        const shown = expandEvent(series, {
          start: new Date('2026-10-01T00:00:00Z'),
          end: new Date('2026-12-01T00:00:00Z'),
        });
        expect(shown).toHaveLength(5);
      } finally {
        spy.mockRestore();
      }
    });
  }
});

// DESIGN-series-time-zone.md, decision 101b: `…T235959Z` on a zone's clock is
// "through that date" there, unless a cut wrote it (105a). A cut and a move
// read an existing end the way the views and the reminders do.
describe("a series' end on its own clock (101b)", () => {
  it('lets a cut on the last evening of a New York series end it before that evening', () => {
    // Daily 20:00 New York, through November 5. Cut at the November 5
    // occurrence (01:00 UTC on November 6): the end of the UTC day spelled
    // November 5 23:59:59 UTC, before the cut, so it won and the cut
    // occurrence stood in both series.
    const out = truncateRRuleBefore(
      'FREQ=DAILY;UNTIL=20261105T235959Z',
      new Date('2026-11-06T01:00:00.000Z'),
      { tzid: 'America/New_York', start: '2026-11-02T01:00:00Z' },
    );
    expect(out).toBe('FREQ=DAILY;UNTIL=20261106T005959Z');
  });

  it('keeps an earlier end as it was written', () => {
    expect(
      truncateRRuleBefore('FREQ=DAILY;UNTIL=20260503T235959Z', new Date('2026-05-10T22:30:00.000Z'), {
        tzid: 'Europe/Berlin',
        start: '2026-04-01T22:30:00Z',
      }),
    ).toBe('FREQ=DAILY;UNTIL=20260503T235959Z');
    // A date stays a date; re-spelled through an instant it became the end of
    // the UTC day.
    expect(
      truncateRRuleBefore('FREQ=DAILY;UNTIL=20260503', new Date('2026-05-10T07:00:00.000Z'), {
        tzid: 'Europe/Berlin',
        start: '2026-05-01T07:00:00Z',
      }),
    ).toBe('FREQ=DAILY;UNTIL=20260503');
  });

  it('keeps an all-day series ending on the day its end names', () => {
    // Re-spelled through its instant, the end of October 31 became November 1
    // east of Greenwich.
    const out = truncateRRuleBefore(
      'FREQ=DAILY;UNTIL=20261031T235959Z',
      new Date(2026, 10, 5),
      { allDay: true, start: new Date(2026, 9, 1).toISOString() },
    );
    expect(out).toBe('FREQ=DAILY;UNTIL=20261031');
  });

  it('leaves an end through a day to the core when the series moves by days', () => {
    // The core moves the digits and keeps the spelling.
    expect(
      movedSeriesUntil(
        'FREQ=DAILY;UNTIL=20261105T235959Z',
        'America/New_York',
        false,
        '2026-11-02T01:00:00.000Z',
        '2026-11-09T01:00:00.000Z',
      ),
    ).toBeUndefined();
  });

  it('writes the end of the day as an instant where the moved time would read it as a cut', () => {
    // Moved from 20:00 to 19:00 New York, "through November 5" spelled
    // `…T235959Z` would read as a cut: the second after it is 19:00 there.
    expect(
      movedSeriesUntil(
        'FREQ=DAILY;UNTIL=20261105T235959Z',
        'America/New_York',
        false,
        '2026-11-02T01:00:00.000Z',
        '2026-11-02T00:00:00.000Z',
      ),
    ).toBe('20261106T045959Z');
  });
});

// A cut at an occurrence the spring change pushes past its gap: daily 02:30
// Berlin, cut at 29 March 2026 (03:30 CEST, 01:30 UTC), its end one second
// before. The views cap at that instant and show 20-28 March.
describe('a series cut in the spring gap (101b)', () => {
  const tzid = 'Europe/Berlin';
  const rrule = 'FREQ=DAILY;UNTIL=20260329T012959Z';
  const master = mkEvent({
    start: '2026-03-20T01:30:00.000Z',
    end: '2026-03-20T02:30:00.000Z',
    recurrence: { rrule, exceptions: [] },
    tzid,
  });
  const window = { start: new Date('2026-03-01T00:00:00.000Z'), end: new Date('2026-05-01T00:00:00.000Z') };

  it('counts and names occurrences as the views show them', () => {
    expect(expandEvent(master, window)).toHaveLength(9);
    expect(occurrenceCount({ start: master.start, recurrence: { rrule }, tzid }, 100)).toBe(9);
    expect(occurrenceCount({ start: '2026-03-25T01:30:00.000Z', recurrence: { rrule }, tzid }, 100)).toBe(4);
    expect(nthOccurrence({ start: master.start, recurrence: { rrule }, tzid }, 9)).toBe('2026-03-28T01:30:00.000Z');
    expect(nthOccurrence({ start: master.start, recurrence: { rrule }, tzid }, 10)).toBeNull();
  });

  for (const days of [1, -1, 7]) {
    it(`keeps its nine occurrences when moved by ${days} days`, () => {
      const start = moveSeriesInstant(master.start, tzid, false, days);
      const until = movedSeriesUntil(rrule, tzid, false, master.start, start);
      const shifted = shiftSeriesRule(rrule, seriesDayKey(master.start, tzid, false), days, false, until);
      expect(shifted.outcome).toBe('shifted');
      if (shifted.outcome !== 'shifted') return;
      const moved = {
        ...master,
        start,
        end: new Date(Date.parse(start) + 3_600_000).toISOString(),
        recurrence: { rrule: shifted.rrule, exceptions: [] },
        tzid,
      };
      expect(expandEvent(moved, window)).toHaveLength(9);
    });
  }

  it('keeps the tail of "this and all following" moved by a day to its four', () => {
    const from = '2026-03-25T01:30:00.000Z';
    const moved = movedTailRule({
      rrule,
      series: { tzid, all_day: false, endsByDate: false },
      from,
      opened: from,
      tail: { start: '2026-03-26T01:30:00.000Z', all_day: false },
    });
    expect(moved.outcome).toBe('shifted');
    if (moved.outcome !== 'shifted') return;
    const tail = {
      ...master,
      start: '2026-03-26T01:30:00.000Z',
      end: '2026-03-26T02:30:00.000Z',
      recurrence: { rrule: moved.rrule, exceptions: [] },
      tzid,
    };
    expect(expandEvent(tail, window)).toHaveLength(4);
  });
});

// Stage 12, part 3: an end is a day on the series' clock, and only the core
// says which day and how to spell it (DESIGN-series-time-zone.md, 140a-142a).
// A daily series in New York at 19:00 in winter starts at 00:00 UTC: there
// `…T235959Z` is one second before an occurrence, which the 105a guard reads
// as a cut.
describe("an end on the series' clock (140a-142a)", () => {
  const NY = 'America/New_York';
  const at1900 = { start: '2026-11-03T00:00:00Z', allDay: false, tzid: NY };
  const at1800 = { start: '2026-11-02T23:00:00Z', allDay: false, tzid: NY };

  describe('movedSeriesUntil', () => {
    it('never moves a cut onto the end of a UTC day (D5)', () => {
      // 18:00 cut before 7 November, moved to 19:00: one second before 00:00
      // UTC would spell `…T235959Z`.
      const moved = movedSeriesUntil(
        'FREQ=DAILY;UNTIL=20261107T225959Z',
        NY,
        false,
        '2026-11-02T23:00:00.000Z',
        '2026-11-03T00:00:00.000Z',
      );
      expect(moved).toBe('20261107T235958Z');
      expect(seriesEndOf(`FREQ=DAILY;UNTIL=${moved}`, at1900, null)?.endDay).toBe('2026-11-06');
    });

    it('spells the end of a day the core reads through as its instant at 19:00', () => {
      expect(
        movedSeriesUntil(
          'FREQ=DAILY;UNTIL=20261110T235959Z',
          NY,
          false,
          '2026-11-02T23:00:00.000Z',
          '2026-11-03T00:00:00.000Z',
        ),
      ).toBe('20261111T045959Z');
    });

    it('moves a canonical end with the time of day and keeps its day', () => {
      const back = movedSeriesUntil(
        'FREQ=DAILY;UNTIL=20261111T045959Z',
        NY,
        false,
        '2026-11-03T00:00:00.000Z',
        '2026-11-02T23:00:00.000Z',
      );
      expect(back).toBe('20261111T035959Z');
      expect(seriesEndOf(`FREQ=DAILY;UNTIL=${back}`, at1800, null)?.endDay).toBe('2026-11-10');
      expect(
        movedSeriesUntil(
          'FREQ=DAILY;UNTIL=20261111T045959Z',
          NY,
          false,
          '2026-11-03T00:00:00.000Z',
          '2026-11-04T00:00:00.000Z',
        ),
      ).toBe('20261112T045959Z');
    });

    it('still moves an hourly end as an instant', () => {
      expect(
        movedSeriesUntil(
          'FREQ=HOURLY;UNTIL=20261110T235959Z',
          NY,
          false,
          '2026-11-03T00:00:00.000Z',
          '2026-11-03T02:00:00.000Z',
        ),
      ).toBe('20261111T015959Z');
    });
  });

  describe('carriedEnd (D1, D4)', () => {
    const legacy = 'FREQ=DAILY;UNTIL=20261110T235959Z';

    it('settles a guarded end through its own date on an ends-by-date calendar, else as the 106a cut', () => {
      expect(carriedEnd(legacy, at1900, true)).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
      expect(carriedEnd(legacy, at1900, false)).toBe('FREQ=DAILY;UNTIL=20261110T235958Z');
      expect(carriedEnd(`RRULE:${legacy}`, at1900, true)).toBe('RRULE:FREQ=DAILY;UNTIL=20261111T045959Z');
    });

    it('leaves every end the guard does not decide as it is', () => {
      for (const endsByDate of [true, false]) {
        expect(carriedEnd(legacy, at1800, endsByDate)).toBe(legacy);
        expect(carriedEnd('FREQ=HOURLY;UNTIL=20261110T235959Z', at1900, endsByDate)).toBe(
          'FREQ=HOURLY;UNTIL=20261110T235959Z',
        );
        expect(carriedEnd(legacy, { ...at1900, tzid: null }, endsByDate)).toBe(legacy);
        expect(carriedEnd(legacy, { ...at1900, allDay: true }, endsByDate)).toBe(legacy);
        expect(carriedEnd('FREQ=DAILY;UNTIL=20261111T045959Z', at1900, endsByDate)).toBe(
          'FREQ=DAILY;UNTIL=20261111T045959Z',
        );
      }
    });
  });

  describe('settledEnd (D3)', () => {
    it('spells a typed day on the facts being saved', () => {
      expect(settledEnd('FREQ=DAILY;UNTIL=20261110T235959Z', at1900)).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
    });

    it('leaves what already reads through the day as it is', () => {
      expect(settledEnd('FREQ=DAILY;UNTIL=20261110T235959Z', at1800)).toBe('FREQ=DAILY;UNTIL=20261110T235959Z');
      expect(settledEnd('FREQ=DAILY;UNTIL=20261111T045959Z', at1900)).toBe('FREQ=DAILY;UNTIL=20261111T045959Z');
      expect(settledEnd('FREQ=DAILY;UNTIL=20261110T235959Z', { ...at1900, allDay: true })).toBe(
        'FREQ=DAILY;UNTIL=20261110T235959Z',
      );
      expect(
        settledEnd('FREQ=DAILY;UNTIL=20261110T235959Z', {
          start: '2026-11-03T05:00:00Z',
          allDay: false,
          tzid: 'Pacific/Honolulu',
        }),
      ).toBe('FREQ=DAILY;UNTIL=20261110T235959Z');
      // East of UTC, 05:00 Berlin: the end of the UTC day is 00:59:59 there,
      // the next second no occurrence.
      expect(
        settledEnd('FREQ=DAILY;UNTIL=20261110T235959Z', {
          start: '2026-11-03T04:00:00Z',
          allDay: false,
          tzid: 'Europe/Berlin',
        }),
      ).toBe('FREQ=DAILY;UNTIL=20261110T235959Z');
      expect(settledEnd(null, at1900)).toBeNull();
    });
  });

  describe('asTypedEnd', () => {
    it("turns a stored end into the day it reaches on its source's clock", () => {
      expect(asTypedEnd('FREQ=DAILY;UNTIL=20261111T045959Z', at1900, false)).toBe(
        'FREQ=DAILY;UNTIL=20261110T235959Z',
      );
      expect(asTypedEnd('FREQ=DAILY;UNTIL=20261110T235959Z', at1900, true)).toBe(
        'FREQ=DAILY;UNTIL=20261110T235959Z',
      );
      expect(asTypedEnd('FREQ=DAILY;UNTIL=20261110T235959Z', at1900, false)).toBe(
        'FREQ=DAILY;UNTIL=20261109T235959Z',
      );
    });

    it('leaves a count, no end and an all-day rule as they are', () => {
      expect(asTypedEnd('FREQ=DAILY;COUNT=5', at1900, true)).toBe('FREQ=DAILY;COUNT=5');
      expect(asTypedEnd('FREQ=DAILY', at1900, true)).toBe('FREQ=DAILY');
      expect(asTypedEnd('FREQ=DAILY;UNTIL=20261110', { ...at1900, allDay: true }, true)).toBe(
        'FREQ=DAILY;UNTIL=20261110',
      );
      expect(asTypedEnd(null, at1900, true)).toBeNull();
    });
  });

  describe('importedRule', () => {
    /** A file's daily series on New York's clock from `start`, ending `until`. */
    const file = (start: string, until: string) => ({
      start,
      all_day: false,
      recurrence: { rrule: `FREQ=DAILY;UNTIL=${until}` },
      tzid: NY,
    });

    it("reads a file's end once as the day it reaches on the file's own facts", () => {
      // 10:00 New York through 10 November, the marker unguarded there.
      expect(importedRule(file('2026-11-03T15:00:00Z', '20261110T235959Z'))).toBe(
        'FREQ=DAILY;UNTIL=20261110T235959Z',
      );
      // 19:00 New York: Outlook's midnight UTC and Google's last second.
      expect(importedRule(file('2026-11-03T00:00:00Z', '20261111T000000Z'))).toBe(
        'FREQ=DAILY;UNTIL=20261110T235959Z',
      );
      expect(importedRule(file('2026-11-03T00:00:00Z', '20261111T045959Z'))).toBe(
        'FREQ=DAILY;UNTIL=20261110T235959Z',
      );
    });

    it('reads a guarded end as the day before the cut: a file stores no end as a date', () => {
      // One second before the 10 November occurrence at 19:00 New York.
      expect(importedRule(file('2026-11-03T00:00:00Z', '20261110T235959Z'))).toBe(
        'FREQ=DAILY;UNTIL=20261109T235959Z',
      );
    });

    it('leaves a rule without an end, an all-day one and none as they are', () => {
      expect(importedRule({ start: '2026-11-03T00:00:00Z', recurrence: { rrule: 'FREQ=DAILY' } })).toBe(
        'FREQ=DAILY',
      );
      expect(
        importedRule({
          start: '2026-11-03T00:00:00Z',
          all_day: true,
          recurrence: { rrule: 'FREQ=DAILY;UNTIL=20261110' },
        }),
      ).toBe('FREQ=DAILY;UNTIL=20261110');
      expect(importedRule({ start: '2026-11-03T00:00:00Z', recurrence: null })).toBeNull();
    });

    it('keeps the end of a rule that repeats more than once a day as written: it is a moment, not a day', () => {
      const tzFile = (rrule: string) => ({
        start: '2026-11-03T15:00:00Z',
        all_day: false,
        recurrence: { rrule },
        tzid: NY,
      });
      for (const rrule of [
        'FREQ=HOURLY;INTERVAL=6;UNTIL=20261110T120000Z',
        'FREQ=DAILY;BYHOUR=10,15;BYMINUTE=0;UNTIL=20261110T180000Z',
        'FREQ=HOURLY;UNTIL=20261110T235959Z',
      ]) {
        expect(importedRule(tzFile(rrule)), rrule).toBe(rrule);
        // And a save leaves it so.
        expect(settledEnd(rrule, { start: '2026-11-03T15:00:00Z', allDay: false, tzid: NY }), rrule).toBe(rrule);
      }
      expect(endIsADay('FREQ=DAILY;UNTIL=20261110T235959Z')).toBe(true);
      expect(endIsADay('FREQ=WEEKLY;BYDAY=MO,WE;BYHOUR=9;UNTIL=20261110T235959Z')).toBe(true);
      expect(endIsADay('FREQ=MINUTELY;UNTIL=20261110T235959Z')).toBe(false);
      expect(endIsADay('FREQ=DAILY;BYMINUTE=0,30')).toBe(false);
    });

    it('settles a guarded end of a rule with several times a day to the cut, so it keeps its moment', () => {
      // 10:00 and 19:00 New York: the second after the end is the 10
      // November 19:00 occurrence, which the file leaves out.
      expect(
        importedRule({
          start: '2026-11-03T15:00:00Z',
          all_day: false,
          recurrence: { rrule: 'FREQ=DAILY;BYHOUR=10,19;UNTIL=20261110T235959Z' },
          tzid: NY,
        }),
      ).toBe('FREQ=DAILY;BYHOUR=10,19;UNTIL=20261110T235958Z');
    });
  });

  it('reads the capability through endsByDateOf only', () => {
    expect(endsByDateOf(undefined)).toBe(false);
    expect(endsByDateOf({ recurrence_capabilities: { ends_by_date: true } })).toBe(true);
    expect(endsByDateOf({ recurrence_capabilities: null })).toBe(false);
  });
});

describe('seenToAnswer', () => {
  const series = {
    id: 'M:series',
    title: 'PUM Runde',
    start: '2026-12-07T09:00:00Z',
    end: '2026-12-07T10:00:00Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  };
  const slot = '2026-12-14T09:00:00.000Z';
  const named = 'M:series::rid::2026-12-14T09:00:00Z';
  const at = (event: { id: string; start: string; end: string }) => [
    event.id,
    Date.parse(event.start),
    Date.parse(event.end),
  ];
  const slotAt = [named, Date.parse(slot), Date.parse('2026-12-14T10:00:00Z')];

  it('is the occurrence that was opened, at the time it was shown at', () => {
    const expanded = {
      ...series,
      id: `M:series@${slot}`,
      series_id: 'M:series',
      occurrence_start: slot,
      start: slot,
      end: '2026-12-14T10:00:00.000Z',
    };
    for (const scope of ['occurrence', 'series', null] as const) {
      expect(at(seenToAnswer(expanded, scope))).toEqual(slotAt);
    }
    // One the provider holds apart, at another time than its slot.
    const own = { ...series, id: named, start: '2026-12-14T15:00:00Z', end: '2026-12-14T16:00:00Z' };
    for (const scope of ['occurrence', 'series', null] as const) {
      expect(seenToAnswer(own, scope)).toEqual(own);
    }
  });

  it("is what the phone's editor holds: the series and the slot, or the series alone", () => {
    expect(at(seenToAnswer(series, 'occurrence', slot))).toEqual(slotAt);
    expect(seenToAnswer(series, 'series', slot)).toBe(series);
    expect(seenToAnswer(series, null)).toBe(series);
  });
});

describe('answerTargetId', () => {
  const series = {
    id: 'M:series',
    calendar_id: 'c',
    start: '2026-12-07T09:00:00Z',
    end: '2026-12-07T10:00:00Z',
    all_day: false,
    recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
  } as unknown as CalendarEvent;
  const expanded = {
    ...series,
    id: 'M:series@2026-12-14T09:00:00.000Z',
    series_id: 'M:series',
    occurrence_start: '2026-12-14T09:00:00.000Z',
  } as unknown as CalendarEvent;
  const override = {
    ...series,
    id: 'M:series::rid::2026-12-21T09:00:00Z',
    start: '2026-12-21T11:00:00Z',
    recurrence: null,
  } as unknown as CalendarEvent;

  it('names one occurrence by its series and slot, opened as such or without a scope', () => {
    expect(answerTargetId(expanded, 'occurrence')).toBe('M:series::rid::2026-12-14T09:00:00Z');
    expect(answerTargetId(expanded, null)).toBe('M:series::rid::2026-12-14T09:00:00Z');
    // A provider's changed occurrence by the slot it fills, not where it moved.
    expect(answerTargetId(override, 'occurrence')).toBe('M:series::rid::2026-12-21T09:00:00Z');
    // The phone's editor holds the series and the slot apart.
    expect(answerTargetId(series, 'occurrence', '2026-12-14T09:00:00.000Z')).toBe(
      'M:series::rid::2026-12-14T09:00:00Z',
    );
  });

  it('names the series where the series was opened, and nothing for "this and all following"', () => {
    expect(answerTargetId(expanded, 'series')).toBe('M:series');
    expect(answerTargetId(series, null)).toBe('M:series');
    expect(answerTargetId(expanded, 'this_and_future')).toBeNull();
  });
});
