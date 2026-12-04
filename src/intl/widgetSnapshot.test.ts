import { describe, expect, it } from 'vitest';

import {
  TASK_RECURRENCE_DEFAULT,
  WIDGET_SNAPSHOT_VERSION,
  buildWidgetSnapshot,
  isRecurringProjection,
  toBackend,
  type EventGroup,
  type RecurringEventLike,
} from '@aperio/shared';

import type { Task, TaskUser } from '../api/types';

/** A minimal event the builder can consume, plus the two fields the accessors
 *  pull out (the frontends spell them differently, hence the accessors). */
interface TestEvent extends RecurringEventLike {
  calendar_id: string;
  title: string;
  all_day: boolean;
  location?: string | null;
  description?: string | null;
}

const baseEvent: TestEvent = {
  id: 'e1',
  calendar_id: 'cal',
  title: 'Standup',
  start: '2026-08-03T08:00:00Z',
  end: '2026-08-03T08:30:00Z',
  all_day: false,
  recurrence: null,
};

const baseTask: Task = {
  id: 't1',
  list_id: 'list',
  title: 'thing',
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  scheduled_date: null,
  scheduled_time: null,
  scheduled_end_time: null,
  deadline_date: null,
  deadline_time: null,
  deadline_reminder_days: null,
  recurrence: null,
  resurface_date: null,
  series_id: null,
  parent_id: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  sound: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  completed_at: null,
  etag: null,
};

/** The builder is timezone-sensitive by design (day keys are LOCAL), so the
 *  fixtures below anchor "now" to a local wall-clock moment rather than a UTC
 *  instant — the same way the app's day maths does. */
function localAt(y: number, m: number, d: number, h = 0, min = 0): Date {
  return new Date(y, m - 1, d, h, min, 0, 0);
}

function build(
  patch: {
    events?: TestEvent[];
    tasks?: Task[];
    now?: Date;
    horizonDays?: number;
    limit?: number;
    hiddenContainers?: ReadonlySet<string>;
    meFor?: (listId: string) => TaskUser | null;
    eventColorOf?: (event: TestEvent) => string | null;
    eventGroups?: EventGroup[];
  } = {},
) {
  return buildWidgetSnapshot<TestEvent>({
    eventGroups: patch.eventGroups,
    events: patch.events ?? [],
    tasks: patch.tasks ?? [],
    now: patch.now ?? localAt(2026, 8, 3, 7, 0),
    horizonDays: patch.horizonDays ?? 7,
    limit: patch.limit ?? 20,
    locale: 'de',
    strings: {
      empty: 'Nichts geplant.',
      noTimed: 'Nichts mit Uhrzeit.',
      stale: 'Keine aktuellen Daten.',
      allDay: 'Ganztägig',
      today: 'Heute',
      runningUntil: 'Läuft bis {time}',
      kindEvent: 'Termin',
      kindTask: 'Aufgabe',
      statusOpen: 'Offen',
      statusInProgress: 'In Arbeit',
    },
    hiddenContainers: patch.hiddenContainers,
    meFor: patch.meFor,
    eventColorOf: patch.eventColorOf,
    calendarIdOf: (e) => e.calendar_id,
    titleOf: (e) => e.title,
    allDayOf: (e) => e.all_day,
  });
}

describe('buildWidgetSnapshot — envelope', () => {
  it('stamps the version, the moment and the end of the covered window', () => {
    const now = localAt(2026, 8, 3, 7, 0);
    const snap = build({ now, horizonDays: 7 });
    expect(snap.version).toBe(WIDGET_SNAPSHOT_VERSION);
    // The words the widget cannot translate itself travel with the data.
    expect(snap.strings.empty).toBe('Nichts geplant.');
    expect(snap.generatedAt).toBe(now.toISOString());
    // The horizon is what tells the widget "no more data" apart from "nothing
    // planned" — an empty list alone cannot distinguish those.
    expect(new Date(snap.horizonEnd).getTime() - now.getTime()).toBe(7 * 86_400_000);
  });
});

