import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { CalendarEvent } from '../api/types';
import { localDateKey } from '@aperio/shared';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import { OriginalKeptError, moveEventToSlot } from './moveActions';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * A drop on a day moves an event on its own clock (DESIGN-event-time-zone.md,
 * 3.2: E13, K1, K6): a single and one occurrence keep their time of day on
 * their zone and land on the dropped day, a whole series moves by the days
 * dragged, and the caller hears where it landed.
 */

const DAY = 86_400_000;

/** Dropped on a day: its time of day stays. */
const moveEventToDay = (
  event: CalendarEvent,
  dayKey: string,
  scope?: 'occurrence' | 'series',
  calendar?: Parameters<typeof moveEventToSlot>[4],
  options?: Parameters<typeof moveEventToSlot>[5],
) => moveEventToSlot(event, dayKey, null, scope, calendar, options);

/** The device's day `days` after the one `iso` falls on. */
const dayAfter = (iso: string | Date, days: number) => {
  const d = new Date(iso);
  return localDateKey(new Date(d.getFullYear(), d.getMonth(), d.getDate() + days));
};

/** The first day of 2026 the device's clock changes on, and whether it then
 *  shows a later time (spring); `null` on a clock that never changes, or
 *  changes by another than a whole hour or before midnight. */
function deviceChange(): { day: Date; later: boolean } | null {
  for (let d = 2; d <= 365; d++) {
    const noon = new Date(2026, 0, d, 12).getTimezoneOffset();
    const before = new Date(2026, 0, d - 1, 12).getTimezoneOffset();
    if (noon === before) continue;
    // The cases near midnight need a whole hour, changed after the day
    // before has ended: Lord Howe's half hour moves 00:30 only to midnight,
    // and Greenland's change at 23:00 skips 23:30.
    const lastMinute = new Date(2026, 0, d - 1, 23, 59).getTimezoneOffset();
    if (Math.abs(noon - before) !== 60 || lastMinute !== before) return null;
    return { day: new Date(2026, 0, d), later: noon < before };
  }
  return null;
}

/** A New York single on Saturday 12:00, the day before New York's change to
 *  summer time. */
const single = (extra: Partial<CalendarEvent> = {}) =>
  ({
    id: 'p1',
    calendar_id: 'c1',
    title: 'Call',
    description: null,
    location: null,
    start: '2026-03-07T17:00:00.000Z',
    end: '2026-03-07T18:00:00.000Z',
    all_day: false,
    recurrence: null,
    tzid: 'America/New_York',
    end_tzid: 'America/New_York',
    color_label: null,
    reminders: [],
    sound: null,
    attendees: [],
    ...extra,
  }) as unknown as CalendarEvent;

/** The event or request the command `cmd` was sent with. */
const sent = (cmd: string) => {
  const call = invokeMock.mock.calls.find(([name]) => name === cmd);
  return call?.[1].event ?? call?.[1].request ?? call?.[1].detach.event;
};

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(() => Promise.resolve({}));
});

