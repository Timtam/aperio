import { describe, expect, it } from 'vitest';

import type { DateFormatter } from '../../intl/dateFormat';
import { localDateKey } from '../../intl/dateKey';
import { dayDropSentence, withLandedAfter } from './dayDropSentence';

/**
 * What a drop on a day says (DESIGN-event-time-zone.md, 3.2: K1): the dropped
 * day, or, where the time of day moved on this device, where it starts now.
 */

const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values)}`;
const fmt = {
  format: (date: Date | number, pattern: string) => {
    const d = new Date(date);
    return pattern === 'PPP'
      ? localDateKey(d)
      : `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  },
} as unknown as DateFormatter;

const event = {
  title: 'Call',
  start: new Date(2026, 5, 10, 9, 15).toISOString(),
  all_day: false,
};

describe('dayDropSentence', () => {
  it('names the dropped day where the time of day stayed', () => {
    const landed = new Date(2026, 5, 12, 9, 15).toISOString();
    expect(dayDropSentence(event, '2026-06-12', landed, fmt, t)).toBe(
      'views.eventMovedToDay {"title":"Call","date":"2026-06-12"}',
    );
  });

  it('names the new time where the time of day moved on this device', () => {
    const landed = new Date(2026, 5, 12, 10, 15).toISOString();
    expect(dayDropSentence(event, '2026-06-12', landed, fmt, t)).toBe(
      'views.eventMovedToDayNowAt {"title":"Call","date":"2026-06-12","time":"10:15"}',
    );
  });

  it('names the day it landed on where that is not the dropped one', () => {
    const landed = new Date(2026, 5, 13, 0, 15).toISOString();
    expect(dayDropSentence(event, '2026-06-12', landed, fmt, t)).toBe(
      'views.eventMovedToDayNowAt {"title":"Call","date":"2026-06-13","time":"00:15"}',
    );
  });

  it('names the dropped day for an all-day event and where nothing was reported', () => {
    const landed = new Date(2026, 5, 12, 10, 15).toISOString();
    expect(dayDropSentence({ ...event, all_day: true }, '2026-06-12', landed, fmt, t)).toBe(
      'views.eventMovedToDay {"title":"Call","date":"2026-06-12"}',
    );
    expect(dayDropSentence(event, '2026-06-12', undefined, fmt, t)).toBe(
      'views.eventMovedToDay {"title":"Call","date":"2026-06-12"}',
    );
  });
});

describe('withLandedAfter', () => {
  it('adds where the event starts now where its time of day moved', () => {
    const landed = new Date(2026, 5, 12, 10, 15).toISOString();
    expect(withLandedAfter('Kept.', event, '2026-06-12', landed, fmt, t)).toBe(
      'Kept. views.eventNowAt {"title":"Call","date":"2026-06-12","time":"10:15"}',
    );
  });

  it('adds nothing where it starts where it was dropped', () => {
    const landed = new Date(2026, 5, 12, 9, 15).toISOString();
    expect(withLandedAfter('Kept.', event, '2026-06-12', landed, fmt, t)).toBe('Kept.');
    expect(withLandedAfter('Kept.', event, '2026-06-12', undefined, fmt, t)).toBe('Kept.');
  });
});
