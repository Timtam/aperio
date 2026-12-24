import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  actionableDescendants,
  actionableDescendantsOf,
  buildReminderGroups,
  daysUntilDeadline,
  FAILED_WRITE_WATCH_MS,
  filterCarriedOver,
  filterOverdue,
  movedToToday,
  occurrenceMoveTarget,
  pendingSuffix,
  priorityI18nKey,
  priorityMarker,
  taskLane,
  writeAfterLanded,
  writeAll,
  writeErrorMessage,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { deleteTask as apiDeleteTask, updateTask } from '../api/client';
import type { Task } from '../api/types';
import { todayIsoKey } from '../intl/taskDay';
import { useCurrentUserByList } from '../state/currentUser';
import { useDialogState } from '../state/dialogStateContext';
import { useTaskCascadeEnabled } from '../state/taskCascadeContext';
import { useTaskStatusActions } from '../state/useTaskStatusToggle';
import { useTasks } from '../state/useTasks';
import { deletedOrWaiting, withWaiting } from '../state/waitingWords';
import { snoozeDayStartReview } from './dayStartReview';
import { Modal } from './Modal';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { PendingGlyph } from './PendingGlyph';

/**
 * Day-start review dialog (DESIGN.md § 9.5).
 *
 * The single home for the "what changed overnight" prompt. Two
 * sections:
 *
 *   1. **Verpasste Deadlines** — tasks whose `deadline_date` lapsed
 *      before today. Per-row actions: Erledigt, Zurück in Backlog.
 *      The deadline was the binding commitment so "today / tomorrow"
 *      buttons would side-step the actual decision (was it done? was
 *      it dropped?) and silently rewrite a missed promise into a
 *      planning hint.
 *   2. **Liegengebliebene Aufgaben** — tasks whose `scheduled_date`
 *      lapsed before today but no deadline crossed. Per-row actions:
 *      Heute, Morgen, Backlog, Erledigt. Bulk: "Alle auf heute" /
 *      "Alle in Backlog".
 *
 * A task that satisfies both filters (deadline AND scheduled_date
 * before today) appears only in the deadline section — the deadline
 * is the bigger lever, and Back-to-Backlog there covers the same
 * outcome the carry-over Backlog button would. {@link filterCarriedOver}
 * does the dedup.
 *
 * Cascade-coupling (Settings → Tasks): when on, subtasks whose
 * ancestor is also slipped are hidden, and date-change actions on a
 * parent row drag the actionable children along. Erledigt routes
 * through the shared status action so it picks up the same cascade
 * rule used everywhere else.
 *
 * Snooze: closing the dialog (X / Esc / "Später erinnern" button)
 * snoozes the whole gate for four hours. The two-dialog era kept
 * separate snooze flags; with a single combined surface that
 * distinction doesn't map to anything the user can choose.
 *
 * Auto-close: once the user has resolved every visible row, the
 * dialog closes itself (and snoozes) — no point keeping an empty
 * modal up. The empty-on-open case is handled defensively too.
 */
export interface DayStartReviewDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** What the morning's pass did before it opened the review (pinned,
   *  reminded, carried): said with the review's own first announcement, as
   *  one. Said before the dialog, the hint the dialog says on opening would
   *  cut it off: the live region keeps the last of two in a frame. */
  lead?: string;
  /** The lead was said. The review unmounts under a dialog opened over it and
   *  mounts again when that one closes: the host then passes no lead. */
  onLeadSaid?: () => void;
}