describe('buildWidgetSnapshot — grouped copies', () => {
  /** The same appointment in two calendars, told to Aperio that they are. */
  const group = (starts: string): EventGroup => ({
    id: 'g1',
    created_at: '2026-08-01T00:00:00Z',
    updated_at: '2026-08-01T00:00:00Z',
    members: [
      {
        calendar_id: 'work',
        event_id: 'ev-work',
        title: 'Wochenplanung',
        starts_at: starts,
        added_at: '2026-08-01T00:00:00Z',
      },
      {
        calendar_id: 'private',
        event_id: 'ev-private',
        title: 'Wochenplanung',
        starts_at: starts,
        added_at: '2026-08-01T00:00:00Z',
      },
    ],
  });

  it('shows a grouped appointment once', () => {
    const start = localAt(2026, 8, 3, 10, 0).toISOString();
    const end = localAt(2026, 8, 3, 11, 0).toISOString();
    const snap = build({
      now: localAt(2026, 8, 3, 7, 0),
      eventGroups: [group(start)],
      events: [
        { ...baseEvent, id: 'ev-work', calendar_id: 'work', start, end },
        { ...baseEvent, id: 'ev-private', calendar_id: 'private', start, end },
      ],
    });
    expect(snap.items.filter((i) => i.kind === 'event')).toHaveLength(1);
  });

  it('keeps a running appointment whose other copy has already ended', () => {
    // The copies disagree about the end — one was booked for half an hour, the
    // other for two. Folding before the has-it-ended filter let the finished
    // copy stand for the group, and the group vanished from the widget while
    // the appointment was still going: the one row the user opens it to see.
    const start = localAt(2026, 8, 3, 9, 0).toISOString();
    const snap = build({
      now: localAt(2026, 8, 3, 10, 15),
      eventGroups: [group(start)],
      events: [
        {
          ...baseEvent,
          id: 'ev-work',
          calendar_id: 'work',
          start,
          end: localAt(2026, 8, 3, 9, 30).toISOString(),
        },
        {
          ...baseEvent,
          id: 'ev-private',
          calendar_id: 'private',
          start,
          end: localAt(2026, 8, 3, 11, 0).toISOString(),
        },
      ],
    });
    const events = snap.items.filter((i) => i.kind === 'event');
    expect(events).toHaveLength(1);
    expect(events[0]?.id).toBe('ev-private');
  });
});

describe('buildWidgetSnapshot — meetings', () => {
  const JOIN = 'https://x.webex.com/j.php?MTID=s1';
  // A weekly Webex meeting: the account's meetings calendar lists every
  // occurrence, and the invitation in the work calendar carries the link too.
  const meetingOn = (day: number): TestEvent => ({
    ...baseEvent,
    id: `vc::s1_202608${String(day).padStart(2, '0')}T080000Z`,
    calendar_id: 'acc::meetings',
    title: 'Jour fixe',
    location: JOIN,
    start: localAt(2026, 8, day, 10, 0).toISOString(),
    end: localAt(2026, 8, day, 11, 0).toISOString(),
  });
  const invitationOn = (day: number): TestEvent => ({
    ...baseEvent,
    id: `inv-${day}`,
    calendar_id: 'work',
    title: 'Jour fixe',
    description: `Beitreten: ${JOIN}`,
    start: localAt(2026, 8, day, 10, 0).toISOString(),
    end: localAt(2026, 8, day, 11, 0).toISOString(),
  });

  it('shows a meeting the day also holds as a calendar entry once, on every day', () => {
    const snapshot = build({
      events: [meetingOn(3), invitationOn(3), meetingOn(4), invitationOn(4)],
      now: localAt(2026, 8, 3, 7, 0),
    });
    expect(snapshot.items.map((i) => i.id)).toEqual(['inv-3', 'inv-4']);
  });

  it('keeps a meeting that has no calendar entry', () => {
    const snapshot = build({ events: [meetingOn(3)], now: localAt(2026, 8, 3, 7, 0) });
    expect(snapshot.items.map((i) => i.id)).toEqual([meetingOn(3).id]);
  });
});

