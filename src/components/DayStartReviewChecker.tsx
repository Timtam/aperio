import { useEffect, useMemo, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';

import {
  carriedCount,
  DAY_START_TAP_DATA,
  planDayStart,
  sameTaskDay,
  taskLane,
  writeAll,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import type { Task } from '../api/types';
import {
  readFiredDayKey,
  shouldFireToday,
  useCurrentDayKey,
  writeFiredDayKey,
} from '../hooks/useCurrentDayKey';
import { todayIsoKey } from '../intl/taskDay';
import { useCurrentUserByList } from '../state/currentUser';
import { useDialogState } from '../state/dialogStateContext';
import { notify } from '../state/notify';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import type { CarryOverDefault } from '../state/TaskCascadeProvider';
import { useToast } from '../state/toastContext';
import { useTasks } from '../state/useTasks';
import { isDayStartReviewSnoozed } from './dayStartReview';
import { silentBatchReads, writeSilentBatch, type SilentBatchReads } from './silentTaskBatch';

/**
 * Day-start gate for the unified review (DESIGN.md § 9.5).
 *
 * Replaces the old MissedTasksChecker + CarryOverChecker pair. Both
 * checkers used to fire independently, but the modal-stacking guard
 * (`dialogMode.kind !== 'none'`) meant whichever opened second got
 * deferred to the next minute tick — the user saw deadlines first
 * and only later realised there was also a carry-over list. One
 * gate, one dialog, both sections.
 *
 * Per-list overrides: the cascade-coupling and carry-over-default
 * preferences resolve per task list via
 * `useTaskCascadeEnabled().effectiveForList(listId)`. The silent
 * auto-batch path groups slipped tasks by their list and applies
 * each list's chosen action — Work might "ask", Hobby might
 * "auto-today", and the user gets a dialog for the Work rows while
 * the Hobby rows quietly shift without prompting.
 *
 * Re-trigger semantics: a persistent `firedDayKey` in localStorage
 * (slot `dayStartReview`) prevents re-firing for a day the user
 * already saw. The `dayStartTrigger` preference (immediately at
 * midnight, fixed morning hour, or app-start only) further gates
 * *when* on the new day. See `shouldFireToday`.
 *
 * Snooze: the dialog's "Später erinnern" button writes a 4-hour
 * suppress flag. A snooze bail does NOT mark `firedRef` — the next
 * tick re-runs the gate once the snooze expires.
 *
 * Dialog guard: if any modal is already open (e.g. the user is
 * editing a task), we skip this tick. The poller will try again.
 * This avoids silently rewriting fields under an open editor. The
 * silent batch writes one task after the other, so it asks again
 * before each write: a task open in a dialog by then is left alone,
 * and every other one is written from the store's copy of that
 * moment (`writeSilentBatch`).
 */
export function DayStartReviewChecker() {
  const { tasks, loading, taskListById } = useTasks();
  const currentUserByList = useCurrentUserByList(tasks);
  const {
    mode: dialogMode,
    frames,
    openDayStartReview,
    invalidateData,
  } = useDialogState();
  const announce = useAnnouncer();
  const { t } = useTranslation();
  // What the dialog stack shows now, for the review a silent batch defers:
  // a dialog may have opened while the batch ran.
  const dialogKind = useRef(dialogMode.kind);
  // What the silent batch reads before each write (`writeSilentBatch`):
  // every open dialog, not only the top one.
  const openFrames = useMemo(() => frames ?? [dialogMode], [frames, dialogMode]);
  const dialogNow = useRef(openFrames);
  const tasksNow = useRef(tasks);
  useEffect(() => {
    dialogNow.current = openFrames;
    tasksNow.current = tasks;
  }, [openFrames, tasks]);
  const laneOf = useMemo(
    () => taskLane((listId) => taskListById.get(listId)?.account_id),
    [taskListById],
  );
  // The review a silent batch could not open: a dialog was open when it ended.
  const reviewWaits = useRef(false);
  // The review came up while a silent batch ran: a click on the day-start
  // notification opens it (TODO A5). The batch's own opening is then used
  // up, or closing that review would bring a second one.
  const reviewShown = useRef(false);
  useEffect(() => {
    dialogKind.current = dialogMode.kind;
    if (dialogMode.kind === 'dayStartReview') {
      reviewShown.current = true;
      reviewWaits.current = false;
    }
  }, [dialogMode.kind]);
  useEffect(() => {
    if (!reviewWaits.current || dialogMode.kind !== 'none') return;
    reviewWaits.current = false;
    openDayStartReview();
  }, [dialogMode.kind, openDayStartReview]);
  const {
    effectiveForList,
    dayStartTrigger,
    hydrating,
    remindUntimedToday,
    remindDeadlineArrived,
    remindDeadlineCountdown,
    deadlineCountdownDays,
  } = useTaskCascadeEnabled();
  const { showToast } = useToast();
  const todayKey = useCurrentDayKey();
  // Persistent fire marker — hydrated from localStorage on mount so a
  // mid-day app restart doesn't re-run the silent batch (and
  // re-announce) for a day already processed.
  const firedRef = useRef<string | null>(readFiredDayKey('dayStartReview'));

  useEffect(() => {
    // Wait for both the task catalog and the preferences round-trip
    // — otherwise a default-`ask` from the pre-hydration state would
    // open the dialog even for users who opted into auto-today /
    // auto-backlog.
    if (loading || hydrating) return;
    if (!shouldFireToday(dayStartTrigger, firedRef.current, todayKey)) {
      return;
    }
    // Don't pile a second day-start dialog (or silent batch) on top
    // of whatever the user already has open. Tick again later when
    // the modal closes.
    if (dialogMode.kind !== 'none') return;
    // Snooze respects the user's "Später erinnern" choice. Do NOT
    // mark fired — when the snooze expires, the next tick should
    // run the gate properly.
    // Coupling note: snoozing the review also defers the day's
    // reminders — bailing here skips the announce + OS notification
    // below too, so a snoozed user gets the reminders when the gate
    // re-runs after the snooze, not a separate nag. Intentional.
    if (isDayStartReviewSnoozed()) return;
    // Wait until the connected-user identity is resolved for every list, so the
    // review never proposes (or silently carries over) a colleague's task — that
    // belongs to someone else (DESIGN §9.7). The hook populates per list; once
    // ready this effect re-runs via its `currentUserByList` dependency.
    if (!tasks.every((tk) => tk.list_id in currentUserByList)) return;
    const meFor = (listId: string) => currentUserByList[listId] ?? null;

    // The whole morning in one question to the core: the overdue tasks, the
    // slipped rows split by each list's carry-over default (tasks in lists
    // set to 'ask' end up in the dialog; 'today' / 'backlog' lists run
    // through the silent batch), what each silent batch writes, the reminder
    // groups, and the count that opens the dialog. A mix of lists with
    // different defaults produces a hybrid — some rows handled silently,
    // others surfaced for explicit review.
    const plan = planDayStart(tasks, {
      reminders: {
        remindUntimedToday,
        remindDeadlineArrived,
        remindDeadlineCountdown,
        deadlineCountdownDays,
      },
      listSettings: effectiveForList,
      meFor,
    });
    const { todayRows, backlogRows } = plan;
    // Even on an empty day we record the fire — the gate's only job
    // is "review for this day". If new slipped / overdue rows appear
    // later (sync, manual edit), this tick wouldn't have caught
    // them either; the user explicitly re-running the review later
    // is the answer there.
    firedRef.current = todayKey;
    writeFiredDayKey('dayStartReview', todayKey);

    // ── Day-start TASK REMINDERS ──────────────────────────────────────
    // Three read-only nudges, each gated by its own toggle, sharing the
    // same 'dayStartReview' fire-marker so they surface once a day with
    // the review. The groups are DE-DUPLICATED (a deadline-pinned task is
    // counted/announced ONCE) by the same core rule the dialog renders
    // from through `buildReminderGroups` — so the spoken count, the OS
    // notification, and the visible rows always agree. The predicates
    // already skip settled tasks, project parents, and other-user tasks.
    const reminderGroups = plan.reminders;

    // The live region is a SINGLE polite channel — three sequential
    // announce() calls would clobber each other, leaving only the last
    // spoken. Coalesce every non-empty group summary into ONE utterance.
    const reminderParts: string[] = [];
    if (reminderGroups.untimed.length > 0) {
      reminderParts.push(
        t('dialogs.dayStartReview.reminders.untimedToday', {
          count: reminderGroups.untimed.length,
        }),
      );
    }
    if (reminderGroups.dueToday.length > 0) {
      reminderParts.push(
        t('dialogs.dayStartReview.reminders.deadlineArrived', {
          count: reminderGroups.dueToday.length,
        }),
      );
    }
    if (reminderGroups.countdown.length > 0) {
      // Summary only — the per-task remaining days (1..window) differ, so the
      // spoken roll-up stays generic ("N tasks with an upcoming deadline").
      reminderParts.push(
        t('dialogs.dayStartReview.reminders.countdown', {
          count: reminderGroups.countdown.length,
        }),
      );
    }
    if (reminderParts.length > 0) {
      announce(reminderParts.join('. '), 'polite');
    }
    // Everything the dialog will surface: the overdue section, the slipped
    // rows whose list votes 'ask', and the reminder groups. The notification
    // used to count only the reminder half, so "1 task needs your attention"
    // fired on a morning where three overdue tasks also awaited a decision.
    const surfaced = plan.surfaced;
    if (surfaced > 0) {
      // One combined OS notification for the "you're not looking at
      // Aperio" reach. The live announcement above already carries the
      // per-group detail for assistive tech; this is the secondary
      // channel and is suppressed silently if permission isn't granted.
      void notify(
        t('dialogs.dayStartReview.reminders.notificationTitle'),
        t('dialogs.dayStartReview.reminders.notificationBody', {
          count: surfaced,
        }),
        'day-start reminders notification',
        // A click brings the review up again (TODO A5).
        DAY_START_TAP_DATA,
      );
    }

    const hasSilentWork = todayRows.length > 0 || backlogRows.length > 0;
    if (hasSilentWork) {
      reviewShown.current = false;
      const reads = silentBatchReads(tasksNow, dialogNow, laneOf);
      void (async () => {
        // Run each batch in its own pass so a failure on one half
        // (e.g. an offline iCloud account) doesn't block the other.
        // The plan already honoured each row's own list when it
        // collected what the batch writes.
        if (todayRows.length > 0) {
          await runAutoCarryOverBatch({
            action: 'today',
            roots: todayRows,
            targets: plan.todayTargets,
            reads,
            announce,
            t,
            invalidateData,
            showToast,
          });
        }
        if (backlogRows.length > 0) {
          await runAutoCarryOverBatch({
            action: 'backlog',
            roots: backlogRows,
            targets: plan.backlogTargets,
            reads,
            announce,
            t,
            invalidateData,
            showToast,
          });
        }
        // Dialog opens iff there's still something to talk about —
        // an overdue row, a slipped row whose list voted 'ask', or any
        // reminder (the reminders section is informational but still a
        // reason to surface the dialog). Not on top of a dialog that opened
        // meanwhile — a write's wait, a sync prompt —: then once it closes.
        if (surfaced > 0 && !reviewShown.current) {
          if (dialogKind.current === 'none') openDayStartReview();
          else reviewWaits.current = true;
        }
      })();
      return;
    }

    // No silent work: pure ask-mode. Open the dialog if there's anything
    // in either section OR any reminder to show, otherwise stay quiet.
    if (surfaced === 0) return;
    openDayStartReview();
  }, [
    loading,
    hydrating,
    tasks,
    currentUserByList,
    effectiveForList,
    dayStartTrigger,
    remindUntimedToday,
    remindDeadlineArrived,
    remindDeadlineCountdown,
    deadlineCountdownDays,
    todayKey,
    dialogMode.kind,
    laneOf,
    openDayStartReview,
    invalidateData,
    announce,
    showToast,
    t,
  ]);

  return null;
}

/**
 * Apply a silent carry-over batch action to the targets the day-start
 * plan collected: every slipped row plus, when coupling is on for THAT
 * row's list, the actionable tasks below it that are mine or nobody's.
 *
 * After a successful batch we surface a visible toast with an Undo
 * button. The Undo handler re-applies each task's original
 * `scheduled_date` (captured before the batch) so the user can
 * back out the silent change; a day the user set since stays. We restore only that one field —
 * not the whole task snapshot — to minimise the blast radius of
 * a concurrent edit that happens during the 10-second toast
 * window.
 *
 * Single-action per call — the caller splits rows by action and
 * runs us twice when the user has mixed today/backlog defaults
 * across lists.
 */
async function runAutoCarryOverBatch(args: {
  action: Exclude<CarryOverDefault, 'ask'>;
  /** The slipped rows the batch carries: the announcement counts the ones
   *  it wrote. */
  roots: readonly Task[];
  /** What the day-start plan says the batch writes. */
  targets: Task[];
  /** What each write reads right before it goes out. */
  reads: SilentBatchReads;
  announce: (message: string) => void;
  t: (key: string, values?: Record<string, unknown>) => string;
  invalidateData: () => void;
  showToast: (input: {
    message: string;
    undo?: { label?: string; action: () => Promise<void> | void };
    durationMs?: number;
  }) => string;
}): Promise<void> {
  const { action, targets } = args;
  if (targets.length === 0) return;

  const newDate = action === 'today' ? todayIsoKey() : null;
  const now = new Date().toISOString();
  // Snapshot the prior scheduled_date for every target BEFORE we
  // mutate. The undo handler replays this map, so the toast keeps a
  // closure over it for its 10-second lifetime even if `targets`
  // (the live `tasks` reference) has moved on by the time the user
  // clicks.
  const originalSchedules: Array<{
    task: Task;
    previousScheduledDate: string | null;
  }> = targets.map((task) => ({
    task,
    previousScheduledDate: task.scheduled_date ?? null,
  }));
  // One after the other, as the phone does: side by side, a long batch sets
  // off the provider's throttling by itself. A failure lets the other tasks
  // go; a busy provider holds back the rest of its account.
  const { written, failure } = await writeSilentBatch(
    targets,
    (task) => ({ ...task, scheduled_date: newDate, updated_at: now }),
    args.reads,
  );
  if (failure !== null) {
    console.warn('day-start review carry-over batch failed', failure);
    if (written.length > 0) args.invalidateData();
    return;
  }
  if (written.length === 0) return;
  // The count we announce is the number of *root* rows the batch wrote
  // (`carriedCount`) — descendants under coupling are implementation detail
  // and shouldn't pad the human-facing count.
  const roots = carriedCount(args.roots, written);
  const announceKey =
    action === 'today'
      ? 'dialogs.dayStartReview.carryOver.autoToday'
      : 'dialogs.dayStartReview.carryOver.autoBacklog';
  args.announce(args.t(announceKey, { count: roots }));
  args.invalidateData();

  // Surface a visible Undo handle. The screen-reader-only announce
  // call above already told assistive tech what happened; the
  // toast provides the matching visual channel + an actionable
  // button. The toast's own `role="status" aria-live="polite"`
  // means SR users hear the toast text too, but the announcer's
  // shorter message is what hits first.
  const toastKey =
    action === 'today'
      ? 'dialogs.dayStartReview.carryOver.autoTodayToast'
      : 'dialogs.dayStartReview.carryOver.autoBacklogToast';
  // Only what the batch wrote is taken back, and only where the day is
  // still the batch's (or the store has not caught up yet): a day the user
  // set since stays.
  const restore = originalSchedules.filter(({ task }) => written.includes(task));
  args.showToast({
    message: args.t(toastKey, { count: roots }),
    undo: {
      action: async () => {
        // Replay the snapshot, one write after the other, onto the
        // store's copy of each task. We restore only the single
        // `scheduled_date` field; anything else the user may have
        // edited in the meantime stays as-is. Every write is tried; a
        // busy provider holds back the rest of its account. One that
        // fails after others landed leaves the undo partly saved,
        // never "nothing was changed" (277), and what landed shows
        // either way.
        const undoNow = new Date().toISOString();
        const { failure: undoFailure } = await writeAll(
          'undo',
          restore,
          ({ task, previousScheduledDate }) => {
            const now = args.reads.current(task);
            if (
              now == null ||
              !(
                sameTaskDay(now.scheduled_date, newDate) ||
                sameTaskDay(now.scheduled_date, previousScheduledDate)
              )
            ) {
              return Promise.resolve();
            }
            return invoke<Task>('update_task', {
              task: { ...now, scheduled_date: previousScheduledDate, updated_at: undoNow },
            });
          },
          { laneOf: ({ task }) => args.reads.laneOf(task) },
        );
        args.invalidateData();
        if (undoFailure != null) throw undoFailure;
        args.announce(
          args.t('dialogs.dayStartReview.carryOver.undoAnnounce', {
            count: roots,
          }),
        );
      },
    },
  });
}
