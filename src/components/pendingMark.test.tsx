import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { act, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Calendar, Task, TaskList } from '../api/types';
import { anEvent } from '../testing/pendingChanges';

/**
 * A task or event whose change has not arrived says so wherever it is listed: in
 * words at the end of its name, and with a mark for the eye that no screen reader
 * hears.
 */

const h = vi.hoisted(() => ({
  view: {
    anchor: new Date(2026, 10, 4),
    pageTurn: 0,
    weekStartsOn: 1,
    weekNumbers: true,
    setAnchor: () => {},
    goPrev: () => {},
    goNext: () => {},
    jumpToToday: () => {},
  },
  store: {
    calendars: [],
    colorLabels: [],
    sectionColorById: new Map(),
    sectionsByList: {},
    loadSections: () => {},
    needSections: () => {},
    taskLists: [] as unknown[],
    selectedCalendarIds: new Set<string>(),
  },
  tasks: { tasks: [] as unknown[], taskListById: new Map(), loading: false },
  events: { events: [] as unknown[], calendarById: new Map(), loading: false },
  dialogs: { invalidateData: () => {}, dataVersion: 0 },
  hours: { dayViewMode: 'list', dayStartMin: 0, dayEndMin: 1440 },
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: () => Promise.resolve([]) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api/client')>()),
  getDayLog: () => Promise.resolve(null),
}));
vi.mock('../state/viewStateContext', () => ({ useViewState: () => h.view }));
vi.mock('../state/useEvents', () => ({ useEvents: () => h.events }));
vi.mock('../state/useEventGroups', () => ({
  useEventGroups: (events: unknown[]) => ({ groups: [], events }),
}));
vi.mock('../state/useTasks', () => ({ useTasks: () => h.tasks }));
vi.mock('../state/taskCascadeContext', () => ({
  useTaskCascadeEnabled: () => ({
    visualEffortSizing: false,
    ...h.hours,
    priorityScale: 'three',
  }),
}));
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => ({}) }));
vi.mock('../state/useTaskListShowCompleted', () => ({
  useTaskListShowCompleted: () => ({ shouldShow: () => false }),
}));
vi.mock('../state/useTaskStatusToggle', () => ({ useTaskStatusToggle: () => () => {} }));
vi.mock('../state/calendarStoreContext', () => ({ useCalendarStore: () => h.store }));
vi.mock('../state/useChipContextMenu', () => ({ useChipContextMenu: () => ({}) }));
vi.mock('../state/dialogStateContext', () => ({ useDialogState: () => h.dialogs }));
vi.mock('../state/useDayLogSummaries', () => ({
  useDayLogSummaries: () => ({ symbolsFor: () => '', spokenFor: () => '' }),
}));
vi.mock('../state/useDayMarkers', () => ({ useDayMarkers: () => ({ markers: [] }) }));
vi.mock('../state/dayMarkersChanged', () => ({ useDayMarkersChanged: () => {} }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('./DayCheckInButton', () => ({ DayCheckInButton: () => null }));
vi.mock('./BacklogRail', () => ({ BacklogRail: () => null }));
vi.mock('./GroupSuggestionNotice', () => ({ GroupSuggestionNotice: () => null }));
vi.mock('./DayLogDialog', () => ({ DayLogDialog: () => null }));

const LIST = { id: 'L1', name: 'Arbeit' } as unknown as TaskList;
const TASK = {
  id: 't-1',
  list_id: 'L1',
  parent_id: null,
  title: 'Bericht',
  description: null,
  status: 'open',
  priority: 'medium',
  effort: 'medium',
  scheduled_date: '2026-11-04',
  deadline_date: null,
  resurface_date: null,
  section_id: null,
  color_label: null,
  reminders: [],
  assignees: [],
  completed_at: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  pending: 'not_sent',
} as unknown as Task;

const VIEWS = {
  day: async () => (await import('./views/DayView')).DayView,
  week: async () => (await import('./views/WeekView')).WeekView,
  month: async () => (await import('./views/MonthView')).MonthView,
  tasks: async () => (await import('./views/TaskView')).TaskView,
  agenda: async () => (await import('./views/AgendaView')).AgendaView,
};

afterEach(() => {
  document.body.innerHTML = '';
  h.tasks.tasks = [];
  h.events.events = [];
  h.hours = { dayViewMode: 'list', dayStartMin: 0, dayEndMin: 1440 };
});

/** Every row of `title` says in the end that it is not sent, and shows it. */
function expectMarked(title: string) {
  const rows = screen.getAllByLabelText(new RegExp(title));
  expect(rows.length).toBeGreaterThan(0);
  for (const row of rows) {
    expect(row.getAttribute('aria-label')).toMatch(
      new RegExp(`${title}.*, noch nicht gesendet$`),
    );
    expectMark(row);
  }
}

function expectMark(row: Element) {
  const mark = row.querySelector('.pending-glyph');
  expect(mark?.textContent).toBe('⇡');
  expect(mark?.getAttribute('aria-hidden')).toBe('true');
  expect(mark?.getAttribute('title')).toBe('noch nicht gesendet');
}

describe('a task whose change has not arrived', () => {
  it.each(['day', 'week', 'month', 'tasks'] as const)('says so in the %s view', async (view) => {
    h.store.taskLists = [LIST];
    h.tasks.taskListById = new Map([[LIST.id, LIST]]);
    for (const scheduled_time of [null, '09:00:00']) {
      h.tasks.tasks = [{ ...TASK, scheduled_time }];
      const View = await VIEWS[view]();
      const { unmount } = render(<View />);
      await act(async () => {});
      expectMarked('Bericht');
      unmount();
    }
  });

  /** The phone's rows are built the same way and cannot be rendered here. */
  it('says so on every surface that names a task or event or lists the contacts', () => {
    const root = join(__dirname, '../..');
    const files = ['src', 'mobile/src'].flatMap((dir) =>
      readdirSync(join(root, dir), { recursive: true, encoding: 'utf8' })
        .filter((file) => file.endsWith('.tsx') && !file.includes('.test.'))
        .map((file) => join(root, dir, file)),
    );
    const names =
      /prioritySuffix\(|effortSuffix\(|dialogs\.search\.(task|event)Aria|views\.contacts\.searchEmpty|views\.eventCancelledSuffix/;
    const naming = files.filter((file) => names.test(readFileSync(file, 'utf8')));
    expect(naming.length).toBeGreaterThanOrEqual(15);
    const silent = naming.filter((file) => {
      const source = readFileSync(file, 'utf8');
      return !source.includes('pendingSuffix(') || !source.includes('<PendingGlyph ');
    });
    expect(silent).toEqual([]);
  });
});

describe('an event whose change has not arrived', () => {
  const calendar = { id: 'cal-1', name: 'Privat', read_only: false } as Calendar;
  const on4November = (hours: number, day = 4) => new Date(2026, 10, day, hours).toISOString();
  const event = anEvent({ start: on4November(9), end: on4November(10), pending: 'not_sent' });

  it.each(['day', 'week', 'month', 'agenda'] as const)('says so in the %s view', async (view) => {
    h.events.calendarById = new Map([[calendar.id, calendar]]);
    const allDay = { ...event, all_day: true, start: on4November(0), end: on4November(0, 5) };
    for (const shown of [event, allDay]) {
      h.events.events = [shown];
      // The day shows its hours as a grid for the all-day event.
      h.hours.dayViewMode = shown.all_day ? 'grid' : 'list';
      const View = await VIEWS[view]();
      const { container, unmount } = render(<View />);
      await act(async () => {});
      expectMarked('Zahnarzt');
      // What the eye sees of an all-day event in the grids.
      const bars = container.querySelectorAll('[class$="allday-bar"]');
      for (const bar of bars) expectMark(bar);
      expect(bars.length > 0).toBe(shown.all_day && view !== 'agenda');
      unmount();
    }
  });

  it.each(['day', 'week'] as const)('says so outside the visible hours of the %s', async (view) => {
    h.events.calendarById = new Map([[calendar.id, calendar]]);
    h.events.events = [{ ...event, start: on4November(1), end: on4November(2) }];
    h.hours = { dayViewMode: 'grid', dayStartMin: 8 * 60, dayEndMin: 18 * 60 };
    const View = await VIEWS[view]();
    const { container } = render(<View />);
    await act(async () => {});
    const bars = container.querySelectorAll('[class$="__outside-bar"]');
    expect(bars).toHaveLength(1);
    expectMark(bars[0]);
  });
});