describe('buildWidgetSnapshot — events', () => {
  it('keeps an event that is running right now', () => {
    const now = localAt(2026, 8, 3, 10, 15);
    const ev: TestEvent = {
      ...baseEvent,
      start: localAt(2026, 8, 3, 10, 0).toISOString(),
      end: localAt(2026, 8, 3, 11, 0).toISOString(),
    };
    // The one moment the user actually looks at the widget is while the meeting
    // is on; dropping it at its start time would be exactly wrong.
    expect(build({ events: [ev], now }).items.map((i) => i.id)).toEqual(['e1']);
  });

  it('drops an event that has already ended', () => {
    const now = localAt(2026, 8, 3, 12, 0);
    const ev: TestEvent = {
      ...baseEvent,
      start: localAt(2026, 8, 3, 10, 0).toISOString(),
      end: localAt(2026, 8, 3, 11, 0).toISOString(),
    };
    expect(build({ events: [ev], now }).items).toEqual([]);
  });

  it('keeps an all-day event for the whole of its day and drops it at midnight', () => {
    const allDay: TestEvent = {
      ...baseEvent,
      all_day: true,
      start: localAt(2026, 8, 3).toISOString(),
      // All-day ends are EXCLUSIVE — the next midnight.
      end: localAt(2026, 8, 4).toISOString(),
    };
    expect(build({ events: [allDay], now: localAt(2026, 8, 3, 23, 59) }).items).toHaveLength(1);
    expect(build({ events: [allDay], now: localAt(2026, 8, 4, 0, 1) }).items).toEqual([]);
  });

  it('expands a recurring series into one row per occurrence', () => {
    const daily: TestEvent = {
      ...baseEvent,
      start: localAt(2026, 8, 3, 9, 0).toISOString(),
      end: localAt(2026, 8, 3, 9, 30).toISOString(),
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
    };
    const snap = build({ events: [daily], now: localAt(2026, 8, 3, 7, 0), horizonDays: 3 });
    // A master alone would leave the widget showing one meeting and then
    // nothing for the rest of the week.
    expect(snap.items.length).toBeGreaterThan(1);
    expect(new Set(snap.items.map((i) => i.id)).size).toBe(snap.items.length);
  });

  it('leaves out a hidden calendar', () => {
    const snap = build({
      events: [{ ...baseEvent, start: localAt(2026, 8, 3, 9, 0).toISOString(), end: localAt(2026, 8, 3, 9, 30).toISOString() }],
      now: localAt(2026, 8, 3, 7, 0),
      hiddenContainers: new Set(['cal']),
    });
    expect(snap.items).toEqual([]);
  });

  it('carries the resolved container colour when there is one', () => {
    const snap = build({
      events: [{ ...baseEvent, start: localAt(2026, 8, 3, 9, 0).toISOString(), end: localAt(2026, 8, 3, 9, 30).toISOString() }],
      now: localAt(2026, 8, 3, 7, 0),
      eventColorOf: (e) => (e.calendar_id === 'cal' ? '#3b82f6' : null),
    });
    expect(snap.items[0]?.color).toBe('#3b82f6');
    // Absent rather than null — the widget's decoder treats the field as
    // optional, and a null would cost bytes to say nothing.
    expect(build({ events: [baseEvent], now: localAt(2026, 8, 3, 7, 0) }).items[0]?.color).toBeUndefined();
  });
});

