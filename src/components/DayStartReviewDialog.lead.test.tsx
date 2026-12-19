import { afterEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';

import type { Task } from '../api/types';
import i18n from '../i18n';

/**
 * The morning's pass hands the review what it did (pinned, reminded,
 * carried): the review says it with its own first announcement. Said before
 * the review, its hint on opening would cut it off — the live region keeps
 * the last of two in a frame.
 */

const { announce } = vi.hoisted(() => ({ announce: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

/** A day on the device's calendar, `offset` days from today. */
function day(offset: number): string {
  const at = new Date();
  at.setDate(at.getDate() + offset);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}

const row = (id: string, scheduled: string) =>
  ({
    id,
    list_id: 'L1',
    title: id,
    description: null,
    status: 'open',
    priority: 'medium',
    effort: 'medium',
    scheduled_date: scheduled,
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
    sound: null,
    assignees: [],
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    completed_at: null,
    etag: null,
  }) as unknown as Task;

const TASKS = { rows: [] as Task[] };
const LISTS = new Map([
  ['L1', { id: 'L1', name: 'Haushalt', account_id: 'a', task_capabilities: {} }],
]);
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({ tasks: TASKS.rows, taskListById: LISTS, loading: false }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {}, openTaskDialog: () => {} }),
}));
const CASCADE = {
  effectiveForList: () => ({ cascade: false, autoDate: false }),
  priorityScale: 'three',
  // A task planned for today with no time is a reminder.
  remindUntimedToday: true,
  remindDeadlineArrived: false,
  remindDeadlineCountdown: false,
  deadlineCountdownDays: 3,
};
vi.mock('../state/taskCascadeContext', () => ({ useTaskCascadeEnabled: () => CASCADE }));
vi.mock('../state/useTaskStatusToggle', () => ({
  useTaskStatusActions: () => ({ set: async () => true }),
}));
const NOBODY = {};
vi.mock('../state/currentUser', () => ({ useCurrentUserByList: () => NOBODY }));

afterEach(() => {
  document.body.innerHTML = '';
  announce.mockClear();
});

const LEAD = 'Zwei Aufgaben auf heute gelegt.';

async function open(rows: Task[], lead?: string, onClose: () => void = () => {}) {
  TASKS.rows = rows;
  const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
  render(<DayStartReviewDialog isOpen onClose={onClose} lead={lead} />);
}

describe("DayStartReviewDialog → the pass's sentence", () => {
  it('comes first, with the hint of a review of reminders only, as one', async () => {
    await open([row('t1', day(0))], LEAD);
    expect(announce.mock.calls).toEqual([
      [`${LEAD} ${i18n.t('dialogs.dayStartReview.hintRemindersOnly')}`],
    ]);
  });

  it('comes alone where the review opens with rows to decide', async () => {
    await open([row('t1', day(-1))], LEAD);
    expect(announce.mock.calls).toEqual([[LEAD]]);
  });

  it('comes where the review closes at once with nothing to show', async () => {
    const onClose = vi.fn();
    await open([], LEAD, onClose);
    expect(onClose).toHaveBeenCalled();
    expect(announce.mock.calls).toEqual([[LEAD]]);
  });

  it('is not there where nobody handed one over', async () => {
    await open([row('t1', day(0))]);
    expect(announce.mock.calls).toEqual([
      [i18n.t('dialogs.dayStartReview.hintRemindersOnly')],
    ]);
  });
});