describe('a single or one occurrence dropped on a day', () => {
  it('keeps its time of day on its zone and says where it landed', async () => {
    const event = single();
    const landed = vi.fn();
    expect(await moveEventToDay(event, dayAfter(event.start, 1), 'series', null, { onLanded: landed })).toBe(true);
    // 12:00 in New York, now in summer time, on any device.
    expect(sent('update_event')).toMatchObject({
      start: '2026-03-08T16:00:00.000Z',
      end: '2026-03-08T17:00:00.000Z',
      tzid: 'America/New_York',
      end_tzid: 'America/New_York',
    });
    expect(landed).toHaveBeenCalledWith('2026-03-08T16:00:00.000Z');
  });

  it('keeps the time that passes to an end on another zone (102a)', async () => {
    // Berlin 10:00 to New York 13:00: nine hours, which a day on end at 14:00
    // in New York.
    const event = single({
      start: '2026-03-07T09:00:00.000Z',
      end: '2026-03-07T18:00:00.000Z',
      tzid: 'Europe/Berlin',
    });
    await moveEventToDay(event, dayAfter(event.start, 1));
    expect(sent('update_event')).toMatchObject({
      start: '2026-03-08T09:00:00.000Z',
      end: '2026-03-08T18:00:00.000Z',
    });
  });

  it('writes an occurrence in place on its zone', async () => {
    const occ = single({
      id: 'e1@2026-03-07T17:00:00.000Z',
      series_id: 'e1',
      occurrence_start: '2026-03-07T17:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
    } as Partial<CalendarEvent>);
    const landed = vi.fn();
    await moveEventToDay(
      occ,
      dayAfter(occ.start, 1),
      'occurrence',
      { stores_occurrence_exceptions: true },
      { onLanded: landed },
    );
    expect(sent('update_event').start).toBe('2026-03-08T16:00:00.000Z');
    expect(landed).toHaveBeenCalledWith('2026-03-08T16:00:00.000Z');
  });

  it('carves an occurrence out on its zone', async () => {
    const occ = single({
      id: 'e1@2026-03-07T17:00:00.000Z',
      series_id: 'e1',
      occurrence_start: '2026-03-07T17:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
    } as Partial<CalendarEvent>);
    const landed = vi.fn();
    await moveEventToDay(occ, dayAfter(occ.start, 1), 'occurrence', null, { onLanded: landed });
    expect(sent('detach_occurrence')).toMatchObject({
      start: '2026-03-08T16:00:00.000Z',
      end: '2026-03-08T17:00:00.000Z',
    });
    expect(landed).toHaveBeenCalledWith('2026-03-08T16:00:00.000Z');
  });

  it('says where a carved-out copy landed when its original stayed (277)', async () => {
    const occ = single({
      id: 'e1@2026-03-07T17:00:00.000Z',
      series_id: 'e1',
      occurrence_start: '2026-03-07T17:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
    } as Partial<CalendarEvent>);
    invokeMock.mockResolvedValue({
      id: 'copy',
      title: 'Call',
      calendar_id: 'c1',
      original_left_in: { container: 'c1', deletion: 'busy' },
    });
    const landed = vi.fn();
    await expect(
      moveEventToDay(occ, dayAfter(occ.start, 1), 'occurrence', null, { onLanded: landed }),
    ).rejects.toBeInstanceOf(OriginalKeptError);
    expect(landed).toHaveBeenCalledWith('2026-03-08T16:00:00.000Z');
  });

  it('says nothing landed where no copy was written', async () => {
    const occ = single({
      id: 'e1@2026-03-07T17:00:00.000Z',
      series_id: 'e1',
      occurrence_start: '2026-03-07T17:00:00.000Z',
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
    } as Partial<CalendarEvent>);
    const busy = coreError(Facts.busy());
    invokeMock.mockRejectedValue(busy);
    const landed = vi.fn();
    await expect(
      moveEventToDay(occ, dayAfter(occ.start, 1), 'occurrence', null, { onLanded: landed }),
    ).rejects.toMatchObject({ code: busy.code, message: busy.message });
    expect(landed).not.toHaveBeenCalled();
  });

  it("still places a drop in the hour grid on the device's clock (T13)", async () => {
    const event = single();
    const target = dayAfter(event.start, 1);
    await moveEventToSlot(event, target, 9 * 60);
    const start = new Date(sent('update_event').start);
    expect(localDateKey(start)).toBe(target);
    expect([start.getHours(), start.getMinutes()]).toEqual([9, 0]);
  });

  const change = deviceChange();
  it.skipIf(change === null)(
    "lands on the dropped day in the week the device's clock changes (K1)",
    async () => {
      // Tokyo never changes its clock; near midnight the device's change
      // moves it into another day, and the count of days makes up for it.
      const { day, later } = change!;
      const before = new Date(day.getFullYear(), day.getMonth(), day.getDate() - 1, later ? 23 : 0, 30);
      const event = single({
        start: before.toISOString(),
        end: new Date(before.getTime() + 30 * 60_000).toISOString(),
        tzid: 'Asia/Tokyo',
        end_tzid: 'Asia/Tokyo',
      });
      const target = dayAfter(before, 2);
      await moveEventToDay(event, target);
      const start = sent('update_event').start;
      expect(start).toBe(new Date(before.getTime() + (later ? 1 : 3) * DAY).toISOString());
      expect(localDateKey(new Date(start))).toBe(target);
    },
  );
});