describe('buildWidgetSnapshot — tasks', () => {
  it('places a timed task at its time and an untimed one at the start of its day', () => {
    const timed: Task = {
      ...baseTask,
      id: 'timed',
      scheduled_date: '2026-08-03',
      scheduled_time: '14:30:00',
    };
    const untimed: Task = { ...baseTask, id: 'untimed', scheduled_date: '2026-08-03' };
    const snap = build({ tasks: [timed, untimed], now: localAt(2026, 8, 3, 7, 0) });
    const byId = new Map(snap.items.map((i) => [i.id, i]));
    expect(byId.get('timed')?.at).toBe(localAt(2026, 8, 3, 14, 30).toISOString());
    expect(byId.get('timed')?.untimed).toBe(false);
    expect(byId.get('untimed')?.at).toBe(localAt(2026, 8, 3).toISOString());
    expect(byId.get('untimed')?.untimed).toBe(true);
  });

  it('keeps an untimed task for today even in the evening, but drops a passed time', () => {
    const timed: Task = {
      ...baseTask,
      id: 'timed',
      scheduled_date: '2026-08-03',
      scheduled_time: '09:00:00',
    };
    const untimed: Task = { ...baseTask, id: 'untimed', scheduled_date: '2026-08-03' };
    const snap = build({ tasks: [timed, untimed], now: localAt(2026, 8, 3, 20, 0) });
    // There is no moment at which an undated-but-today task stopped being
    // today's business, so it stands; a task pinned to 09:00 does not.
    expect(snap.items.map((i) => i.id)).toEqual(['untimed']);
  });

  it('leaves out completed, cancelled and hidden-list tasks', () => {
    const done: Task = {
      ...baseTask,
      id: 'done',
      status: 'completed',
      scheduled_date: '2026-08-04',
    };
    const cancelled: Task = {
      ...baseTask,
      id: 'cancelled',
      status: 'cancelled',
      scheduled_date: '2026-08-04',
    };
    const other: Task = {
      ...baseTask,
      id: 'other',
      list_id: 'hidden-list',
      scheduled_date: '2026-08-04',
    };
    const snap = build({
      tasks: [done, cancelled, other],
      now: localAt(2026, 8, 3, 7, 0),
      hiddenContainers: new Set(['hidden-list']),
    });
    expect(snap.items).toEqual([]);
  });

  it('does not reach past the horizon', () => {
    const far: Task = { ...baseTask, id: 'far', scheduled_date: '2026-08-20' };
    const near: Task = { ...baseTask, id: 'near', scheduled_date: '2026-08-05' };
    const snap = build({ tasks: [far, near], now: localAt(2026, 8, 3, 7, 0), horizonDays: 7 });
    expect(snap.items.map((i) => i.id)).toEqual(['near']);
  });
});

describe('buildWidgetSnapshot — ordering and cap', () => {
  it('sorts chronologically, events before tasks at the same instant', () => {
    const ev: TestEvent = {
      ...baseEvent,
      id: 'ev',
      start: localAt(2026, 8, 4, 9, 0).toISOString(),
      end: localAt(2026, 8, 4, 10, 0).toISOString(),
    };
    const sameTime: Task = {
      ...baseTask,
      id: 'task-at-9',
      scheduled_date: '2026-08-04',
      scheduled_time: '09:00:00',
    };
    const earlier: Task = {
      ...baseTask,
      id: 'task-at-8',
      scheduled_date: '2026-08-04',
      scheduled_time: '08:00:00',
    };
    const snap = build({
      events: [ev],
      tasks: [sameTime, earlier],
      now: localAt(2026, 8, 3, 7, 0),
    });
    expect(snap.items.map((i) => i.id)).toEqual(['task-at-8', 'ev', 'task-at-9']);
  });

  it('caps the list at the limit, keeping the soonest', () => {
    const tasks: Task[] = ['2026-08-04', '2026-08-05', '2026-08-06'].map((d, i) => ({
      ...baseTask,
      id: `t${i}`,
      scheduled_date: d,
    }));
    const snap = build({ tasks, now: localAt(2026, 8, 3, 7, 0), limit: 2 });
    expect(snap.items.map((i) => i.id)).toEqual(['t0', 't1']);
  });
});

