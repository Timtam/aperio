import { describe, expect, it } from 'vitest';

import { seriesTimesFromOccurrenceEdit, wallOf } from '@aperio/shared';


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
  const onNewYork = { kind: 'zone', tzid: NY } as const;

  it('takes a typed time the device reads as before', () => {
    // Three weeks on at the time the device read before: on the series'
    // clock, which changed against the device's meanwhile, another time.
    const occurrence = { start: '2026-03-03T15:00:00.000Z', end: '2026-03-03T16:00:00.000Z' };
    const edited = { start: onDevice(occurrence.start, 21), end: onDevice(occurrence.end, 21) };
    const zone = zoneMovingAgainstMachine(occurrence.start, edited.start);
    const onSeries = { kind: 'zone', tzid: zone } as const;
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