export function DayStartReviewDialog({
  isOpen,
  onClose,
  lead,
  onLeadSaid,
}: DayStartReviewDialogProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  // The pass's sentence, said once per opening (`takeLead`). Read through a
  // ref: the host passes none once it was said, and that must not run the
  // effects that say things again.
  const leadOf = useRef({ lead, onLeadSaid });
  useEffect(() => {
    leadOf.current = { lead, onLeadSaid };
  }, [lead, onLeadSaid]);
  const leadSaid = useRef(false);
  useEffect(() => {
    if (!isOpen) leadSaid.current = false;
  }, [isOpen]);
  const takeLead = useCallback((): string | null => {
    const { lead: sentence, onLeadSaid: said } = leadOf.current;
    if (leadSaid.current || sentence == null || sentence === '') return null;
    leadSaid.current = true;
    said?.();
    return sentence;
  }, []);
  const {
    tasks,
    taskListById,
    loading: tasksLoading,
    fetchedVersion,
  } = useTasks();
  // A busy provider holds back the rest of its account's writes in a bulk
  // action, never another account's (`writeAll`).
  const laneOf = useMemo(
    () => taskLane((listId) => taskListById.get(listId)?.account_id),
    [taskListById],
  );
  const { invalidateData, openTaskDialog, dataVersion } = useDialogState();
  // The data version the review opened at. The rows it mounts with come from
  // the shared cache and may predate the pass's last write (its re-read is
  // still on the way): the opening is judged and said on a read taken since,
  // never on those. As the phone's review does.
  const [opened, setOpened] = useState({ isOpen, at: dataVersion });
  if (opened.isOpen !== isOpen) setOpened({ isOpen, at: dataVersion });
  const readSinceOpening = isOpen && !tasksLoading && fetchedVersion >= opened.at;
  // Per-list cascade resolution: each row obeys its OWN list's
  // status-coupling preference. The filter below treats a slipped
  // subtask as hidden iff its own list has cascade on AND it has a
  // slipped ancestor in that same list; the per-row action
  // handlers walk descendants the same way.
  const {
    effectiveForList,
    priorityScale,
    remindUntimedToday,
    remindDeadlineArrived,
    remindDeadlineCountdown,
    deadlineCountdownDays,
  } = useTaskCascadeEnabled();
  const cascadeEnabledFor = useCallback(
    (listId: string) => effectiveForList(listId).cascade,
    [effectiveForList],
  );
  const { set: setTaskStatus } = useTaskStatusActions();

  // Only my own / unassigned tasks are offered; a task owned by a concrete other
  // user is someone else's to handle (DESIGN §9.7). `meFor` resolves the
  // connected user per list from the session cache (null = no identity ⇒ keep).
  const currentUserByList = useCurrentUserByList(tasks);
  const meFor = useCallback(
    (listId: string) => currentUserByList[listId] ?? null,
    [currentUserByList],
  );

  // The dialog auto-opens (no click trigger) and its task rows only render once
  // its own useTasks re-fetch settles — so the Modal's "focus the first
  // focusable" would find nothing yet and strand the screen reader. Focus this
  // always-present intro instead: it lands inside the role="application" body
  // (focus mode) and reads the dialog title + instructions first.
  const introRef = useRef<HTMLParagraphElement>(null);

  const overdue = useMemo(() => filterOverdue(tasks, meFor), [tasks, meFor]);
  const slipped = useMemo(
    () => filterCarriedOver(tasks, { cascadeEnabledFor, meFor }),
    [tasks, cascadeEnabledFor, meFor],
  );

  // Read-only reminder groups, gated by the same Settings toggles the
  // checker uses. Informational: the rows open the task editor but
  // never mutate state from the dialog, so they're outside the
  // resolved/snooze bookkeeping below. The SHARED `buildReminderGroups`
  // de-duplicates by task id (a deadline-pinned task surfaces in exactly
  // one group), so the rows here match the checker's spoken count and OS
  // notification exactly — no task appears in two sections.
  const groups = useMemo(
    () =>
      buildReminderGroups(
        tasks,
        {
          remindUntimedToday,
          remindDeadlineArrived,
          remindDeadlineCountdown,
          deadlineCountdownDays,
        },
        meFor,
      ),
    [
      tasks,
      remindUntimedToday,
      remindDeadlineArrived,
      remindDeadlineCountdown,
      deadlineCountdownDays,
      meFor,
    ],
  );
  const hasReminders =
    groups.untimed.length + groups.dueToday.length + groups.countdown.length >
    0;

  // Render-ready reminder groups: the summary line (count-aware) + a
  // per-row "why" suffix for each task's button label, paired with the
  // matching task set. Empty groups are filtered out at render time. The
  // countdown "why" is PER TASK — the set spans the whole 1..window range,
  // so each task announces its OWN remaining days — hence `why` is a function.
  const reminderGroups = useMemo(
    () => [
      {
        key: 'untimed',
        tasks: groups.untimed,
        summary: t('dialogs.dayStartReview.reminders.untimedToday', {
          count: groups.untimed.length,
        }),
        why: () => t('dialogs.dayStartReview.reminders.whyUntimed'),
      },
      {
        key: 'dueToday',
        tasks: groups.dueToday,
        summary: t('dialogs.dayStartReview.reminders.deadlineArrived', {
          count: groups.dueToday.length,
        }),
        why: () => t('dialogs.dayStartReview.reminders.whyDeadlineToday'),
      },
      {
        key: 'countdown',
        tasks: groups.countdown,
        summary: t('dialogs.dayStartReview.reminders.countdown', {
          count: groups.countdown.length,
        }),
        why: (task: Task) =>
          t('dialogs.dayStartReview.reminders.whyCountdown', {
            lead: t('dialogs.dayStartReview.reminders.inDays', {
              count: daysUntilDeadline(task) ?? deadlineCountdownDays,
            }),
          }),
      },
    ],
    [groups, deadlineCountdownDays, t],
  );

  const [busy, setBusy] = useState(false);
  // Whether a row action ran in this opening: a failed one resolves no row,
  // but its re-read may still take the row away (part of it landed), and
  // focus must not fall out of the dialog then.
  const acted = useRef(false);
  useEffect(() => {
    if (busy) acted.current = true;
  }, [busy]);
  useEffect(() => {
    if (!isOpen) acted.current = false;
  }, [isOpen]);

  // Rows the user has just handled disappear instantly even though
  // the `update_task` round-trip + cache refresh hasn't landed yet.
  // Without this, rows stick around until invalidateData propagates
  // and every click feels laggy.
  const [resolvedIds, setResolvedIds] = useState<Set<string>>(new Set());

  const remainingOverdue = useMemo(
    () => overdue.filter((task) => !resolvedIds.has(task.id)),
    [overdue, resolvedIds],
  );
  const remainingSlipped = useMemo(
    () => slipped.filter((task) => !resolvedIds.has(task.id)),
    [slipped, resolvedIds],
  );
  const totalRemaining = remainingOverdue.length + remainingSlipped.length;

  // Reminders-only review: nothing left to decide, just today's read-only
  // nudges. "Später erinnern" is meaningless here (no work to defer, and the
  // day is already marked reviewed before the dialog opens — the gate won't
  // re-fire today either way), so the footer offers a plain acknowledge, Escape
  // and the × close without burning a snooze, and the intro copy swaps.
  const remindersOnly = totalRemaining === 0 && hasReminders;

  // What the last action said: where it cleared the last rows, "All handled"
  // would speak over it, also over that its change only waits. It comes first
  // then, in the same announcement. A failure would be gone with the dialog
  // too: that stays on screen with Close instead (Toni, 2026-10-24), as any
  // save that landed in part does. Every action starts without one.
  const lastSaid = useRef<{ sentence: string; until: number; failed: boolean } | null>(null);
  // Whether this opening said a failure: the empty-state guard below must not
  // close over one before the effect shows it.
  const [failureSaid, setFailureSaid] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const sayFailure = useCallback(
    (sentence: string) => {
      // Kept only while its re-read and the refresh after it may still clear
      // the rows: a later emptying, by another device say, is not its doing.
      const until = Date.now() + FAILED_WRITE_WATCH_MS;
      lastSaid.current = { sentence, until, failed: true };
      setFailureSaid(true);
      announce(sentence);
    },
    [announce],
  );
  /** Say what an action did, before the rows it clears are gone. */
  const sayDone = useCallback(
    (sentence: string) => {
      const until = Date.now() + FAILED_WRITE_WATCH_MS;
      lastSaid.current = { sentence, until, failed: false };
      announce(sentence);
    },
    [announce],
  );
  /** "All handled", behind what the last action said, and whether that failed. */
  const allHandled = useCallback(() => {
    const kept = lastSaid.current;
    lastSaid.current = null;
    const done = t('dialogs.dayStartReview.allHandled');
    if (kept == null || Date.now() >= kept.until) return { said: done, failed: false };
    return { said: `${kept.sentence} ${done}`, failed: kept.failed };
  }, [t]);

  // Close when the actionable list empties out mid-session — the user just
  // cleared everything, no point keeping the modal up.
  //
  // …UNLESS reminders are still on screen. The day's fire marker is written
  // BEFORE the dialog opens, so a close here is FINAL for today: tearing the
  // dialog down the moment the last deadline is ticked off would silently eat
  // reminders the user never read. Fall through to the reminders-only state
  // instead (the announce + focus repark below carry the transition).
  useEffect(() => {
    if (!isOpen) return;
    if (totalRemaining > 0) return;
    if (hasReminders) return;
    // Also where the action resolved no row and only its re-read took the
    // last ones away — a write that failed but landed. Mirrors the phone.
    const { said: done, failed } = allHandled();
    if (failed) {
      // The pass's sentence first, where the opening has not said it.
      const opening = takeLead();
      setNotice(opening != null ? `${opening} ${done}` : done);
      return;
    }
    if (resolvedIds.size === 0) {
      // Emptied by a read, not by this opening's actions, or opened with
      // nothing to show: closed quietly, here alone (the empty-state guard
      // below only draws nothing) — but for the pass's sentence. Judged on a
      // read since the opening: the cached rows may not show what the pass
      // pinned yet.
      if (readSinceOpening) {
        const opening = takeLead();
        if (opening != null) announce(opening);
        onClose();
      }
      return;
    }
    snoozeDayStartReview(4);
    // The last rows handled before the opening was said (its read still on
    // the way): the pass's sentence first, in the same announcement, as on
    // the phone.
    const opening = takeLead();
    announce(opening != null ? `${opening} ${done}` : done);
    onClose();
  }, [
    isOpen,
    totalRemaining,
    resolvedIds.size,
    hasReminders,
    readSinceOpening,
    announce,
    takeLead,
    allHandled,
    onClose,
  ]);

  // Speak the switch INTO the reminders-only state. The intro's text (and its
  // aria-label) and the footer button's identity both change here, and a
  // focused element is not re-read when its label changes — so a silent swap
  // would leave the screen reader describing a dialog that no longer exists.
  // Two ways in: the user cleared the last actionable row (announce what
  // happened; the repark below then lands on the intro, which reads the new
  // hint), or the rows were never really there (a stale `tasks` read on the
  // mount render) — then focus is already parked on the intro and only the
  // text changed, so the hint itself is what needs speaking. The pass's
  // sentence (`lead`) comes first, on the opening, in the same announcement;
  // with no hint to say, on its own. The opening waits for a read since the
  // review opened: said on the cached rows, the lead would go alone and the
  // hint the fresh read brings would follow as a second announcement, cutting
  // it off.
  const wasRemindersOnly = useRef(false);
  const openingSaid = useRef(false);
  useEffect(() => {
    if (!isOpen) {
      wasRemindersOnly.current = false;
      openingSaid.current = false;
      return;
    }
    if (!openingSaid.current) {
      if (!readSinceOpening) return;
      openingSaid.current = true;
    }
    const opening = takeLead();
    if (remindersOnly && !wasRemindersOnly.current) {
      // What the action that cleared the last rows said comes first, in the
      // same announcement — the live region keeps only the last of two in a
      // frame. The reminders keep the dialog up, after a failure too.
      const { said: done, failed } = allHandled();
      const said =
        failed || resolvedIds.size > 0 ? done : t('dialogs.dayStartReview.hintRemindersOnly');
      announce(opening != null ? `${opening} ${said}` : said);
    } else if (opening != null) {
      announce(opening);
    }
    wasRemindersOnly.current = remindersOnly;
  }, [
    isOpen,
    remindersOnly,
    resolvedIds.size,
    readSinceOpening,
    announce,
    takeLead,
    allHandled,
    t,
  ]);

  // After both effects above: once a row has gone and others are left, what
  // succeeded is said by itself, and a read that takes those away moments later
  // must not say it again. The announcer writes it two frames later (until then
  // only the last of two is heard): these two come behind its own.
  useEffect(() => {
    const kept = lastSaid.current;
    if (!kept || kept.failed) return;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        if (lastSaid.current === kept) lastSaid.current = null;
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [resolvedIds]);

  // Each per-row action unmounts the very button that was pressed, dropping
  // focus to <body> — outside #app-root's role="application", so NVDA leaves
  // application mode and Escape/Tab go dead while the dialog is still up. When a
  // row resolves and others remain, repark focus onto the next actionable
  // control so the user keeps working through the list without the reader
  // falling out. A useLayoutEffect runs in the same commit (before Modal's
  // last-resort recovery frame), so this informed repark wins. Gated on
  // resolvedIds.size so it never fires on first open (Modal's initialFocusRef
  // owns that). Only acts when focus actually fell outside the dialog body — a
  // still-mounted bulk button keeping focus is left alone. When the last
  // actionable row goes and reminders keep the dialog up, there is no next
  // action button to land on: fall back to the intro, whose aria-label now
  // carries the reminders-only hint, so the screen reader describes the state
  // the dialog just switched into.
  useLayoutEffect(() => {
    if (!isOpen) return;
    if (resolvedIds.size === 0 && !acted.current) return;
    const body = introRef.current?.closest('.modal__body') ?? null;
    const active = document.activeElement;
    if (active instanceof HTMLElement && body?.contains(active)) return;
    const next =
      (totalRemaining > 0
        ? body?.querySelector<HTMLElement>('.missed-tasks__actions button')
        : null) ?? introRef.current;
    next?.focus({ preventScroll: true });
  }, [isOpen, totalRemaining, resolvedIds]);

  // ── Deadline-section actions ────────────────────────────────────────

  const markCompleted = useCallback(
    async (task: Task): Promise<void> => {
      // `busy` may never commit as true when the write answers at once.
      acted.current = true;
      lastSaid.current = null;
      setBusy(true);
      try {
        // Delegate to the shared status action — it runs the same
        // cascade rules as the rest of the app, applies the
        // completed_at + auto-date dance, and fires its own
        // announcement, a failure's included. We just need to hide the
        // dialog row — only once the task is done: a row whose completion
        // was turned away stays, to be tried again (decision 273).
        const say = { done: sayDone, failed: sayFailure };
        if (await setTaskStatus(task, 'completed', say)) {
          setResolvedIds((s) => new Set(s).add(task.id));
        }
      } finally {
        setBusy(false);
      }
    },
    [setTaskStatus, sayDone, sayFailure],
  );

  // Delete a task that's no longer relevant. The ONLY irreversible action in
  // this dialog (done / backlog / today / tomorrow are all reversible), so it
  // confirms first — matching how task deletion is gated elsewhere in the app.
  const deleteTask = useCallback(
    async (task: Task): Promise<void> => {
      if (
        !window.confirm(
          t('dialogs.dayStartReview.confirmDelete', { title: task.title }),
        )
      ) {
        return;
      }
      lastSaid.current = null;
      setBusy(true);
      try {
        const shown = await apiDeleteTask(task, { mayWait: true });
        // Ready before the row goes, which may announce that all is handled:
        // of two in a frame the last one is heard.
        const said = await deletedOrWaiting(
          t('dialogs.dayStartReview.announceDeleted', { title: task.title }),
          shown,
          t,
        );
        setResolvedIds((s) => new Set(s).add(task.id));
        sayDone(said);
        invalidateData();
      } catch (err) {
        // The person pressed it: said, never only logged (decision 273). A
        // failed write may still have landed, so the rows read again.
        invalidateData();
        sayFailure(writeErrorMessage(err, t));
      } finally {
        setBusy(false);
      }
    },
    [t, sayDone, invalidateData, sayFailure],
  );

  // The row title + date were plain <span>s inside the role="application" Modal,
  // so NVDA's focus-mode traversal (it only stops on focusable elements) skipped
  // them — the user had to drop into object navigation to read which task a row
  // was. Make the title container focusable with an aria-label carrying the whole
  // row (title, priority, date); the child spans go aria-hidden so it isn't read
  // twice. Same idea as FocusableNote, kept inline so the visible priority dot +
  // date styling survive for sighted users.
  const rowAriaLabel = useCallback(
    (task: Task, dateText: string | null): string => {
      const parts = [task.title];
      const pk = priorityI18nKey(task.priority, priorityScale);
      if (pk) parts.push(t(pk));
      if (dateText) parts.push(dateText);
      return parts.join(', ') + pendingSuffix(t, task);
    },
    [t, priorityScale],
  );

  /**
   * Move a lapsed deadline to today, keeping the time of day — and lift a plan
   * that also lapsed, so the task is genuinely settled here.
   *
   * The section's only other way out of an overdue deadline was Backlog, which
   * clears the deadline AND the scheduling — everything, when the answer is
   * usually "it is still due, just not yesterday".
   *
   * The TIME is kept on purpose: a deadline of 14:00 that slipped is still a
   * 14:00 deadline, and dropping it to "sometime today" would quietly discard
   * what the user wrote.
   *
   * The PLAN moves only when it is also in the past — see `movedToToday` for
   * why leaving it behind stranded the task in the list's overdue group with
   * no way left to answer for it. The announcement says so when it happens:
   * one press changing two dates has to be audible.
   *
   * One task, no cascade over subtasks, matching `backToBacklog` right beside
   * it. Two buttons in one row where one drags the children along and the
   * other does not would be worse than either rule on its own.
   */
  const deadlineToToday = useCallback(
    async (task: Task): Promise<void> => {
      lastSaid.current = null;
      setBusy(true);
      try {
        const moved = movedToToday(task);
        const planMoved = moved.scheduled_date !== task.scheduled_date;
        const updated: Task = {
          ...moved,
          updated_at: new Date().toISOString(),
        };
        const saved = await updateTask(updated, { before: task, mayWait: true });
        const said = t(
          planMoved
            ? 'dialogs.dayStartReview.deadlines.announceDeadlineAndPlanToday'
            : 'dialogs.dayStartReview.deadlines.announceDeadlineToday',
          { title: task.title },
        );
        const sentence = await withWaiting(said, [saved], t);
        setResolvedIds((s) => new Set(s).add(task.id));
        sayDone(sentence);
        invalidateData();
      } catch (err) {
        // The person pressed it: said, never only logged (decision 273). A
        // failed write may still have landed, so the rows read again.
        invalidateData();
        sayFailure(writeErrorMessage(err, t));
      } finally {
        setBusy(false);
      }
    },
    [t, sayDone, invalidateData, sayFailure],
  );

  const backToBacklog = useCallback(
    async (task: Task): Promise<void> => {
      lastSaid.current = null;
      setBusy(true);
      try {
        const updated: Task = {
          ...task,
          scheduled_date: null,
          scheduled_time: null,
          deadline_date: null,
          deadline_time: null,
          status: 'open',
          completed_at: null,
          updated_at: new Date().toISOString(),
        };
        const saved = await updateTask(updated, { before: task, mayWait: true });
        const said = t('dialogs.dayStartReview.deadlines.announceBackToBacklog', {
          title: task.title,
        });
        const sentence = await withWaiting(said, [saved], t);
        setResolvedIds((s) => new Set(s).add(task.id));
        sayDone(sentence);
        invalidateData();
      } catch (err) {
        // The person pressed it: said, never only logged (decision 273). A
        // failed write may still have landed, so the rows read again.
        invalidateData();
        sayFailure(writeErrorMessage(err, t));
      } finally {
        setBusy(false);
      }
    },
    [t, sayDone, invalidateData, sayFailure],
  );

  /** What a batch says and which rows it takes away: `sentence` once every
   *  write went through, else what failed, with how many wait either way. */
  const sayBatch = useCallback(
    async (landed: Task[], saved: Task[], failure: unknown, sentence: string): Promise<void> => {
      const said = failure === null ? sentence : writeErrorMessage(failure, t);
      const full = await withWaiting(said, saved, t, { many: true });
      setResolvedIds((s) => {
        const next = new Set(s);
        landed.forEach((task) => next.add(task.id));
        return next;
      });
      // After a failure too: the rows read again (decision 273).
      invalidateData();
      if (failure === null) sayDone(full);
      else sayFailure(full);
    },
    [t, sayDone, invalidateData, sayFailure],
  );

  const completeAllOverdue = useCallback(async () => {
    lastSaid.current = null;
    setBusy(true);
    try {
      const now = new Date().toISOString();
      const { landed, saved, failure } = await writeAll(
        'batch',
        remainingOverdue,
        (task) =>
          updateTask(
            {
              ...task,
              status: 'completed',
              completed_at: task.completed_at ?? now,
              updated_at: now,
            },
            { before: task, mayWait: true },
          ),
        // A turn of a repeating task never waits (F11).
        { laneOf, canWait: (task) => task.recurrence == null },
      );
      await sayBatch(
        landed,
        saved,
        failure,
        t('dialogs.dayStartReview.deadlines.announceAllCompleted', {
          count: remainingOverdue.length,
        }),
      );
    } finally {
      setBusy(false);
    }
  }, [remainingOverdue, laneOf, t, sayBatch]);

  // ── Carry-over section actions ──────────────────────────────────────

  /**
   * Apply a date-change patch to a root row and, when coupling is on,
   * to its actionable descendants too. The three date-flavour
   * buttons (Heute / Morgen / Backlog) all funnel through this; the
   * Erledigt button goes a different route via the shared status
   * action so the status cascade rules stay centralised.
   */
  const applyDateAction = useCallback(
    async (
      root: Task,
      newDate: string | null,
      announcementKey: string,
    ): Promise<void> => {
      lastSaid.current = null;
      setBusy(true);
      const saved: Task[] = [];
      try {
        // Per-list cascade: descendants follow the action iff THIS
        // row's list has cascade on. A user with cascade off for
        // "Hobby" can move the parent without dragging the kids
        // along, even if "Work" cascades.
        const cascade = effectiveForList(root.list_id).cascade;
        const followers = cascade
          ? actionableDescendants(root.id, tasks)
          : [];
        const targets: Task[] = [root, ...followers];
        const now = new Date().toISOString();
        // Sequential so a first-row failure surfaces cleanly without
        // leaving a half-applied family. Typical depth is one or two
        // so this stays well under the SQLite write budget.
        // What the SOURCE can actually do with "move this one to that day".
        // iOS Reminders keeps the due date as the series anchor, so an
        // arbitrary day written to a repeating reminder does not stick — and it
        // used to not stick SILENTLY, this dialog announcing a move that never
        // happened. Where the source cannot move one occurrence, the series
        // advances by a step instead and the announcement says so.
        let advanced = false;
        for (const target of targets) {
          const move = occurrenceMoveTarget(
            target,
            newDate,
            taskListById.get(target.list_id)?.task_capabilities
              ?.reschedule_single_occurrence ?? true,
          );
          if (move.advanced) advanced = true;
          const write = () =>
            updateTask(
              {
                ...target,
                scheduled_date: move.date,
                updated_at: now,
              },
              { before: target, mayWait: true },
            );
          // Once the row itself moved, a subtask's failure never reads as
          // "nothing was changed" (decision 277).
          saved.push(
            await (target === root ? write() : writeAfterLanded('subtasks', write)),
          );
        }
        // Says what HAPPENED, not what was asked for.
        const base = advanced
          ? t('dialogs.dayStartReview.carryOver.announceAdvancedSeries')
          : t(announcementKey, { title: root.title });
        // The cascadeSuffix translation key lives under `views.tasks`
        // because useTaskStatusToggle owns the canonical announcement
        // ("Aufgabe X erledigt. N weitere Aufgaben wurden mit
        // aktualisiert."). We piggy-back on it here so a coupled
        // carry-over move sounds identical to a coupled status flip.
        const said =
          followers.length > 0
            ? `${base} ${t('views.tasks.cascadeSuffix', {
                count: followers.length,
              })}`
            : base;
        const sentence = await withWaiting(said, saved, t);
        setResolvedIds((s) => {
          const next = new Set(s);
          targets.forEach((task) => next.add(task.id));
          return next;
        });
        sayDone(sentence);
        invalidateData();
      } catch (err) {
        // The person pressed it: said, never only logged (decision 273). A
        // failed write may still have landed, so the rows read again.
        invalidateData();
        const said = writeErrorMessage(err, t);
        sayFailure(await withWaiting(said, saved, t, { many: true }));
      } finally {
        setBusy(false);
      }
    },
    [tasks, taskListById, effectiveForList, t, sayDone, invalidateData, sayFailure],
  );

  const carryToToday = useCallback(
    (task: Task) =>
      applyDateAction(
        task,
        todayIsoKey(),
        'dialogs.dayStartReview.carryOver.announceToday',
      ),
    [applyDateAction],
  );
  const carryToTomorrow = useCallback(
    (task: Task) =>
      applyDateAction(
        task,
        tomorrowIsoKey(),
        'dialogs.dayStartReview.carryOver.announceTomorrow',
      ),
    [applyDateAction],
  );
  const sendToBacklog = useCallback(
    (task: Task) =>
      applyDateAction(
        task,
        null,
        'dialogs.dayStartReview.carryOver.announceBacklog',
      ),
    [applyDateAction],
  );

  /**
   * Compute the full set of writes for a bulk action — every visible
   * carry-over row plus, when coupling is on, its actionable
   * descendants. The Set guards against the same task ID landing
   * twice via overlapping branches; with the dialog's "no slipped
   * ancestor" filter that shouldn't actually happen, but it's a
   * cheap safety net.
   */
  const collectBulkCarryTargets = useCallback((): Task[] => {
    // Per-list cascade, applied to every visible carry-over row and asked of
    // the core once. Unlike the per-row action above, only subtasks that are
    // mine or nobody's come along — decided for the bulk buttons.
    const coupled = remainingSlipped.filter((row) => effectiveForList(row.list_id).cascade);
    const below = actionableDescendantsOf(
      coupled.map((row) => row.id),
      tasks,
      meFor,
    );
    const belowRow = new Map<Task, Task[]>(coupled.map((row, i) => [row, below[i]]));
    const collected = new Map<string, Task>();
    for (const row of remainingSlipped) {
      collected.set(row.id, row);
      for (const desc of belowRow.get(row) ?? []) {
        collected.set(desc.id, desc);
      }
    }
    return [...collected.values()];
  }, [remainingSlipped, effectiveForList, meFor, tasks]);

  const allCarryToToday = useCallback(async () => {
    lastSaid.current = null;
    setBusy(true);
    try {
      const now = new Date().toISOString();
      const today = todayIsoKey();
      const targets = collectBulkCarryTargets();
      const { landed, saved, failure } = await writeAll(
        'batch',
        targets,
        (task) =>
          updateTask(
            {
              ...task,
              scheduled_date: today,
              updated_at: now,
            },
            { before: task, mayWait: true },
          ),
        { laneOf, canWait: () => true },
      );
      await sayBatch(
        landed,
        saved,
        failure,
        t('dialogs.dayStartReview.carryOver.announceAllToday', {
          count: remainingSlipped.length,
        }),
      );
    } finally {
      setBusy(false);
    }
  }, [remainingSlipped, collectBulkCarryTargets, laneOf, t, sayBatch]);

  const allCarryToBacklog = useCallback(async () => {
    lastSaid.current = null;
    setBusy(true);
    try {
      const now = new Date().toISOString();
      const targets = collectBulkCarryTargets();
      const { landed, saved, failure } = await writeAll(
        'batch',
        targets,
        (task) =>
          updateTask(
            {
              ...task,
              scheduled_date: null,
              updated_at: now,
            },
            { before: task, mayWait: true },
          ),
        { laneOf, canWait: () => true },
      );
      await sayBatch(
        landed,
        saved,
        failure,
        t('dialogs.dayStartReview.carryOver.announceAllBacklog', {
          count: remainingSlipped.length,
        }),
      );
    } finally {
      setBusy(false);
    }
  }, [remainingSlipped, collectBulkCarryTargets, laneOf, t, sayBatch]);

  // ── Snooze + empty state ────────────────────────────────────────────

  // Each close by the user says the pass's sentence first, in the same
  // announcement, where the opening has not said it yet (its read still on
  // the way), as on the phone.
  const snoozeLater = useCallback(() => {
    snoozeDayStartReview(4);
    const opening = takeLead();
    const snoozed = t('dialogs.dayStartReview.snoozed');
    announce(opening != null ? `${opening} ${snoozed}` : snoozed);
    onClose();
  }, [t, announce, takeLead, onClose]);
  const acknowledge = useCallback(() => {
    const opening = takeLead();
    if (opening != null) announce(opening);
    onClose();
  }, [announce, takeLead, onClose]);

  // Defensive empty-state: caller opened us with nothing to show
  // (race between the checker and a refetch). Nothing is drawn, and the close
  // effect above closes quietly without snoozing — there's no reason to
  // suppress a real future trigger. Closing here, during render, updated the
  // dialog host while this rendered, and the effect closed a second time.
  // Reminders are a valid reason to stay open even with no actionable
  // rows, so a reminders-only review isn't dismissed here.
  //
  // NEVER while useTasks is still loading: opening a task editor from a
  // review row unmounts this dialog (the dialog stack renders only its
  // top), and any mutation in the editor clears the useTasks SWR cache —
  // so the RE-mount after closing the editor briefly sees zero tasks.
  // Without the loading gate that instant read as "nothing to show" and
  // silently killed the review the user was mid-way through (the mobile
  // modal's twin guard has always waited for the fetch).
  if (
    !tasksLoading &&
    totalRemaining === 0 &&
    resolvedIds.size === 0 &&
    !hasReminders &&
    // A failure whose re-read took the last rows away is shown by the
    // effect above, not hidden here.
    !failureSaid
  ) {
    return null;
  }

  if (notice != null) {
    return (
      <CloseOnlyNotice
        title={t('dialogs.dayStartReview.title')}
        sentence={notice}
        onClose={() => {
          setNotice(null);
          snoozeDayStartReview(4);
          onClose();
        }}
      />
    );
  }

  // The intro copy follows the same switch: the default hint promises per-row
  // decisions and bulk actions that don't exist in a reminders-only review.
  const hintText = t(
    remindersOnly
      ? 'dialogs.dayStartReview.hintRemindersOnly'
      : 'dialogs.dayStartReview.hint',
  );

  return (
    <Modal
      isOpen={isOpen}
      // Escape / the × snooze a real review, but merely acknowledge a
      // reminders-only one (see `remindersOnly` above).
      onClose={remindersOnly ? acknowledge : snoozeLater}
      title={t('dialogs.dayStartReview.title')}
      className="modal--form modal--day-start-review"
      initialFocusRef={introRef}
      // A stray click OUTSIDE the dialog must not defer the whole review —
      // this is the day's work list, and the backdrop-click was read as
      // "remind me later" (4h snooze), silently for a mouse user. Deferring
      // stays an EXPLICIT action: the "remind me later" button, or Escape
      // (which routes to the same announced snooze via onClose).
      dismissOnBackdrop={false}
    >
      <p
        ref={introRef}
        tabIndex={-1}
        className="form__hint"
        // The dialog opens with focus here (initialFocusRef). A bare focusable
        // <p> computes no accessible name, so NVDA announced only the dialog
        // title and fell silent — the hint that explains the dialog's purpose
        // was never spoken. Mirror the text into aria-label (same technique as
        // FocusableNote and the row titles) so it is read on open. Kept
        // tabIndex={-1}: a programmatic landing spot, not a Tab stop.
        aria-label={hintText}
      >
        {hintText}
      </p>

      {remainingOverdue.length > 0 && (
        <section className="day-start-review__section">
          <h3 className="day-start-review__heading">
            {t('dialogs.dayStartReview.deadlines.heading', {
              count: remainingOverdue.length,
            })}
          </h3>
          <ul
            className="missed-tasks__list"
            aria-label={t('dialogs.dayStartReview.deadlines.listLabel')}
          >
            {remainingOverdue.map((task) => {
              const dateText = task.deadline_date
                ? t('dialogs.dayStartReview.deadlines.dateLabel', {
                    date: formatIsoDate(task.deadline_date, i18n.language),
                  })
                : null;
              return (
                <li key={task.id} className="missed-tasks__row">
                  <div
                    className="missed-tasks__title"
                    tabIndex={0}
                    aria-label={rowAriaLabel(task, dateText)}
                  >
                    <span className="missed-tasks__name" aria-hidden="true">
                      {task.title}
                    </span>
                    <PendingGlyph task={task} />
                    {priorityMarker(task.priority, priorityScale) && (
                      <span className="missed-tasks__priority" aria-hidden="true">
                        {priorityMarker(task.priority, priorityScale)}
                      </span>
                    )}
                    {dateText && (
                      <span className="missed-tasks__deadline" aria-hidden="true">
                        {dateText}
                      </span>
                    )}
                  </div>
                  <div className="missed-tasks__actions">
                    <button
                      type="button"
                      className="form__action form__action--primary"
                      onClick={() => void markCompleted(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.deadlines.actions.done')}
                    </button>
                    <button
                      type="button"
                      className="form__action"
                      onClick={() => void deadlineToToday(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.deadlines.actions.today')}
                    </button>
                    <button
                      type="button"
                      className="form__action"
                      onClick={() => void backToBacklog(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.deadlines.actions.backlog')}
                    </button>
                    <button
                      type="button"
                      className="form__action form__action--danger"
                      onClick={() => void deleteTask(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.delete')}
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
          <div className="day-start-review__section-actions">
            <button
              type="button"
              className="form__action"
              onClick={() => void completeAllOverdue()}
              aria-disabled={
                busy || remainingOverdue.length === 0 || undefined
              }
            >
              {t('dialogs.dayStartReview.deadlines.bulk.allDone')}
            </button>
          </div>
        </section>
      )}

      {hasReminders && (
        <section className="day-start-review__section day-start-review__section--reminders">
          <h3 className="day-start-review__heading">
            {t('dialogs.dayStartReview.reminders.heading')}
          </h3>
          {reminderGroups.map((group) =>
            group.tasks.length === 0 ? null : (
              <div key={group.key} className="day-start-review__reminder-group">
                <p className="day-start-review__reminder-summary">
                  {group.summary}
                </p>
                {/* No aria-label here — the preceding <p> already names
                    the group, so labelling the <ul> too would read the
                    summary twice. */}
                <ul className="missed-tasks__list">

                  {group.tasks.map((task) => (
                    <li key={task.id} className="missed-tasks__row">
                      <button
                        type="button"
                        className="day-start-review__reminder-task"
                        onClick={() => openTaskDialog(task)}
                        aria-label={`${task.title}, ${group.why(task)}${pendingSuffix(t, task)}`}
                      >
                        <span aria-hidden="true">{task.title}</span>
                        <PendingGlyph task={task} />
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ),
          )}
        </section>
      )}

      {remainingSlipped.length > 0 && (
        <section className="day-start-review__section">
          <h3 className="day-start-review__heading">
            {t('dialogs.dayStartReview.carryOver.heading', {
              count: remainingSlipped.length,
            })}
          </h3>
          <ul
            className="missed-tasks__list"
            aria-label={t('dialogs.dayStartReview.carryOver.listLabel')}
          >
            {remainingSlipped.map((task) => {
              const dateText = task.scheduled_date
                ? t('dialogs.dayStartReview.carryOver.dateLabel', {
                    date: formatIsoDate(task.scheduled_date, i18n.language),
                  })
                : null;
              return (
                <li key={task.id} className="missed-tasks__row">
                  <div
                    className="missed-tasks__title"
                    tabIndex={0}
                    aria-label={rowAriaLabel(task, dateText)}
                  >
                    <span className="missed-tasks__name" aria-hidden="true">
                      {task.title}
                    </span>
                    <PendingGlyph task={task} />
                    {priorityMarker(task.priority, priorityScale) && (
                      <span className="missed-tasks__priority" aria-hidden="true">
                        {priorityMarker(task.priority, priorityScale)}
                      </span>
                    )}
                    {dateText && (
                      <span className="missed-tasks__deadline" aria-hidden="true">
                        {dateText}
                      </span>
                    )}
                  </div>
                  <div className="missed-tasks__actions">
                    <button
                      type="button"
                      className="form__action form__action--primary"
                      onClick={() => void carryToToday(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.carryOver.actions.today')}
                    </button>
                    <button
                      type="button"
                      className="form__action"
                      onClick={() => void carryToTomorrow(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.carryOver.actions.tomorrow')}
                    </button>
                    <button
                      type="button"
                      className="form__action"
                      onClick={() => void sendToBacklog(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.carryOver.actions.backlog')}
                    </button>
                    <button
                      type="button"
                      className="form__action"
                      onClick={() => void markCompleted(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.carryOver.actions.done')}
                    </button>
                    <button
                      type="button"
                      className="form__action form__action--danger"
                      onClick={() => void deleteTask(task)}
                      aria-disabled={busy || undefined}
                    >
                      {t('dialogs.dayStartReview.delete')}
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
          <div className="day-start-review__section-actions">
            <button
              type="button"
              className="form__action"
              onClick={() => void allCarryToToday()}
              aria-disabled={
                busy || remainingSlipped.length === 0 || undefined
              }
            >
              {t('dialogs.dayStartReview.carryOver.bulk.allToday')}
            </button>
            <button
              type="button"
              className="form__action"
              onClick={() => void allCarryToBacklog()}
              aria-disabled={
                busy || remainingSlipped.length === 0 || undefined
              }
            >
              {t('dialogs.dayStartReview.carryOver.bulk.allBacklog')}
            </button>
          </div>
        </section>
      )}

      <div className="form__actions">
        {remindersOnly ? (
          <button
            type="button"
            className="form__action form__action--primary"
            onClick={acknowledge}
          >
            {t('dialogs.dayStartReview.acknowledge')}
          </button>
        ) : (
          <button type="button" className="form__action" onClick={snoozeLater}>
            {t('dialogs.dayStartReview.snooze')}
          </button>
        )}
      </div>
    </Modal>
  );
}

/** Local `YYYY-MM-DD` for tomorrow — used by the "morgen" button. */
function tomorrowIsoKey(): string {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

function formatIsoDate(iso: string, locale: string): string {
  const d = new Date(`${iso}T00:00:00`);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString(locale, { dateStyle: 'long' });
}