describe('buildWidgetSnapshot — what the widget may act on', () => {
  it('marks a real task completable and an event not', () => {
    const task: Task = { ...baseTask, id: 'real', scheduled_date: '2026-08-04' };
    const ev: TestEvent = {
      ...baseEvent,
      id: 'ev',
      start: localAt(2026, 8, 4, 9, 0).toISOString(),
      end: localAt(2026, 8, 4, 10, 0).toISOString(),
    };
    const byId = new Map(
      build({ events: [ev], tasks: [task], now: localAt(2026, 8, 3, 7, 0) }).items.map((i) => [
        i.id,
        i,
      ]),
    );
    expect(byId.get('real')?.completable).toBe(true);
    // An event has no completion; the widget must not offer one.
    expect(byId.get('ev')?.completable).toBeUndefined();
  });

  it('does not offer to tick off a recurring projection', () => {
    // A future occurrence is a preview. Completion belongs on the current
    // instance — that is what advances the series — and the app's own lists
    // refuse it here too, so the widget must not present a button the app
    // would not honour.
    const recurring: Task = {
      ...baseTask,
      id: 'series',
      scheduled_date: '2026-08-04',
      recurrence: toBackend({ ...TASK_RECURRENCE_DEFAULT, freq: 'DAILY' }),
    };
    const items = build({ tasks: [recurring], now: localAt(2026, 8, 3, 7, 0) }).items;
    const projections = items.filter((i) => isRecurringProjection(i.id));
    expect(projections.length).toBeGreaterThan(0);
    expect(projections.every((i) => i.completable === undefined)).toBe(true);
  });
});

describe('buildWidgetSnapshot — an ongoing all-day event is not "next"', () => {
  it('sorts a long holiday by its end, not its start', () => {
    // Reported from the device: a 42-day holiday entered as one all-day event
    // sorted ahead of everything for six weeks, and on a three-row lock screen
    // it and its like crowded out every actual appointment.
    const holiday: TestEvent = {
      ...baseEvent,
      id: 'urlaub',
      all_day: true,
      start: localAt(2026, 7, 20).toISOString(),
      end: localAt(2026, 8, 31).toISOString(),
    };
    const meeting: TestEvent = {
      ...baseEvent,
      id: 'meeting',
      start: localAt(2026, 8, 3, 9, 0).toISOString(),
      end: localAt(2026, 8, 3, 10, 0).toISOString(),
    };
    const task: Task = { ...baseTask, id: 'task', scheduled_date: '2026-08-04' };
    const snap = build({
      events: [holiday, meeting],
      tasks: [task],
      now: localAt(2026, 8, 3, 7, 0),
    });
    // The holiday is still there — it is true, and on a roomy widget it is
    // context — but it no longer stands in front of the week.
    expect(snap.items.map((i) => i.id)).toEqual(['meeting', 'task', 'urlaub']);
  });

  it('keeps a single all-day event with its own day', () => {
    const birthday: TestEvent = {
      ...baseEvent,
      id: 'geburtstag',
      all_day: true,
      start: localAt(2026, 8, 3).toISOString(),
      end: localAt(2026, 8, 4).toISOString(),
    };
    const today: TestEvent = {
      ...baseEvent,
      id: 'heute-termin',
      start: localAt(2026, 8, 3, 15, 0).toISOString(),
      end: localAt(2026, 8, 3, 16, 0).toISOString(),
    };
    const tomorrow: TestEvent = {
      ...baseEvent,
      id: 'morgen-termin',
      start: localAt(2026, 8, 4, 9, 0).toISOString(),
      end: localAt(2026, 8, 4, 10, 0).toISOString(),
    };
    const snap = build({
      events: [birthday, today, tomorrow],
      now: localAt(2026, 8, 3, 7, 0),
    });
    // Sorting by end does NOT exile a one-day event: it lands after that day's
    // appointments and before the next day's, which is where it reads right.
    expect(snap.items.map((i) => i.id)).toEqual([
      'heute-termin',
      'geburtstag',
      'morgen-termin',
    ]);
  });

  it('puts an undated task due today after today’s meetings', () => {
    const meeting: TestEvent = {
      ...baseEvent,
      id: 'meeting',
      start: localAt(2026, 8, 3, 15, 0).toISOString(),
      end: localAt(2026, 8, 3, 16, 0).toISOString(),
    };
    const anytime: Task = { ...baseTask, id: 'anytime', scheduled_date: '2026-08-03' };
    const snap = build({ events: [meeting], tasks: [anytime], now: localAt(2026, 8, 3, 7, 0) });
    // A meeting owns an hour; the task owns the day.
    expect(snap.items.map((i) => i.id)).toEqual(['meeting', 'anytime']);
  });
});

