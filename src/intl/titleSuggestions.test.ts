import { describe, expect, it } from 'vitest';

import {
  eventPrefillFrom,
  pickedOverOffer,
  type PrefillableEvent,
  type PrefillableTask,
  prefillTarget,
  taskPrefillFrom,
} from '@aperio/shared';

const pastEvent: PrefillableEvent = {
  id: 'ev-1',
  calendar_id: 'private',
  title: 'Physio',
  description: 'Rezept mitnehmen',
  location: 'Praxis Nord',
  start: '2026-03-02T09:00:00.000Z',
  end: '2026-03-02T09:45:00.000Z',
  all_day: false,
  recurrence: null,
  color_label: 'blue',
  reminders: ['-PT30M'],
  attendees: [],
};

describe('what an earlier event lends a new one', () => {
  it('lends its LENGTH, not its end', () => {
    // The new event is on another day; an end lifted verbatim would put it in
    // the past.
    const fill = eventPrefillFrom(pastEvent);
    expect(fill.durationMinutes).toBe(45);
    expect(fill).not.toHaveProperty('start');
    expect(fill).not.toHaveProperty('end');
  });

  it('lends what makes the appointment itself', () => {
    const fill = eventPrefillFrom(pastEvent);
    expect(fill.location).toBe('Praxis Nord');
    expect(fill.description).toBe('Rezept mitnehmen');
    expect(fill.color_label).toBe('blue');
    expect(fill.reminders).toEqual(['-PT30M']);
    expect(fill.calendar_id).toBe('private');
  });

  it('lends the repetition, but never the old series holes', () => {
    // EXDATEs name instants of the OLD series; on a new one they would punch
    // holes in days the user never touched.
    const weekly: PrefillableEvent = {
      ...pastEvent,
      recurrence: {
        rrule: 'FREQ=WEEKLY;COUNT=10',
        exceptions: ['2026-03-09T09:00:00.000Z'],
      },
    };
    const fill = eventPrefillFrom(weekly);
    expect(fill.rrule).toBe('FREQ=WEEKLY;COUNT=10');
    expect(fill).not.toHaveProperty('exceptions');
  });

  it('drops a repetition that has already ended', () => {
    // An UNTIL in the past would create a series with nothing in it, which
    // reads as the app having quietly dropped the repetition.
    const ended: PrefillableEvent = {
      ...pastEvent,
      recurrence: {
        rrule: 'FREQ=WEEKLY;UNTIL=20260401T090000Z',
        exceptions: [],
      },
    };
    expect(eventPrefillFrom(ended, new Date('2026-08-10T00:00:00Z')).rrule).toBeNull();
    // …but one that has not is kept.
    expect(eventPrefillFrom(ended, new Date('2026-03-10T00:00:00Z')).rrule).toBe(
      'FREQ=WEEKLY;UNTIL=20260401T090000Z',
    );
  });

  it('keeps a COUNT-bounded repetition, which counts from wherever it starts', () => {
    const counted: PrefillableEvent = {
      ...pastEvent,
      recurrence: { rrule: 'FREQ=WEEKLY;COUNT=4', exceptions: [] },
    };
    expect(eventPrefillFrom(counted, new Date('2030-01-01T00:00:00Z')).rrule).toBe(
      'FREQ=WEEKLY;COUNT=4',
    );
  });
});

describe('what an earlier task lends a new one', () => {
  const pastTask: PrefillableTask = {
    id: 't-1',
    list_id: 'privat',
    title: 'Steuer sortieren',
    description: 'Belege aus dem Ordner',
    priority: 'high',
    effort: 'large',
    color_label: 'red',
    reminders: ['-P1D'],
    recurrence: 'FREQ=MONTHLY',
    deadline_reminder_days: 3,
  };

  it('lends everything but when it is due', () => {
    const fill = taskPrefillFrom(pastTask);
    expect(fill).toEqual({
      title: 'Steuer sortieren',
      list_id: 'privat',
      description: 'Belege aus dem Ordner',
      priority: 'high',
      effort: 'large',
      color_label: 'red',
      reminders: ['-P1D'],
      recurrence: 'FREQ=MONTHLY',
      deadline_reminder_days: 3,
    });
    // Explicitly NOT: dates, status, or who it was assigned to — a task copied
    // from one assigned to a colleague would quietly put work on their plate.
    expect(fill).not.toHaveProperty('scheduled_date');
    expect(fill).not.toHaveProperty('deadline_date');
    expect(fill).not.toHaveProperty('status');
    expect(fill).not.toHaveProperty('assignees');
  });
});

describe('where a filled-in item goes (decisions 160 and 161)', () => {
  const CONTAINERS = [
    { id: 'cal-local', name: 'Kalender', read_only: false },
    { id: 'cal-work', name: 'Arbeit', read_only: false },
    { id: 'cal-feed', name: 'Abo', read_only: true },
  ];

  it('goes where the offer comes from, unless that takes nothing new or you chose', () => {
    expect(prefillTarget('cal-work', CONTAINERS, false)).toEqual({ kind: 'offer', id: 'cal-work' });
    expect(prefillTarget('cal-work', CONTAINERS, true)).toEqual({ kind: 'pinned' });
    expect(prefillTarget('cal-feed', CONTAINERS, false)).toEqual({ kind: 'readOnly', name: 'Abo' });
    expect(prefillTarget('cal-gone', CONTAINERS, false)).toEqual({ kind: 'unknown' });
    expect(prefillTarget('', CONTAINERS, false)).toEqual({ kind: 'none' });
  });

  it('counts a picker as chosen only when it was left off its default', () => {
    expect(pickedOverOffer(false, 'cal-work', 'cal-local')).toBe(false);
    // Arrowed through and back: moved, but not chosen.
    expect(pickedOverOffer(true, 'cal-local', 'cal-local')).toBe(false);
    expect(pickedOverOffer(true, 'cal-work', 'cal-local')).toBe(true);
    expect(pickedOverOffer(true, 'cal-work', null)).toBe(true);
  });
});
