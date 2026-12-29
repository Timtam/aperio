import { afterEach, describe, expect, it, vi } from 'vitest';

import { dayOffers, gridSlots, dropMinute, rangeOf, viewDays } from '@aperio/shared';

// The rules are tested in the core (`view_days.rs`, `day_grid.rs`); here only what the
// doors to them add.

afterEach(() => {
  vi.useRealTimers();
});

describe('viewDays', () => {
  it('names every day once, at its midnight, also where the clock changes', () => {
    // March and October hold a change of the clock in Berlin and New York.
    for (const month of [2, 9, 10]) {
      const days = viewDays('month', new Date(2026, month, 15, 17, 30), 1);
      const last = new Date(2026, month + 1, 0).getDate();
      expect(days).toEqual(
        Array.from({ length: last }, (_, at) => new Date(2026, month, at + 1)),
      );
    }
  });

  it('ranges from the first moment to the last one', () => {
    const { start, end } = rangeOf(viewDays('week', new Date(2026, 4, 19), 1));
    expect(start).toEqual(new Date(2026, 4, 18));
    expect(end).toEqual(new Date(2026, 4, 24, 23, 59, 59, 999));
  });
});

describe('dayOffers', () => {
  it('counts from the day of this device', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 4, 19, 23, 59));
    expect(dayOffers(0).map(({ name, day }) => [name, day])).toEqual([
      ['today', '2026-05-19'],
      ['tomorrow', '2026-05-20'],
      ['weekend', '2026-05-23'],
      ['nextWeek', '2026-05-24'],
    ]);
  });
});

describe('gridSlots', () => {
  const window = { startMin: 480, endMin: 1200 };

  it('keeps each item to its own index and leaves out what has no place', () => {
    const slots = gridSlots(
      ['all day', '10:00', '19:00'],
      (item) => (item === 'all day' ? null : { time: item, endTime: null }),
      window,
    );
    expect([...slots.keys()]).toEqual([1, 2]);
    expect(slots.get(1)!.topFraction).toBeCloseTo(120 / 720);
    expect(slots.get(2)!.topFraction).toBeCloseTo(660 / 720);
  });

  it('asks nothing for an empty day', () => {
    expect(gridSlots([], () => null, window).size).toBe(0);
  });
});

describe('dropMinute', () => {
  it('measures the pointer against the canvas', () => {
    const window = { startMin: 480, endMin: 1200 };
    expect(dropMinute(300, { top: 100, height: 720 }, window)).toBe(480 + 195);
    expect(dropMinute(300, { top: 100, height: 0 }, window)).toBe(480);
  });
});