describe('buildWidgetSnapshot — a running event does not hide what is inside it', () => {
  /** "Arbeitszeit, 10 to 16", blocked out in one calendar every weekday. */
  const block: TestEvent = {
    ...baseEvent,
    id: 'arbeitszeit',
    calendar_id: 'block-cal',
    title: 'Arbeitszeit',
    start: localAt(2026, 8, 3, 10, 0).toISOString(),
    end: localAt(2026, 8, 3, 16, 0).toISOString(),
  };

  it('puts the innermost running event first', () => {
    // Reported from the device: while the block ran, the single-row widget
    // showed the block and never the meeting actually happening inside it — for
    // six hours a day. By START the block wins from 10:00 on, and keeps winning
    // the longer it runs.
    const meeting: TestEvent = {
      ...baseEvent,
      id: 'meeting',
      start: localAt(2026, 8, 3, 13, 0).toISOString(),
      end: localAt(2026, 8, 3, 14, 0).toISOString(),
    };
    const snap = build({ events: [block, meeting], now: localAt(2026, 8, 3, 13, 30) });
    expect(snap.items.map((i) => i.id)).toEqual(['meeting', 'arbeitszeit']);
  });

  it('hands the block back once the meeting inside it is over', () => {
    const meeting: TestEvent = {
      ...baseEvent,
      id: 'meeting',
      start: localAt(2026, 8, 3, 13, 0).toISOString(),
      end: localAt(2026, 8, 3, 14, 0).toISOString(),
    };
    // 14:01 — the meeting has ended and is gone; the block is still true.
    const snap = build({ events: [block, meeting], now: localAt(2026, 8, 3, 14, 1) });
    expect(snap.items.map((i) => i.id)).toEqual(['arbeitszeit']);
  });

  it('lets a not-yet-started appointment overtake the block that surrounds it', () => {
    const later: TestEvent = {
      ...baseEvent,
      id: 'spaeter',
      start: localAt(2026, 8, 3, 15, 0).toISOString(),
      end: localAt(2026, 8, 3, 15, 30).toISOString(),
    };
    const snap = build({ events: [block, later], now: localAt(2026, 8, 3, 11, 0) });
    // "In vier Stunden: Spätertermin" beats "läuft bis 16 Uhr" — the block is
    // the backdrop, not the appointment.
    expect(snap.items.map((i) => i.id)).toEqual(['spaeter', 'arbeitszeit']);
  });

  it('keeps a running meeting ahead of the one starting as it ends', () => {
    // Back to back: both sort to 14:00, so the instant alone cannot separate
    // them and the tie-break has to. Without it they would come out in
    // alphabetical order.
    const running: TestEvent = {
      ...baseEvent,
      id: 'zuerst',
      title: 'Zuerst',
      start: localAt(2026, 8, 3, 13, 0).toISOString(),
      end: localAt(2026, 8, 3, 14, 0).toISOString(),
    };
    const next: TestEvent = {
      ...baseEvent,
      id: 'danach',
      title: 'Danach',
      start: localAt(2026, 8, 3, 14, 0).toISOString(),
      end: localAt(2026, 8, 3, 15, 0).toISOString(),
    };
    const snap = build({ events: [running, next], now: localAt(2026, 8, 3, 13, 45) });
    expect(snap.items.map((i) => i.id)).toEqual(['zuerst', 'danach']);
  });

  it('generates the occurrence of a SERIES that is running right now', () => {
    // Separate from the block cases above, and a different fault: expansion
    // picks occurrences by their START, so expanding from `now` skips the one
    // already under way. A daily "working hours" rule was therefore invisible
    // all day while TOMORROW's occurrence answered "what is next".
    const daily: TestEvent = {
      ...baseEvent,
      id: 'arbeitszeit',
      title: 'Arbeitszeit',
      start: localAt(2026, 8, 3, 10, 0).toISOString(),
      end: localAt(2026, 8, 3, 15, 30).toISOString(),
      recurrence: { rrule: 'FREQ=DAILY', exceptions: [] },
      tzid: null,
    };
    const snap = build({ events: [daily], now: localAt(2026, 8, 3, 13, 0) });
    const first = snap.items[0];
    expect(first, 'the running occurrence was not generated at all').toBeDefined();
    expect(first?.at).toBe(localAt(2026, 8, 3, 10, 0).toISOString());
    // And tomorrow's is still there, behind it.
    expect(snap.items[1]?.at).toBe(localAt(2026, 8, 4, 10, 0).toISOString());
  });

  it('still shows a running event when nothing else is on', () => {
    const snap = build({ events: [block], now: localAt(2026, 8, 3, 13, 30) });
    expect(snap.items.map((i) => i.id)).toEqual(['arbeitszeit']);
  });
});

