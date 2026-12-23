import { useEffect, useMemo, useRef } from 'react';
import { useTranslation } from 'react-i18next';

import {
  carriedCount,
  DAY_START_TAP_DATA,
  filterDeadlinePinTargets,
  isLeaving,
  LEFT_ALONE,
  planDayStart,
  sameTaskDay,
  silentCarryBatches,
  taskLane,
  writeAll,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { updateTask } from '../api/client';
import type { Task } from '../api/types';
import {
  readFiredDayKey,
  shouldFireToday,
  useCurrentDayKey,
  writeFiredDayKey,
} from '../hooks/useCurrentDayKey';
import { useCurrentUserByList } from '../state/currentUser';
import { useDialogState } from '../state/dialogStateContext';
import { notify } from '../state/notify';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import type { CarryOverDefault } from '../state/TaskCascadeProvider';
import { useToast } from '../state/toastContext';
import { useTasks } from '../state/useTasks';
import { withWaiting } from '../state/waitingWords';
import { isDayStartReviewSnoozed } from './dayStartReview';
import { todayIsoKey } from '../intl/taskDay';
import { pinToToday } from './deadlinePin';
import { silentBatchReads, writeSilentBatch, type SilentBatchReads } from './silentTaskBatch';

/**
 * Day-start gate for the morning's pass: the silent deadline pin first
 * (`pinToToday`), then the unified review (DESIGN.md § 9.5), as on the phone
 * (`useDayStartChecks`).
 *
 * Pin first: the review plans from what the pin wrote, so it never asks about
 * a task the pin has just put on today, and its carry-over never writes a task
 * at the same time as the pin. A task the pin could not write is still due
 * today when the review plans: the carry-over carries it to today, never to
 * the backlog (`cal_core::day_start::plan`), and a list that asks still asks.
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
 * Re-trigger semantics: persistent `firedDayKey`s in localStorage
 * (slots `deadlinePin` and `dayStartReview`) prevent re-firing for a day
 * already processed. The `dayStartTrigger` preference (immediately at
 * midnight, fixed morning hour, or app-start only) further gates
 * *when* on the new day. See `shouldFireToday`.
 *
 * Snooze: the dialog's "Später erinnern" button writes a 4-hour
 * suppress flag. A snooze bail does NOT mark the review fired — the next
 * tick re-runs the gate once the snooze expires. The pin does not snooze.
 *
 * Dialog guard: if any modal is already open (e.g. the user is
 * editing a task), we skip this tick. The poller will try again.
 * This avoids silently rewriting fields under an open editor. The
 * silent batches write one task after the other, so they ask again
 * before each write: a task open in a dialog by then is left alone,
 * and every other one is written onto a fresh read of it
 * (`writeSilentBatch`).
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
  // What the silent batches read before each write (`writeSilentBatch`):
  // every open dialog, not only the top one.
  const openFrames = useMemo(() => frames ?? [dialogMode], [frames, dialogMode]);
  const dialogNow = useRef(openFrames);
  useEffect(() => {
    dialogNow.current = openFrames;
  }, [openFrames]);
  const laneOf = useMemo(
    () => taskLane((listId) => taskListById.get(listId)?.account_id),
    [taskListById],
  );
  // The review the pass could not open: a dialog was open when it ended.
  const reviewWaits = useRef(false);
  // The review came up while the pass ran: a click on the day-start
  // notification opens it (TODO A5). The pass's own opening is then used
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
  // Persistent fire markers — hydrated from localStorage on mount so a
  // mid-day app restart doesn't re-run the silent batches (and
  // re-announce) for a day already processed.
  const firedRef = useRef<string | null>(readFiredDayKey('dayStartReview'));
  const pinFiredRef = useRef<string | null>(readFiredDayKey('deadlinePin'));
  // The pass in flight: the pin, then the review. A render meanwhile (each
  // write that lands reads the tasks again) starts none of its own.
  const passRunning = useRef(false);

  useEffect(() => {
    // Wait for both the task catalog and the preferences round-trip
    // — otherwise a default-`ask` from the pre-hydration state would
    // open the dialog even for users who opted into auto-today /
    // auto-backlog.
    if (loading || hydrating) return;
    // The day the hook names lags the clock by up to a minute (longer after a
    // sleep): the pass waits for it, so it never runs as a day already over.
    if (todayIsoKey() !== todayKey) return;
    const pinDue = shouldFireToday(dayStartTrigger, pinFiredRef.current, todayKey);
    // Snooze respects the user's "Später erinnern" choice. Do NOT
    // mark fired — when the snooze expires, the next tick should
    // run the gate properly.
    // Coupling note: snoozing the review also defers the day's
    // reminders — they're computed in the review below, so a snoozed
    // user gets the reminders when the gate re-runs after the snooze,
    // not a separate nag. Intentional.
    const reviewDue =
      shouldFireToday(dayStartTrigger, firedRef.current, todayKey) &&
      !isDayStartReviewSnoozed();
    if (!pinDue && !reviewDue) return;
    // Don't pile a second day-start dialog (or silent batch) on top
    // of whatever the user already has open. Tick again later when
    // the modal closes.
    if (dialogMode.kind !== 'none') return;
    if (passRunning.current) return;
    // Wait until the connected-user identity is resolved for every list, so the
    // pass never pins, proposes or silently carries over a colleague's task —
    // that belongs to someone else (DESIGN §9.7). The hook populates per list;
    // once ready this effect re-runs via its `currentUserByList` dependency.
    if (!tasks.every((tk) => tk.list_id in currentUserByList)) return;
    const meFor = (listId: string) => currentUserByList[listId] ?? null;

    // The pass runs as one day, the one it began on: its plans, writes and
    // markers, also where its writes run past midnight, as on the phone. The
    // next day's pass follows once it is due.
    const passDay = todayKey;
    const pinTargets = pinDue ? filterDeadlinePinTargets(tasks, meFor, passDay) : [];
    // Even on an empty day we record the fire — the gate's only job
    // is "this day's pass". If new slipped / overdue rows appear
    // later (sync, manual edit), this tick wouldn't have caught
    // them either; the user explicitly re-running the review later
    // is the answer there.
    if (pinDue) {
      pinFiredRef.current = todayKey;
      writeFiredDayKey('deadlinePin', todayKey);
    }
    // A review the user opens while the pass runs (a click on its
    // notification) is the day's: the pass opens none after it.
    if (reviewDue) reviewShown.current = false;
    const reads = silentBatchReads(dialogNow, laneOf);
    passRunning.current = true;
    void (async () => {
      try {
        const pin = await pinToToday(pinTargets, passDay, reads, t, invalidateData);
        if (!reviewDue) {
          if (pin.sentence !== null) {
            announce(await withWaiting(pin.sentence, pin.sent, t, { many: true }));
          }
          return;
        }
        // The review's day is marked once the pin is done, as on the phone: a
        // pass cut short while the pin writes (the window closed) leaves the
        // review to the next start. `passRunning` keeps a second pass out
        // meanwhile.
        firedRef.current = todayKey;
        writeFiredDayKey('dayStartReview', todayKey);
        // The review plans from the tasks as the pin left them: the store
        // catches up only once its refetch lands.
        const planned = withCopies(tasks, pin.written, pin.sent);
        // The whole morning in one question to the core: the overdue tasks, the
        // slipped rows split by each list's carry-over default (tasks in lists
        // set to 'ask' end up in the dialog; 'today' / 'backlog' lists run
        // through the silent batch), what each silent batch writes, the reminder
        // groups, and the count that opens the dialog. A mix of lists with
        // different defaults produces a hybrid — some rows handled silently,
        // others surfaced for explicit review.
        const plan = planDayStart(
          planned,
          {
            reminders: {
              remindUntimedToday,
              remindDeadlineArrived,
              remindDeadlineCountdown,
              deadlineCountdownDays,
            },
            listSettings: effectiveForList,
            meFor,
          },
          passDay,
        );

        // ── Day-start TASK REMINDERS ──────────────────────────────────────
        // Three read-only nudges, each gated by its own toggle, sharing the
        // same 'dayStartReview' fire-marker so they surface once a day with
        // the review. The groups are DE-DUPLICATED (a deadline-pinned task is
        // counted/announced ONCE) by the same core rule the dialog renders
        // from through `buildReminderGroups` — so the spoken count, the OS
        // notification, and the visible rows always agree. The predicates
        // already skip settled tasks, project parents, and other-user tasks.
        const reminderGroups = plan.reminders;

        // The live region is a SINGLE polite channel — the pin's sentence, the
        // reminder lines and each silent batch's sentence would clobber each
        // other, leaving only the last spoken. Coalesce them into ONE
        // utterance, said once the batches are done.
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

        // Each batch in its own pass so a failure on one half (e.g. an
        // offline iCloud account) doesn't block the other. The plan already
        // honoured each row's own list when it collected what the batch
        // writes; a batch runs when it has something to write
        // (`silentCarryBatches`).
        const batches = silentCarryBatches(plan);
        // What an undo leaves on today: a task due today the pin could not
        // write, carried there in its stead.
        const stays =
          batches.length > 0 ? filterDeadlinePinTargets(planned, meFor, passDay) : [];
        const carried: string[] = [];
        const toasts: Array<() => void> = [];
        // What the pass saved: some may wait, which is said once for all of it.
        const saved = pin.sentence === null ? [] : [...pin.sent];
        for (const batch of batches) {
          const done = await runAutoCarryOverBatch({
            ...batch,
            day: passDay,
            reads,
            stays,
            announce,
            t,
            invalidateData,
            showToast,
          });
          if (done !== null) {
            carried.push(done.sentence);
            saved.push(...done.saved);
            toasts.push(done.toast);
          }
        }
        // Each batch's toast, with its Undo, once every batch is done: an undo
        // never writes beside a batch, nor says its own before the pass's.
        for (const toast of toasts) toast();
        // The reminder lines are the review's group summaries, with no stop of
        // their own: closed here as a sentence, or the next one runs on.
        const reminderSentence = reminderParts.length > 0 ? `${reminderParts.join('. ')}.` : '';
        const did = [pin.sentence, reminderSentence, ...carried].filter(Boolean).join(' ');
        const said = await withWaiting(did, saved, t, { many: true });
        // Dialog opens iff there's still something to talk about —
        // an overdue row, a slipped row whose list voted 'ask', or any
        // reminder (the reminders section is informational but still a
        // reason to surface the dialog). Not on top of a dialog that opened
        // meanwhile — a write's wait, a sync prompt —: then once it closes.
        // The review says the pass's sentence with its own first one: said
        // here, the hint it says on opening would cut it off.
        const opens = surfaced > 0 && !reviewShown.current;
        if (opens && dialogKind.current === 'none') {
          openDayStartReview(said === '' ? undefined : said);
        } else {
          if (said !== '') announce(said);
          if (opens) reviewWaits.current = true;
        }
      } finally {
        passRunning.current = false;
      }
    })();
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

/** `tasks` with each written task (`written`) replaced by the copy its write
 *  left (`sent`, in the same order), whose id may be new. */
function withCopies(
  tasks: readonly Task[],
  written: readonly Task[],
  sent: readonly Task[],
): Task[] {
  if (written.length === 0) return [...tasks];
  return tasks.map((task) => {
    const at = written.findIndex((w) => w.id === task.id && w.list_id === task.list_id);
    return at < 0 ? task : sent[at];
  });
}

/**
 * Apply a silent carry-over batch action to the targets the day-start
 * plan collected: every slipped row plus, when coupling is on for THAT
 * row's list, the actionable tasks below it that are mine or nobody's.
 *
 * After a successful batch we surface a visible toast with an Undo
 * button. The Undo handler re-applies each task's original
 * `scheduled_date` (captured before the batch) so the user can
 * back out the silent change; a day the user set since stays, and so
 * does a task due today on today (`stays`). We restore only that one
 * field — not the whole task snapshot — to minimise the blast radius of
 * a concurrent edit that happens during the 10-second toast
 * window.
 *
 * Single-action per call — the caller splits rows by action and
 * runs us twice when the user has mixed today/backlog defaults
 * across lists. The sentence comes back for the pass to say with its own
 * (one announcement: a second would cut the first off), and the toast for
 * the pass to show once every batch is done; `null` when the batch wrote
 * nothing or a write failed.
 */
async function runAutoCarryOverBatch(args: {
  action: Exclude<CarryOverDefault, 'ask'>;
  /** The slipped rows the batch carries: the announcement counts the ones
   *  it wrote. */
  roots: readonly Task[];
  /** What the day-start plan says the batch writes. */
  targets: Task[];
  /** The pass's day: where 'today' carries to. */
  day: string;
  /** What each write reads right before it goes out. */
  reads: SilentBatchReads;
  /** What the undo leaves where the batch put it: tasks due today the pin
   *  could not write, which the batch carried to today in its stead. */
  stays: readonly Task[];
  announce: (message: string) => void;
  t: (key: string, values?: Record<string, unknown>) => string;
  invalidateData: () => void;
  showToast: (input: {
    message: string;
    undo?: { label?: string; action: () => Promise<void> | void };
    durationMs?: number;
  }) => string;
}): Promise<{ sentence: string; saved: Task[]; toast: () => void } | null> {
  const { action, targets } = args;
  if (targets.length === 0) return null;

  const newDate = action === 'today' ? args.day : null;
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
  // Each write that lands has the window read its tasks again.
  const { written, sent, failure } = await writeSilentBatch(
    targets,
    (task) => ({ ...task, scheduled_date: newDate, updated_at: now }),
    args.reads,
    args.invalidateData,
  );
  if (failure !== null) {
    console.warn('day-start review carry-over batch failed', failure);
    return null;
  }
  if (written.length === 0) return null;
  // The count we announce is the number of *root* rows the batch wrote
  // (`carriedCount`) — descendants under coupling are implementation detail
  // and shouldn't pad the human-facing count.
  const roots = carriedCount(args.roots, written);
  const announceKey =
    action === 'today'
      ? 'dialogs.dayStartReview.carryOver.autoToday'
      : 'dialogs.dayStartReview.carryOver.autoBacklog';
  const sentence = args.t(announceKey, { count: roots });

  // Surface a visible Undo handle. The pass's announcement tells
  // assistive tech what happened; the toast provides the matching
  // visual channel + an actionable button. The toast's own
  // `role="status" aria-live="polite"` means SR users hear the toast text
  // too: it shows once every batch is done, with the pass's announcement.
  const toastKey =
    action === 'today'
      ? 'dialogs.dayStartReview.carryOver.autoTodayToast'
      : 'dialogs.dayStartReview.carryOver.autoBacklogToast';
  // Only what the batch wrote is taken back, never a task due today it
  // carried in the pin's stead, and only where the day is still the batch's
  // (or the one before it, should its write not show yet): a day the user
  // set since stays. Each is read again as its write left it: under the id
  // the provider gave it, which Exchange changes on every save.
  const restore = originalSchedules
    .filter(({ task }) => written.includes(task) && !args.stays.includes(task))
    .map((entry) => ({ ...entry, saved: sent[written.indexOf(entry.task)] }));
  const message = args.t(toastKey, { count: roots });
  if (restore.length === 0) {
    return {
      sentence,
      saved: sent,
      toast: () => {
        args.showToast({ message });
      },
    };
  }
  const undo = async () => {
    // Replay the snapshot, one write after the other, onto a fresh read of
    // each task. We restore only the single `scheduled_date` field; anything
    // else the user may have edited in the meantime stays as-is. Every write
    // is tried; a busy provider holds back the rest of its account. One that
    // fails after others landed leaves the undo partly saved, never "nothing
    // was changed" (277), and what landed shows either way.
    const undoNow = new Date().toISOString();
    const undone: Task[] = [];
    const { saved: undoSaved, failure: undoFailure } = await writeAll<(typeof restore)[number], Task>(
      'undo',
      restore,
      async ({ task, saved, previousScheduledDate }) => {
        const now = await args.reads.current(saved);
        if (
          now == null ||
          now.list_id !== task.list_id ||
          isLeaving(now) ||
          !(
            sameTaskDay(now.scheduled_date, newDate) ||
            sameTaskDay(now.scheduled_date, previousScheduledDate)
          )
        ) {
          return LEFT_ALONE;
        }
        const row = await updateTask(
          { ...now, scheduled_date: previousScheduledDate, updated_at: undoNow },
          { before: now, mayWait: true },
        );
        undone.push(task);
        return row;
      },
      { laneOf: ({ task }) => args.reads.laneOf(task), canWait: () => true },
    );
    args.invalidateData();
    if (undoFailure != null) throw undoFailure;
    // What the undo took back, counted as the batch counted (`carriedCount`):
    // a task given another day, moved or gone since was left alone.
    args.announce(
      undone.length > 0
        ? await withWaiting(
            args.t('dialogs.dayStartReview.carryOver.undoAnnounce', {
              count: carriedCount(args.roots, undone),
            }),
            undoSaved,
            args.t,
            { many: true },
          )
        : args.t('dialogs.dayStartReview.carryOver.undoNothing'),
    );
  };
  return {
    sentence,
    saved: sent,
    toast: () => {
      args.showToast({ message, undo: { action: undo } });
    },
  };
}