describe('a whole series dropped on a day', () => {
  const change = deviceChange();
  it.skipIf(change === null)(
    "moves by the days dragged on its own clock, also across the device's change (K6)",
    async () => {
      // A series without a zone repeats on UTC. Near UTC's midnight, the
      // device's shifted start read on that clock lies a day nearer or
      // further after the device changes its clock: counted from it, the
      // series moved a day too few or too many.
      const { day, later } = change!;
      const before = new Date(
        Date.UTC(day.getFullYear(), day.getMonth(), day.getDate() - 2, later ? 0 : 23, 30),
      );
      const master = single({
        id: 's1',
        start: before.toISOString(),
        end: new Date(before.getTime() + 30 * 60_000).toISOString(),
        tzid: null,
        end_tzid: null,
        recurrence: { rrule: 'FREQ=DAILY;COUNT=20', exceptions: [] },
      } as Partial<CalendarEvent>);
      invokeMock.mockImplementation((cmd: string) =>
        Promise.resolve(cmd === 'get_event_by_id' ? master : {}),
      );
      const landed = vi.fn();
      expect(await moveEventToDay(master, dayAfter(before, 4), 'series', null, { onLanded: landed })).toBe(true);
      const start = sent('update_event').start;
      expect(start).toBe(new Date(before.getTime() + 4 * DAY).toISOString());
      expect(landed).toHaveBeenCalledWith(start);
    },
  );

  it.skipIf(change === null)(
    'moves by the days dragged even where its row then shows a day off (K6)',
    async () => {
      // Near the device's midnight, the day before it changes its clock: on
      // UTC's clock the dragged row lands an hour off on this device, past
      // midnight into the next day or back into the day before. A whole series
      // still moves by the days dragged, never by the count that would land
      // the row on the dropped day (K1 is for a single and one occurrence).
      const { day, later } = change!;
      const before = new Date(day.getFullYear(), day.getMonth(), day.getDate() - 1, later ? 23 : 0, 30);
      const master = single({
        id: 's1',
        start: before.toISOString(),
        end: new Date(before.getTime() + 30 * 60_000).toISOString(),
        tzid: null,
        end_tzid: null,
        recurrence: { rrule: 'FREQ=DAILY;COUNT=20', exceptions: [] },
      } as Partial<CalendarEvent>);
      invokeMock.mockImplementation((cmd: string) =>
        Promise.resolve(cmd === 'get_event_by_id' ? master : {}),
      );
      const landed = vi.fn();
      await moveEventToDay(master, dayAfter(before, 2), 'series', null, { onLanded: landed });
      const start = sent('update_event').start;
      expect(start).toBe(new Date(before.getTime() + 2 * DAY).toISOString());
      expect(localDateKey(new Date(start))).toBe(dayAfter(before, later ? 3 : 1));
      expect(landed).toHaveBeenCalledWith(start);
    },
  );

  it('says where a zoned series row landed', async () => {
    // Fridays 09:00 in New York, dragged on to Monday across New York's
    // change to summer time.
    const master = single({
      id: 's1',
      start: '2026-03-06T14:00:00.000Z',
      end: '2026-03-06T14:30:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=FR', exceptions: [] },
    } as Partial<CalendarEvent>);
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(cmd === 'get_event_by_id' ? master : {}),
    );
    const landed = vi.fn();
    await moveEventToDay(master, dayAfter(master.start, 3), 'series', null, { onLanded: landed });
    expect(sent('update_event').start).toBe('2026-03-09T13:00:00.000Z');
    expect(landed).toHaveBeenCalledWith('2026-03-09T13:00:00.000Z');
  });
});