describe('buildWidgetSnapshot — task state', () => {
  it('carries open and in-progress so the widget can tell them apart', () => {
    const open: Task = { ...baseTask, id: 'offen', scheduled_date: '2026-08-04' };
    const running: Task = {
      ...baseTask,
      id: 'laeuft',
      status: 'in_progress',
      scheduled_date: '2026-08-04',
    };
    const byId = new Map(
      build({ tasks: [open, running], now: localAt(2026, 8, 3, 7, 0) }).items.map((i) => [
        i.id,
        i,
      ]),
    );
    expect(byId.get('offen')?.status).toBe('open');
    expect(byId.get('laeuft')?.status).toBe('in_progress');
  });

  it('leaves events without a status', () => {
    const ev: TestEvent = {
      ...baseEvent,
      start: localAt(2026, 8, 4, 9, 0).toISOString(),
      end: localAt(2026, 8, 4, 10, 0).toISOString(),
    };
    expect(build({ events: [ev], now: localAt(2026, 8, 3, 7, 0) }).items[0]?.status).toBeUndefined();
  });
});

describe('buildWidgetSnapshot — whose work it is', () => {
  const me: TaskUser = { id: 'me', name: 'Toni', email: null };
  const other: TaskUser = { id: 'other', name: 'Someone else', email: null };

  function withOwner(patch: { tasks: Task[] }) {
    return build({ ...patch, now: localAt(2026, 8, 3, 7, 0), meFor: () => me });
  }

  it('leaves out a task assigned only to someone else', () => {
    // The calendar views have always applied this (DESIGN §9.7). A widget that
    // showed it would answer a different question — "what is on this shared
    // board" instead of "what is next for you".
    const theirs: Task = {
      ...baseTask,
      id: 'theirs',
      scheduled_date: '2026-08-04',
      assignees: [other],
    };
    expect(withOwner({ tasks: [theirs] }).items).toEqual([]);
  });

  it('keeps mine, unassigned, and shared-with-me', () => {
    const mine: Task = {
      ...baseTask,
      id: 'mine',
      scheduled_date: '2026-08-04',
      assignees: [me],
    };
    const nobody: Task = { ...baseTask, id: 'nobody', scheduled_date: '2026-08-04' };
    const shared: Task = {
      ...baseTask,
      id: 'shared',
      scheduled_date: '2026-08-04',
      assignees: [other, me],
    };
    const ids = withOwner({ tasks: [mine, nobody, shared] }).items.map((i) => i.id);
    expect(ids.sort()).toEqual(['mine', 'nobody', 'shared']);
  });

  it('filters nothing when the backend has no identity', () => {
    // A local list resolves "me" to null, and a null identity must not start
    // hiding tasks that nobody was ever assigned to on a backend that cannot
    // assign at all.
    const theirs: Task = {
      ...baseTask,
      id: 'theirs',
      scheduled_date: '2026-08-04',
      assignees: [other],
    };
    const snap = build({
      tasks: [theirs],
      now: localAt(2026, 8, 3, 7, 0),
      meFor: () => null,
    });
    expect(snap.items.map((i) => i.id)).toEqual(['theirs']);
  });
});
