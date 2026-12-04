import { describe, expect, it } from 'vitest';

import { wallOf } from '@aperio/shared';

import { exceptionsAtSeriesTime, expandEvent, seriesTimesFromOccurrenceEdit } from './recurrence';

// A weekly series at 09:00 New York time, written in June (EDT, UTC-4). The
// zone is not the device's on any machine these run on, so the series' clock
// and the device's clock differ.
const SERIES = { start: '2026-06-15T13:00:00.000Z', end: '2026-06-15T14:00:00.000Z' };
const NY = 'America/New_York';
/** A later occurrence, still in summer time. */
const JULY = { start: '2026-07-06T13:00:00.000Z', end: '2026-07-06T14:00:00.000Z' };
/** An occurrence in winter time (EST, UTC-5): 09:00 there is 14:00 UTC. */
const DECEMBER = { start: '2026-12-07T14:00:00.000Z', end: '2026-12-07T15:00:00.000Z' };

/** `iso` moved by `days` on the device's calendar, keeping the device's reading. */
function onDevice(iso: string, days: number): string {
  const when = new Date(iso);
  when.setDate(when.getDate() + days);
  return when.toISOString();
}

/**
 * A series zone whose clock moves against the test machine's between `from`
 * and `to`. The machine's zone is the device's here, and the device's old
 * reading of a time is what these tests must tell apart from the series'. CI
 * runs them in UTC, New York and Auckland, so no single zone would do: New
 * York changes its clocks in March 2026 where the machine does not, Tokyo
 * never does.
 */
function zoneMovingAgainstMachine(from: string, to: string): string {
  const machine = (iso: string) => -new Date(iso).getTimezoneOffset();
  const on = (iso: string, zone: string) => {
    const wall = wallOf(iso, zone);
    if (!wall?.date || !wall.time) throw new Error(`no reading of ${iso} in ${zone}`);
    return (Date.parse(`${wall.date}T${wall.time}:00Z`) - Date.parse(iso)) / 60_000;
  };
  const moved = machine(to) - machine(from);
  const zone = ['America/New_York', 'Asia/Tokyo'].find((candidate) => on(to, candidate) - on(from, candidate) !== moved);
  if (zone === undefined) throw new Error('no zone moves against this machine');
  return zone;
}

describe('seriesTimesFromOccurrenceEdit on the series clock (stage 12)', () => {
  // The fields of "this and all following" and of the whole series stand on
  // the series' clock: a time is read there, whatever the device reads.
  const onNewYork = { kind: 'series', tzid: NY } as const;

  it('takes a typed time the device reads as before', () => {
    // Three weeks on at the time the device read before: on the series'
    // clock, which changed against the device's meanwhile, another time.
    const occurrence = { start: '2026-03-03T15:00:00.000Z', end: '2026-03-03T16:00:00.000Z' };
    const edited = { start: onDevice(occurrence.start, 21), end: onDevice(occurrence.end, 21) };
    const zone = zoneMovingAgainstMachine(occurrence.start, edited.start);
    const onSeries = { kind: 'series', tzid: zone } as const;
    expect(seriesTimesFromOccurrenceEdit(occurrence, zone, occurrence, edited, false, onSeries)).toEqual(edited);
    // Read on the device's clock, as before stage 12, the time looks untouched.
    expect(seriesTimesFromOccurrenceEdit(occurrence, zone, occurrence, edited, false).start).not.toBe(
      edited.start,
    );
  });

  it('keeps the series time when only the date moved on its clock', () => {
    const winter = { start: '2026-03-03T15:00:00.000Z', end: '2026-03-03T16:00:00.000Z' };
    // Three weeks on, still 10:00 New York, now in summer time.
    const edited = { start: '2026-03-24T14:00:00.000Z', end: '2026-03-24T15:00:00.000Z' };
    expect(seriesTimesFromOccurrenceEdit(winter, NY, winter, edited, false, onNewYork)).toEqual(edited);
  });
});

