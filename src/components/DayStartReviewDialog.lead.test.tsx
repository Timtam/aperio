import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { Task } from '../api/types';
import i18n from '../i18n';

// Imported up front, not inside a test: loading the whole host inside a
// test's time limit can time out on a busy machine.
import { DialogHost } from './DialogHost';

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

/** The rows the review reads, and the data version whose read they are:
 *  below `version`, they predate the last write. */
const TASKS = { rows: [] as Task[], fetched: 0, version: 0 };
const LISTS = new Map([
  ['L1', { id: 'L1', name: 'Haushalt', account_id: 'a', task_capabilities: {} }],
]);
vi.mock('../state/useTasks', () => ({
  useTasks: () => ({
    tasks: TASKS.rows,
    taskListById: LISTS,
    loading: false,
    fetchedVersion: TASKS.fetched,
  }),
}));
const { host } = vi.hoisted(() => ({
  host: { mode: { kind: 'none' } as Record<string, unknown> },
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    invalidateData: () => {},
    openTaskDialog: () => {},
    dataVersion: TASKS.version,
    mode: host.mode,
    close: () => {},
    chooseEventEditScope: () => {},
    openSendInvitation: () => {},
  }),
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
  TASKS.fetched = 0;
  TASKS.version = 0;
  host.mode = { kind: 'none' };
});

const LEAD = 'Zwei Aufgaben auf heute gelegt.';

async function open(rows: Task[], lead?: string, onClose: () => void = () => {}) {
  TASKS.rows = rows;
  const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
  return render(<DayStartReviewDialog isOpen onClose={onClose} lead={lead} />);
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

  it('waits for a read taken since the opening, then comes with its hint', async () => {
    // The pass's last write bumped the data version to 5; the shared cache
    // still holds the read before it, where a carried row was still behind.
    TASKS.version = 5;
    TASKS.fetched = 4;
    const view = await open([row('t1', day(0)), row('t2', day(-1))], LEAD);
    expect(announce).not.toHaveBeenCalled();
    // The read since the opening lands: the row was carried, reminders only.
    TASKS.rows = [row('t1', day(0))];
    TASKS.fetched = 5;
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    view.rerender(<DayStartReviewDialog isOpen onClose={() => {}} lead={LEAD} />);
    expect(announce.mock.calls).toEqual([
      [`${LEAD} ${i18n.t('dialogs.dayStartReview.hintRemindersOnly')}`],
    ]);
  });

  it('waits for that read also where it brings the same rows', async () => {
    TASKS.version = 5;
    TASKS.fetched = 4;
    const view = await open([row('t1', day(0))], LEAD);
    expect(announce).not.toHaveBeenCalled();
    TASKS.fetched = 5;
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    view.rerender(<DayStartReviewDialog isOpen onClose={() => {}} lead={LEAD} />);
    expect(announce.mock.calls).toEqual([
      [`${LEAD} ${i18n.t('dialogs.dayStartReview.hintRemindersOnly')}`],
    ]);
  });

  it('does not close on a read from before the opening, and closes once it lands', async () => {
    TASKS.version = 5;
    TASKS.fetched = 4;
    const onClose = vi.fn();
    const view = await open([], LEAD, onClose);
    expect(onClose).not.toHaveBeenCalled();
    expect(announce).not.toHaveBeenCalled();
    TASKS.fetched = 5;
    const { DayStartReviewDialog } = await import('./DayStartReviewDialog');
    view.rerender(<DayStartReviewDialog isOpen onClose={onClose} lead={LEAD} />);
    expect(onClose).toHaveBeenCalled();
    expect(announce.mock.calls).toEqual([[LEAD]]);
  });

  it('comes with "all handled" where the last rows are handled before that read', async () => {
    TASKS.version = 5;
    TASKS.fetched = 4;
    const onClose = vi.fn();
    await open([row('t2', day(-1))], LEAD, onClose);
    expect(announce).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: 'Heute' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    // The pass's sentence, the row's own, then the closing one, as one.
    const moved = i18n.t('dialogs.dayStartReview.carryOver.announceToday', { title: 't2' });
    expect(announce.mock.calls.at(-1)).toEqual([
      `${LEAD} ${moved} ${i18n.t('dialogs.dayStartReview.allHandled')}`,
    ]);
    expect(announce.mock.calls.flat().filter((said) => said.includes(LEAD))).toHaveLength(1);
  });

  it('comes with "remind me later" where the review is put off before that read', async () => {
    TASKS.version = 5;
    TASKS.fetched = 4;
    const onClose = vi.fn();
    await open([row('t2', day(-1))], LEAD, onClose);
    expect(announce).not.toHaveBeenCalled();
    fireEvent.click(
      await screen.findByRole('button', { name: i18n.t('dialogs.dayStartReview.snooze') }),
    );
    expect(onClose).toHaveBeenCalled();
    expect(announce.mock.calls).toEqual([
      [`${LEAD} ${i18n.t('dialogs.dayStartReview.snoozed')}`],
    ]);
  });

  it('comes with the close where reminders are put away before that read', async () => {
    TASKS.version = 5;
    TASKS.fetched = 4;
    const onClose = vi.fn();
    await open([row('t1', day(0))], LEAD, onClose);
    expect(announce).not.toHaveBeenCalled();
    fireEvent.click(
      await screen.findByRole('button', { name: i18n.t('dialogs.dayStartReview.acknowledge') }),
    );
    expect(onClose).toHaveBeenCalled();
    expect(announce.mock.calls).toEqual([[LEAD]]);
  });

  it('comes with Escape where reminders are put away before that read', async () => {
    TASKS.version = 5;
    TASKS.fetched = 4;
    const onClose = vi.fn();
    await open([row('t1', day(0))], LEAD, onClose);
    const ok = await screen.findByRole('button', {
      name: i18n.t('dialogs.dayStartReview.acknowledge'),
    });
    fireEvent.keyDown(ok, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
    expect(announce.mock.calls).toEqual([[LEAD]]);
  });

  it('is said once, also where the review comes back from a dialog opened over it', async () => {
    TASKS.rows = [row('t1', day(0))];
    const frame = { kind: 'dayStartReview', lead: LEAD };
    host.mode = frame;
    const view = render(<DialogHost />);
    // A task opened from a reminder row unmounts the review …
    host.mode = { kind: 'none' };
    view.rerender(<DialogHost />);
    // … and closing it brings the same frame back.
    host.mode = frame;
    view.rerender(<DialogHost />);
    const hint = i18n.t('dialogs.dayStartReview.hintRemindersOnly');
    expect(announce.mock.calls).toEqual([[`${LEAD} ${hint}`], [hint]]);
  });

  it('is not there where nobody handed one over', async () => {
    await open([row('t1', day(0))]);
    expect(announce.mock.calls).toEqual([
      [i18n.t('dialogs.dayStartReview.hintRemindersOnly')],
    ]);
  });
});
