import { afterEach, describe, expect, it } from 'vitest';

import { selectedCalendarDay } from './calendarDay';

/**
 * The day a new task is planned on when it is made from the calendar (Toni,
 * 2026-12-16): the day the calendar has selected; none where nothing names
 * a day — the tasks, contacts and year views, the backlog rail.
 */

afterEach(() => {
  document.body.innerHTML = '';
});

const ANCHOR = new Date(2026, 11, 16, 9, 30);

describe('selectedCalendarDay', () => {
  it('is the day the day, week and month views stand on', () => {
    for (const view of ['day', 'week', 'month'] as const) {
      expect(selectedCalendarDay(view, ANCHOR), view).toBe('2026-12-16');
    }
  });

  it('is none in the year view, which selects months (review round 1 of #310)', () => {
    expect(selectedCalendarDay('year', ANCHOR)).toBeUndefined();
  });

  it('is none with the focus in the backlog rail, which stands on no day (review round 1 of #310)', () => {
    document.body.innerHTML =
      '<div data-active-view-root><div data-region="backlog"><ul tabindex="0"></ul></div></div>';
    document.querySelector<HTMLElement>('ul')!.focus();
    expect(selectedCalendarDay('week', ANCHOR)).toBeUndefined();
    expect(selectedCalendarDay('month', ANCHOR)).toBeUndefined();
    // Out of the rail, the week's day again.
    document.querySelector<HTMLElement>('ul')!.blur();
    expect(selectedCalendarDay('week', ANCHOR)).toBe('2026-12-16');
  });

  it('is none in the tasks and contacts views: a task made there starts in the backlog', () => {
    expect(selectedCalendarDay('tasks', ANCHOR)).toBeUndefined();
    expect(selectedCalendarDay('contacts', ANCHOR)).toBeUndefined();
  });

  it("is the agenda's selected entry's day, which the agenda moves without the anchor", () => {
    document.body.innerHTML =
      '<div data-active-view-root><ul data-active-day="2026-12-22"></ul></div>';
    expect(selectedCalendarDay('agenda', ANCHOR)).toBe('2026-12-22');
    // An empty agenda names no entry and stands on its anchor.
    document.body.innerHTML = '<div data-active-view-root><ul></ul></div>';
    expect(selectedCalendarDay('agenda', ANCHOR)).toBe('2026-12-16');
  });

  it('reads no day outside the active view', () => {
    document.body.innerHTML = '<ul data-active-day="2026-12-22"></ul>';
    expect(selectedCalendarDay('agenda', ANCHOR)).toBe('2026-12-16');
  });
});