describe('seriesTimesFromOccurrenceEdit', () => {
  it('leaves the series where it is when the fields are untouched', () => {
    expect(seriesTimesFromOccurrenceEdit(SERIES, NY, JULY, JULY, false)).toEqual(SERIES);
  });

  it('gives the series a new time of day on its own day', () => {
    const edited = { start: '2026-07-06T14:30:00.000Z', end: '2026-07-06T15:30:00.000Z' };
    expect(seriesTimesFromOccurrenceEdit(SERIES, NY, JULY, edited, false)).toEqual({
      start: '2026-06-15T14:30:00.000Z',
      end: '2026-06-15T15:30:00.000Z',
    });
  });

  it('moves the series start by the days the date moved', () => {
    const edited = { start: '2026-07-07T13:00:00.000Z', end: '2026-07-07T14:00:00.000Z' };
    expect(seriesTimesFromOccurrenceEdit(SERIES, NY, JULY, edited, false)).toEqual({
      start: '2026-06-16T13:00:00.000Z',
      end: '2026-06-16T14:00:00.000Z',
    });
  });

  it('reads the time of day on the series clock, across a clock change', () => {
    // Only the end of a winter occurrence changed. Its 14:00 UTC is the same
    // 09:00 in New York as the summer start, so the start must not move.
    const edited = { start: DECEMBER.start, end: '2026-12-07T15:30:00.000Z' };
    expect(seriesTimesFromOccurrenceEdit(SERIES, NY, DECEMBER, edited, false)).toEqual({
      start: SERIES.start,
      end: '2026-06-15T14:30:00.000Z',
    });
  });

  it('keeps the series time when only the date moved across a clock change on the device', () => {
    // A series without a zone runs in UTC. The form shows the device's clock,
    // and an untouched time a week later, past the device's clock change, is
    // another UTC time; the series must still keep its own.
    const series = { start: '2026-06-15T07:00:00.000Z', end: '2026-06-15T08:00:00.000Z' };
    const occurrence = { start: '2026-10-19T07:00:00.000Z', end: '2026-10-19T08:00:00.000Z' };
    const edited = { start: onDevice(occurrence.start, 7), end: onDevice(occurrence.end, 7) };
    expect(seriesTimesFromOccurrenceEdit(series, null, occurrence, edited, false)).toEqual({
      start: '2026-06-22T07:00:00.000Z',
      end: '2026-06-22T08:00:00.000Z',
    });
  });

  it('counts an untouched time by device days across a clock change near midnight', () => {
    // A series without a zone at 23:30 UTC. Its October occurrence moved a week
    // later on the device, time untouched: past the device's clock change that
    // is 00:30 UTC the next day, but the series still moves by seven days.
    const series = { start: '2026-06-15T23:30:00.000Z', end: '2026-06-16T00:30:00.000Z' };
    const occurrence = { start: '2026-10-19T23:30:00.000Z', end: '2026-10-20T00:30:00.000Z' };
    const edited = { start: onDevice(occurrence.start, 7), end: onDevice(occurrence.end, 7) };
    expect(seriesTimesFromOccurrenceEdit(series, null, occurrence, edited, false)).toEqual({
      start: '2026-06-22T23:30:00.000Z',
      end: '2026-06-23T00:30:00.000Z',
    });
  });

  it('moves an all-day series by local days and keeps the edited length', () => {
    const local = (y: number, m: number, d: number) => new Date(y, m - 1, d).toISOString();
    const series = { start: local(2026, 6, 15), end: local(2026, 6, 16) };
    const occurrence = { start: local(2026, 7, 6), end: local(2026, 7, 7) };
    const edited = { start: local(2026, 7, 8), end: local(2026, 7, 10) };
    expect(seriesTimesFromOccurrenceEdit(series, null, occurrence, edited, true)).toEqual({
      start: local(2026, 6, 17),
      end: local(2026, 6, 19),
    });
  });
});

describe('exceptionsAtSeriesTime', () => {
  // The zone is the series' own, on the event (T1), handed in beside its repeat.
  const recurrence = {
    rrule: 'FREQ=WEEKLY;BYDAY=MO',
    exceptions: ['2026-06-22T13:00:00.000Z', '2026-12-14T14:00:00.000Z'],
  };

  it('moves every exception to the new time of day on the series clock', () => {
    expect(
      exceptionsAtSeriesTime(recurrence, NY, SERIES.start, '2026-06-15T14:30:00.000Z', false),
    ).toEqual({
      ...recurrence,
      // 10:30 in New York: 14:30 UTC in summer, 15:30 UTC in winter.
      exceptions: ['2026-06-22T14:30:00.000Z', '2026-12-14T15:30:00.000Z'],
    });
  });

  // The case needs a device on which both instants share a date: one on New
  // York's clock (or within an hour or so of it) sees the user change the
  // date as well, which moves only the series start, and skips here by name.
  const sameDeviceDate =
    new Date('2026-06-15T01:00:00.000Z').toDateString() ===
    new Date('2026-06-15T05:00:00.000Z').toDateString();
  it.skipIf(!sameDeviceDate)(
    'moves an exception a day when the new time crosses midnight on the series clock (device date unchanged)',
    () => {
      // 21:00 in New York becomes 01:00 the next day there, on the same date on
      // the device. The occurrences move a day on the series' clock; an exception
      // left on its day would cancel the occurrence before the one it cancelled.
      const daily = { rrule: 'FREQ=DAILY', exceptions: ['2026-06-18T01:00:00.000Z'] };
      expect(
        exceptionsAtSeriesTime(daily, NY, '2026-06-15T01:00:00.000Z', '2026-06-15T05:00:00.000Z', false),
      ).toEqual({ ...daily, exceptions: ['2026-06-18T05:00:00.000Z'] });
    },
  );

  it('keeps exceptions on their day for a rule that names its weekdays', () => {
    // Mondays at 21:00 in New York, moved to 01:00 there: the editors write the
    // rule back as it is, so the series stays on Mondays on its clock, and the
    // exception has to stay on its Monday to cancel that occurrence.
    const weekly = {
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: ['2026-06-23T01:00:00.000Z'],
    };
    const start = '2026-06-16T05:00:00.000Z';
    const moved = exceptionsAtSeriesTime(weekly, NY, '2026-06-16T01:00:00.000Z', start, false);
    const occurrences = expandEvent(
      { id: 's', start, end: '2026-06-16T06:00:00.000Z', recurrence: moved, tzid: NY },
      { start: new Date('2026-06-01T00:00:00.000Z'), end: new Date('2026-07-10T00:00:00.000Z') },
    ).map((o) => o.start);
    expect(occurrences).not.toContain('2026-06-22T05:00:00.000Z');
    expect(occurrences).toContain('2026-06-29T05:00:00.000Z');
  });

  it('leaves the exceptions alone when only the date moved', () => {
    expect(exceptionsAtSeriesTime(recurrence, NY, SERIES.start, '2026-06-16T13:00:00.000Z', false)).toBe(
      recurrence,
    );
  });

  it('leaves an all-day series alone', () => {
    expect(exceptionsAtSeriesTime(recurrence, NY, SERIES.start, '2026-06-15T14:30:00.000Z', true)).toBe(
      recurrence,
    );
  });
});
