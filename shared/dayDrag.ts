// A drag onto another day (DESIGN-event-time-zone.md, stage 3, 3.2: E13, K1).
//
// A timed event dropped on a day keeps its time of day on its own clock: the
// zone its start stores, read through the core, or this device's where it
// stores none, a UTC name or a name tzdata does not know (E10). The days are
// counted so it lands on the day it was dropped on, also in a week in which
// the two clocks change on different days: where the dropped day's count
// lands a day off on this device, a day more or fewer on its own clock is
// taken where that lands on the dropped day (K1). Where neither does, the
// dropped day's count stands. A time its own clock skips on the new day reads
// forward, as a series' drag reads it, and the end keeps the time that passes
// between the two (102a). An all-day event moves by this device's days (48a).
//
// The phone moves no event in its views; the desktop's drags ask here.

import type { FieldClock } from './clockFields';
import { localDateKey } from './dateKey';
import { seriesClockZone } from './seriesClock';
import { instantOf, wallOf } from './wallClock';

const DAY_MS = 86_400_000;

/** Whole days from the day `from` to the day `to`, both `YYYY-MM-DD`. */
function daysBetween(from: string, to: string): number {
  return Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / DAY_MS);
}

/** The day `days` after `date`, both `YYYY-MM-DD`. */
function dayAfter(date: string, days: number): string {
  return new Date(Date.parse(`${date}T00:00:00Z`) + days * DAY_MS).toISOString().slice(0, 10);
}

/** The device's day an instant falls on. */
function deviceDay(at: string): string {
  return localDateKey(new Date(at));
}

/**
 * `at` moved by `days` whole days on `clock`, at the same time of day there;
 * `null` where `at` names no instant. A time the clock skips on the new day
 * reads forward, on the offset before the change; a time it shows twice takes
 * the earlier reading.
 */
export function shiftedOnClock(at: string, days: number, clock: FieldClock): string | null {
  const ms = Date.parse(at);
  if (Number.isNaN(ms)) return null;
  if (days === 0) return new Date(ms).toISOString();
  if (clock.kind === 'device') {
    const when = new Date(ms);
    when.setDate(when.getDate() + days);
    return when.toISOString();
  }
  const wall = wallOf(at, clock.tzid);
  if (wall === null || wall.date === undefined || wall.time === undefined) return null;
  const date = dayAfter(wall.date, days);
  const reading = instantOf(date, wall.time, clock.tzid)?.wall;
  if (reading === undefined) return null;
  const minute =
    reading.reading === 'gap'
      ? Date.parse(`${date}T${wall.time}:00Z`) - reading.offsetBefore * 1000
      : Date.parse(reading.at);
  // The wall time names a minute; its seconds ride along as they were.
  const rest = (wall.second ?? 0) * 1000 + (((ms % 1000) + 1000) % 1000);
  return new Date(minute + rest).toISOString();
}

/**
 * Where a drop onto the device's day `target` puts `start`, and by how many
 * days on its own clock: `shifted(days)` moves it by that many. The dropped
 * day's count, or one day nearer where that alone lands a day off on this
 * device and the nearer one lands on `target` (K1). `null` where `start`
 * names no instant or the clock cannot read it.
 */
export function landingOnDay(
  start: string,
  target: string,
  shifted: (days: number) => string | null,
): { days: number; at: string } | null {
  if (Number.isNaN(Date.parse(start))) return null;
  const days = daysBetween(deviceDay(start), target);
  const at = shifted(days);
  if (at === null) return null;
  const off = daysBetween(target, deviceDay(at));
  if (off !== 0) {
    const nearer = days - Math.sign(off);
    const there = shifted(nearer);
    if (there !== null && deviceDay(there) === target) return { days: nearer, at: there };
  }
  return { days, at };
}

/** The clock a single's start, or one occurrence's, moves on (E10, H5): its
 *  zone's, or this device's where it names none, UTC or an unknown name. */
export function dragClock(event: { all_day?: boolean | null; tzid?: string | null }): FieldClock {
  if (event.all_day === true) return { kind: 'device' };
  const zone = seriesClockZone(event.tzid);
  return zone === null ? { kind: 'device' } : { kind: 'zone', tzid: zone };
}

/**
 * A single, or one occurrence, dropped on the device's day `target`: its new
 * start and end. A timed one keeps its time of day on its own clock and lands
 * on `target` (K1), its end the time that passed after it (102a); an all-day
 * one moves both edges by this device's days (48a). `null` where its start or
 * end names no instant.
 */
export function droppedOnDay(
  event: { start: string; end: string; all_day?: boolean | null; tzid?: string | null },
  target: string,
): { start: string; end: string } | null {
  const startMs = Date.parse(event.start);
  const endMs = Date.parse(event.end);
  if (Number.isNaN(startMs) || Number.isNaN(endMs)) return null;
  if (event.all_day === true) {
    const days = daysBetween(deviceDay(event.start), target);
    const start = shiftedOnClock(event.start, days, { kind: 'device' });
    const end = shiftedOnClock(event.end, days, { kind: 'device' });
    return start === null || end === null ? null : { start, end };
  }
  const clock = dragClock(event);
  const landed = landingOnDay(event.start, target, (days) =>
    shiftedOnClock(event.start, days, clock),
  );
  if (landed === null) return null;
  return {
    start: landed.at,
    end: new Date(Date.parse(landed.at) + endMs - startMs).toISOString(),
  };
}
