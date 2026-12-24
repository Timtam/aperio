import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  ActivityIndicator,
  Alert,
  findNodeHandle,
  Modal,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type TextInstance,
} from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import {
  actionableDescendants,
  actionableDescendantsOf,
  buildReminderGroups,
  daysUntilDeadline,
  filterCarriedOver,
  filterOverdue,
  movedToToday,
  occurrenceMoveTarget,
  pendingSuffix,
  priorityMarker,
  prioritySuffix,
  reminderCount,
  taskLane,
  todayIsoKey,
  writeAfterLanded,
  writeAll,
  writeErrorMessage,
} from '@aperio/shared';
import type { Task } from '@aperio/shared';

import { deleteTask as apiDeleteTask, updateTask } from '../api/client';
import { FOCUS_SAY_DELAY_MS, sayAfterFocusMoveEverywhere } from '../a11y/said';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { PendingGlyph } from './PendingGlyph';
import { newTapToken } from '../navigation/importRouteId';
import { navigateNested } from '../navigation/navigationRef';
import { refreshRemindersSoon } from '../reminders/scheduler';
import { snoozeDayStartReview } from '../state/dayStartSnooze';
import { confirmDeleteTask } from '../state/taskDeleteScope';
import {
  FAILED_FOCUS_WATCH_MS,
  focusAfterFailedAction,
  type FailedAction,
} from '../state/reviewFocus';
import {
  effectiveForList,
  priorityScaleFor,
  readTaskBehaviour,
  taskBehaviourDefaults,
  type TaskBehaviour,
} from '../state/taskBehaviour';
import { checkOffErrorMessage, setTaskStatusTo, statusAnnounce } from '../state/taskToggle';
import { deletedOrWaiting, withWaiting } from '../state/waitingWords';
import { useCurrentUserByList } from '../state/currentUser';
import { useTaskStore } from '../state/taskStoreContext';
import { useTasks } from '../state/useTasks';
import { useThemedStyles, type ThemeColors } from '../theme';

// The day-start review — the screen-reader-first twin of the desktop
// DayStartReviewDialog (DESIGN.md § 9.5). Two sections: missed deadlines
// (Done / Back to backlog) and carried-over tasks (Today / Tomorrow / Backlog /
// Done), plus per-section bulk actions and a snooze. Cascade-coupling resolves
// PER-LIST: a date action on a parent drags its actionable descendants along
// iff that row's list cascades; the slipped filter hides a subtask whose
// same-list ancestor also slipped (the user decides at the subtree root).
//
// Unlike the desktop (a Modal in the dialog stack) this is an RN <Modal> driven
// by a flag from useDayStartChecks: the review must overlay ANY tab and it's
// triggered from above the navigator, so a per-stack navigation screen would be
// the wrong tool. Every action announces its result; managed focus lands on the
// next row so a screen-reader user keeps their place as rows resolve.

/** How long the opening's sentence waits for the modal to show before it is
 *  said anyway: a modal at the root that cannot present (iOS, over a page
 *  sheet) never calls onShow. */
const SHOW_LATE_MS = 1500;
/** How long after an action "All handled" says its sentence again, in one with
 *  its own: VoiceOver drops what it is saying for the next announcement, and
 *  TalkBack says both. */
const JOIN_MS = Platform.OS === 'ios' ? 3_000 : FOCUS_SAY_DELAY_MS;

export interface DayStartReviewModalProps {
  visible: boolean;
  onClose: () => void;
  /** Opened by a tap on the day-start notification. Closing at once because
   *  nothing is left then says so: otherwise the tap seems to open nothing. */
  requested?: boolean;
  /** What the morning's pass did before it opened the review (pinned,
   *  reminded, carried): said with the review's own first announcement, as
   *  one, once the review has loaded. Said before it, the hint the review
   *  says on opening would cut it off. */
  lead?: string | null;
}

export default function DayStartReviewModal({
  visible,
  onClose,
  requested = false,
  lead = null,
}: DayStartReviewModalProps) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const insets = useSafeAreaInsets();
  const { tasks, loading, taskListById, fetchedVersion } = useTasks();
  // A busy provider holds back the rest of its account's writes in a bulk
  // action, never another account's (`writeAll`) — as on the desktop.
  const laneOf = useMemo(
    () => taskLane((listId) => taskListById.get(listId)?.account_id),
    [taskListById],
  );
  const { invalidateData, dataVersion } = useTaskStore();

  const tr = useCallback(
    (key: string, vars?: Record<string, unknown>): string => t(key, vars) as string,
    [t],
  );

  // Localized, time-free date formatter (Intl, no date-fns on mobile).
  const formatDate = useMemo(() => {
    const f = new Intl.DateTimeFormat(i18n.language, {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
    });
    return (iso: string) => f.format(new Date(`${iso}T00:00:00`));
  }, [i18n.language]);

  const announce = useCallback((message: string) => {
    AccessibilityInfo.announceForAccessibility(message);
  }, []);
  // The pass's sentence, said once per opening (`takeLead`).
  const leadSaid = useRef(false);
  useEffect(() => {
    if (!visible) leadSaid.current = false;
  }, [visible]);
  const takeLead = useCallback((): string | null => {
    if (leadSaid.current || lead == null || lead === '') return null;
    leadSaid.current = true;
    return lead;
  }, [lead]);
  // The lead in the opening while its queue has not said it yet
  // (`pendingLead`): a review that closes meanwhile says it with its own last
  // sentence (`leadOnClose`), the only report of the pass's silent writes on
  // the phone.
  const pendingLead = useRef<string | null>(null);
  const dropOpening = useRef<() => void>(() => {});
  useEffect(() => () => dropOpening.current(), []);
  const leadOnClose = useCallback((): string | null => {
    const queued = pendingLead.current;
    pendingLead.current = null;
    dropOpening.current();
    return takeLead() ?? queued;
  }, [takeLead]);

  // The synced task-behaviour (cascade / carry-over defaults) drives the same
  // per-list cascade decisions the checker used. Loaded fresh each time the
  // modal opens; until then we render a loading state (cascade grouping needs
  // the real values). resolvedIds also resets per opening.
  const [behaviour, setBehaviour] = useState<TaskBehaviour | null>(null);
  // Until the prefs land, read the world as three levels — the default.
  const priorityScale = priorityScaleFor(behaviour?.twoLevelPriority ?? false);
  const [busy, setBusy] = useState(false);
  // Rows the user just handled vanish instantly even before the update_task
  // round-trip + refetch land — otherwise every tap feels laggy.
  const [resolvedIds, setResolvedIds] = useState<Set<string>>(new Set());

  useEffect(() => {
    // Dropped on closing too: the next opening's first render must not take
    // the last one's for its own (`settled` below).
    if (!visible) {
      setBehaviour(null);
      return;
    }
    setResolvedIds(new Set());
    setBehaviour(null);
    let cancelled = false;
    void readTaskBehaviour().then((b) => {
      if (!cancelled) setBehaviour(b);
    });
    return () => {
      cancelled = true;
    };
  }, [visible]);

  const beh = behaviour ?? taskBehaviourDefaults();
  const cascadeFor = useCallback(
    (listId: string) => effectiveForList(beh, listId).cascade,
    [beh],
  );
  // Only my own / unassigned tasks are offered; a task owned by a concrete other
  // user is theirs to handle (DESIGN §9.7). `meFor` resolves the connected user
  // per list from the session cache (null = no identity ⇒ keep the task).
  const currentUserByList = useCurrentUserByList(tasks);
  const meFor = useCallback(
    (listId: string) => currentUserByList[listId] ?? null,
    [currentUserByList],
  );

  const overdue = useMemo(() => filterOverdue(tasks, meFor), [tasks, meFor]);
  const slipped = useMemo(
    () => filterCarriedOver(tasks, { cascadeEnabledFor: cascadeFor, meFor }),
    [tasks, cascadeFor, meFor],
  );

  // ── Read-only reminder groups ───────────────────────────────────────────────
  // Gated by the same Settings toggles the checker uses (read off the loaded
  // behaviour). Built via the SHARED `buildReminderGroups` so the rendered rows
  // are de-duplicated EXACTLY like the checker's count (a task lands in one
  // group only: due-today > planned-today > countdown). Informational: the rows
  // open the task editor but never mutate state from the modal, so they sit
  // outside the resolved/snooze bookkeeping.
  const reminders = useMemo(
    () =>
      buildReminderGroups(
        tasks,
        {
          remindUntimedToday: beh.remindUntimedToday,
          remindDeadlineArrived: beh.remindDeadlineArrived,
          remindDeadlineCountdown: beh.remindDeadlineCountdown,
          deadlineCountdownDays: beh.deadlineCountdownDays,
        },
        meFor,
      ),
    [
      tasks,
      beh.remindUntimedToday,
      beh.remindDeadlineArrived,
      beh.remindDeadlineCountdown,
      beh.deadlineCountdownDays,
      meFor,
    ],
  );
  const hasReminders = reminderCount(reminders) > 0;

  // Render-ready reminder groups: each task set paired with its count-aware
  // summary line and the per-row "why" suffix for the row's accessible label.
  // The countdown "why" is PER TASK — the set spans the whole 1..window range,
  // so each task announces its OWN remaining days — hence `why` is a function.
  // Empty groups are filtered out at render time.
  const reminderGroups = useMemo(
    () => [
      {
        key: 'untimed',
        tasks: reminders.untimed,
        summary: t('dialogs.dayStartReview.reminders.untimedToday', {
          count: reminders.untimed.length,
        }),
        why: () => t('dialogs.dayStartReview.reminders.whyUntimed'),
      },
      {
        key: 'dueToday',
        tasks: reminders.dueToday,
        summary: t('dialogs.dayStartReview.reminders.deadlineArrived', {
          count: reminders.dueToday.length,
        }),
        why: () => t('dialogs.dayStartReview.reminders.whyDeadlineToday'),
      },
      {
        key: 'countdown',
        tasks: reminders.countdown,
        summary: t('dialogs.dayStartReview.reminders.countdown', {
          count: reminders.countdown.length,
        }),
        why: (task: Task) =>
          t('dialogs.dayStartReview.reminders.whyCountdown', {
            lead: t('dialogs.dayStartReview.reminders.inDays', {
              count: daysUntilDeadline(task) ?? beh.deadlineCountdownDays,
            }),
          }),
      },
    ],
    [reminders, beh.deadlineCountdownDays, t],
  );

  // Open a reminder task in the editor: close the review first (it overlays the
  // navigator as an RN Modal, so the editor would otherwise mount behind it),
  // then navigate via the app-level container ref — this modal renders OUTSIDE
  // any navigator, so it has no `useNavigation` context of its own. Target the
  // Tasks tab's stack EXPLICITLY (it registers TaskEditor): a bare-name navigate
  // from the root is unhandled when the focused tab's stack has no TaskEditor
  // (e.g. the Contacts tab), so the row would be a dead button there.
  const openTaskEditor = useCallback(
    (task: Task) => {
      // The pass's sentence, where the opening has not said it: the editor
      // says it once its title has the focus. A route of its own, as for a
      // tapped reminder: an editor already up in the Tasks tab would be
      // reused, its unsaved edits replaced and the sentence never read.
      const opening = leadOnClose();
      onClose();
      navigateNested('TasksTab', 'TaskEditor', {
        taskId: task.id,
        listId: task.list_id,
        tapToken: newTapToken(),
        ...(opening != null ? { say: opening } : {}),
      });
    },
    [leadOnClose, onClose],
  );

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
  // nudges. "Remind me later" is meaningless here (no work to defer, and the
  // day is already marked reviewed before the modal opens), so the footer
  // offers a plain acknowledge, hardware-back closes without burning a snooze,
  // and the intro copy swaps. Mirrors the desktop dialog.
  const remindersOnly = totalRemaining === 0 && hasReminders;

  // ── Managed screen-reader focus ─────────────────────────────────────────────
  // Each row registers its title node; after an action we land focus on the
  // next remaining row so the user keeps their place. The title gets focus on
  // open.
  const titleRef = useRef<TextInstance>(null);
  const rowTags = useRef<Record<string, number | null>>({});
  const pendingFocusId = useRef<string | null>(null);
  // After a failed write: what its focus waits on until the re-read comes
  // (`focusAfterFailedAction`).
  const focusIfGone = useRef<FailedAction | null>(null);
  // The rows whose showing means the last action's button still shows.
  const actedIds = useRef<string[]>([]);
  // What the last action said: where the rows run out after it, "All handled"
  // would speak over it, also over that its change only waits. It comes first
  // then, in the same announcement. A failure would be gone with the review
  // too: that stays on screen with Close instead (Toni, 2026-10-24), as any
  // save that landed in part does. Mirrors the desktop.
  // One that succeeded waits for the focus to move on (`sayDone`), and `drop`
  // takes it back while it does.
  const lastSaid = useRef<{
    sentence: string;
    until: number;
    failed: boolean;
    drop?: () => void;
  } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // The review stays mounted all session: a new opening starts with nothing
  // said, watched or acted on, as the desktop's dialog does by mounting anew.
  useEffect(() => {
    if (!visible) return;
    lastSaid.current = null;
    focusIfGone.current = null;
    actedIds.current = [];
    setNotice(null);
  }, [visible]);
  // The data version last rendered: a failure's re-read reads at the next.
  const versionShown = useRef(dataVersion);
  useEffect(() => {
    versionShown.current = dataVersion;
  }, [dataVersion]);

  const focusTitle = useCallback(() => {
    const tag = findNodeHandle(titleRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, []);
  // On screen, its title focused: the opening's sentence waits for it, or the
  // title's read-out cuts it off. Or waited for long enough (`showLate`): on
  // iOS a modal at the root cannot present over an open page sheet, and its
  // onShow never comes.
  const [shown, setShown] = useState(false);
  const [showLate, setShowLate] = useState(false);
  const onShown = useCallback(() => {
    focusTitle();
    setShown(true);
  }, [focusTitle]);

  // The data version the review opened at (`openReview` bumps it first). The
  // modal stays mounted all session, its rows served from the cache while it
  // re-reads: the opening is judged and said on a read taken since, never on
  // rows from before the pass's writes. As the desktop's review does.
  // Each opening starts unshown: an onShow that came after the last closing
  // (its slide-in cut short) is not this one's.
  const [opened, setOpened] = useState({ visible, at: dataVersion });
  if (opened.visible !== visible) {
    setOpened({ visible, at: dataVersion });
    setShown(false);
    setShowLate(false);
  }
  const readSinceOpening = visible && !loading && fetchedVersion >= opened.at;

  // The ordered visible row ids, for picking the next focus target.
  const orderedIds = useMemo(
    () => [...remainingOverdue, ...remainingSlipped].map((task) => task.id),
    [remainingOverdue, remainingSlipped],
  );

  // After a resolution remounts the rows, move focus to the queued next row.
  useEffect(() => {
    const gone = focusIfGone.current;
    if (gone != null) {
      // As on the desktop, a still-shown button keeps focus.
      const step = focusAfterFailedAction(gone, orderedIds, fetchedVersion, Date.now());
      if (step.kind === 'wait') return;
      focusIfGone.current = null;
      if (step.kind === 'move') {
        const tag = rowTags.current[step.id];
        if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
      }
      return;
    }
    if (pendingFocusId.current == null) return;
    const id = pendingFocusId.current;
    pendingFocusId.current = null;
    const tag = rowTags.current[id];
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, [orderedIds, fetchedVersion]);

  /** Queue focus on the row that should take over once `removedIds` leave.
   *  `pressed` are the rows whose showing means the pressed button still
   *  shows: the pressed row for a row button (its subtasks are written too,
   *  but its buttons go with it), the whole batch for a bulk one. */
  const queueFocusAfter = useCallback(
    (removedIds: string[], pressed: string[] = removedIds) => {
      const removed = new Set(removedIds);
      const survivor = orderedIds.find((id) => !removed.has(id));
      actedIds.current = pressed;
      focusIfGone.current = null;
      lastSaid.current = null;
      pendingFocusId.current = survivor ?? null;
    },
    [orderedIds],
  );

  /** A button's write that failed: said, never an unhandled rejection
   *  (decision 273), and what may have landed reads again. Focus stays on the
   *  pressed button while it shows, and goes to the row queued for after it
   *  where a read in the next moments takes it away (`focusAfterFailedAction`). */
  const sayFailed = useCallback(
    (message: string) => {
      const acted = actedIds.current;
      focusIfGone.current =
        acted.length > 0
          ? {
              acted,
              fallback: pendingFocusId.current,
              version: versionShown.current + 1,
              until: Date.now() + FAILED_FOCUS_WATCH_MS,
            }
          : null;
      pendingFocusId.current = null;
      invalidateData();
      // Kept only while its re-read and the refresh after it may still clear
      // the rows: a later emptying, by another device say, is not its doing.
      const until = Date.now() + FAILED_FOCUS_WATCH_MS;
      lastSaid.current = { sentence: message, until, failed: true };
      announce(message);
    },
    [announce, invalidateData],
  );
  /** Say what an action did, before the rows it clears are gone: behind the
   *  read-out of the row the focus goes to, or with "All handled" where none is
   *  left. */
  const sayDone = useCallback((sentence: string) => {
    const drop = sayAfterFocusMoveEverywhere(sentence);
    lastSaid.current = { sentence, until: Date.now() + JOIN_MS, failed: false, drop };
  }, []);
  /** "All handled", behind what the last action said, and whether that failed. */
  const allHandled = useCallback(() => {
    const kept = lastSaid.current;
    lastSaid.current = null;
    const done = t('dialogs.dayStartReview.allHandled');
    if (kept == null || Date.now() >= kept.until) return { said: done, failed: false };
    kept.drop?.();
    return { said: `${kept.sentence} ${done}`, failed: kept.failed };
  }, [t]);
  /** [`sayFailed`] of `err`: a check-off's own sentences, the family's after a
   *  status saved in part (review round 20 of #128); any other failure as
   *  itself. */
  const failed = useCallback(
    async (err: unknown): Promise<void> => sayFailed(await checkOffErrorMessage(err, t)),
    [sayFailed, t],
  );

  // Close + snooze when the user has cleared everything mid-session. The
  // defensive empty-on-open (checker + modal raced) closes WITHOUT snoozing —
  // there's no reason to suppress a real future trigger. Both wait for the
  // initial fetch + behaviour load so a transient empty state can't close us.
  // Reminders keep the modal up — whether the review opened that way or the
  // user just cleared the last actionable row. The day's fire marker is written
  // BEFORE the modal opens, so closing here is FINAL for today: auto-dismissing
  // on the last "done" tap would silently eat reminders the user never read.
  // It falls through to the reminders-only state instead (announced below).
  const settled = behaviour != null && readSinceOpening;
  useEffect(() => {
    if (!visible || !settled || shown) return;
    const timer = setTimeout(() => setShowLate(true), SHOW_LATE_MS);
    return () => clearTimeout(timer);
  }, [visible, settled, shown]);
  // The opening's sentence, once said or queued (`openingSaid`).
  const openingSaid = useRef(false);
  useEffect(() => {
    if (!visible || !settled) return;
    if (totalRemaining > 0) return;
    if (hasReminders) return;
    // The pass's sentence first, in the same announcement, where the review
    // closes before it said it.
    const opening = leadOnClose();
    const withLead = (said: string) => (opening != null ? `${opening} ${said}` : said);
    // The action before failed — in part, as its re-read shows: its sentence
    // stays on screen with Close.
    const { said: done, failed: failedLast } = allHandled();
    if (failedLast) {
      setNotice(withLead(done));
      return;
    }
    if (resolvedIds.size > 0) {
      announce(withLead(done));
      void snoozeDayStartReview(4);
      // Re-plan the pre-scheduled day-start notifications so none fires into
      // the fresh snooze window (the scheduler reads the snooze end).
      refreshRemindersSoon();
    } else if (requested) {
      // Asked for by a tap, and everything was handled earlier today.
      announce(withLead(done));
    } else if (opening != null) {
      announce(opening);
    }
    onClose();
  }, [
    visible,
    settled,
    totalRemaining,
    resolvedIds.size,
    hasReminders,
    requested,
    announce,
    leadOnClose,
    allHandled,
    onClose,
  ]);

  // Speak the switch INTO the reminders-only state: the intro copy and the
  // footer button's identity both change, and VoiceOver doesn't re-read an
  // element whose label changed under it. After the opening, the user cleared
  // the last actionable row ("all handled"), or a later read took the rows
  // away (the new hint). The opening's sentence waits for the review to have
  // read since it opened and to be on screen: the pass's (`lead`) first, with
  // the hint of a review of reminders only in the same announcement, queued
  // behind the title's read-out. Said earlier, on the cached rows, the hint
  // the fresh read brings would follow as a second announcement and cut the
  // first off.
  const wasRemindersOnly = useRef(false);
  useEffect(() => {
    if (!visible) {
      wasRemindersOnly.current = false;
      openingSaid.current = false;
      pendingLead.current = null;
      dropOpening.current();
      return;
    }
    // What the switch into reminders only says: the user handled the last
    // rows, "all handled" behind what the last action said; a read took them
    // away, the new hint.
    const remindersOnlySaid = () => {
      const { said, failed: failedLast } = allHandled();
      return failedLast || resolvedIds.size > 0
        ? said
        : t('dialogs.dayStartReview.hintRemindersOnly');
    };
    if (!openingSaid.current) {
      if (!settled || !(shown || showLate)) return;
      openingSaid.current = true;
      wasRemindersOnly.current = remindersOnly;
      const lead = takeLead();
      const said = [lead, remindersOnly ? remindersOnlySaid() : null]
        .filter((part): part is string => part != null)
        .join(' ');
      pendingLead.current = lead;
      const drop = sayAfterFocusMoveEverywhere(said);
      const spoken = setTimeout(() => {
        pendingLead.current = null;
      }, FOCUS_SAY_DELAY_MS);
      dropOpening.current = () => {
        drop();
        clearTimeout(spoken);
      };
      return;
    }
    // The reminders keep the review up.
    if (remindersOnly && !wasRemindersOnly.current) announce(remindersOnlySaid());
    wasRemindersOnly.current = remindersOnly;
  }, [
    visible,
    remindersOnly,
    settled,
    shown,
    showLate,
    resolvedIds.size,
    announce,
    takeLead,
    allHandled,
    t,
  ]);

  // ── Deadline-section actions ────────────────────────────────────────────────

  const markCompleted = useCallback(
    async (task: Task): Promise<void> => {
      setBusy(true);
      queueFocusAfter([task.id]);
      try {
        // Completing a parent cascades to its open descendants; surface the
        // count the same way a coupled status flip does elsewhere, so a
        // screen-reader user hears that more than one task changed.
        const saved = await setTaskStatusTo(
          task,
          'completed',
          taskListById.get(task.list_id),
          tasks,
        );
        const extra = saved.length - 1;
        const base = statusAnnounce(t, 'completed', task.title);
        const sentence = await withWaiting(
          extra > 0 ? `${base} ${t('views.tasks.cascadeSuffix', { count: extra })}` : base,
          saved,
          t,
        );
        setResolvedIds((s) => new Set(s).add(task.id));
        sayDone(sentence);
        invalidateData();
      } catch (err) {
        await failed(err);
      } finally {
        setBusy(false);
      }
    },
    [sayDone, failed, invalidateData, queueFocusAfter, t, tasks, taskListById],
  );

  /**
   * Move a lapsed deadline to today, keeping the time of day.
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
   * it. Twin of the desktop dialog's action of the same name.
   */
  const deadlineToToday = useCallback(
    async (task: Task): Promise<void> => {
      setBusy(true);
      queueFocusAfter([task.id]);
      try {
        const moved = movedToToday(task);
        const planMoved = moved.scheduled_date !== task.scheduled_date;
        const saved = await updateTask(moved, { before: task, mayWait: true });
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
        await failed(err);
      } finally {
        setBusy(false);
      }
    },
    [sayDone, failed, invalidateData, queueFocusAfter, t],
  );

  const backToBacklog = useCallback(
    async (task: Task): Promise<void> => {
      setBusy(true);
      queueFocusAfter([task.id]);
      try {
        const saved = await updateTask(
          {
            ...task,
            scheduled_date: null,
            scheduled_time: null,
            deadline_date: null,
            deadline_time: null,
            status: 'open',
            completed_at: null,
          },
          { before: task, mayWait: true },
        );
        const said = t('dialogs.dayStartReview.deadlines.announceBackToBacklog', {
          title: task.title,
        });
        const sentence = await withWaiting(said, [saved], t);
        setResolvedIds((s) => new Set(s).add(task.id));
        sayDone(sentence);
        invalidateData();
      } catch (err) {
        await failed(err);
      } finally {
        setBusy(false);
      }
    },
    [sayDone, failed, invalidateData, queueFocusAfter, t],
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
      if (failure !== null) {
        sayFailed(full);
        return;
      }
      sayDone(full);
      invalidateData();
    },
    [sayDone, invalidateData, sayFailed, t],
  );

  const completeAllOverdue = useCallback(async () => {
    if (remainingOverdue.length === 0) return;
    setBusy(true);
    const ids = remainingOverdue.map((task) => task.id);
    queueFocusAfter(ids);
    try {
      const now = new Date().toISOString();
      // Bulk = a plain status flip (no cascade) — mirrors the desktop's
      // completeAllOverdue, which intentionally skips the per-row cascade here.
      // One write after the other. What landed leaves the review.
      const { landed, saved, failure } = await writeAll(
        'batch',
        remainingOverdue,
        (task) =>
          updateTask(
            {
              ...task,
              status: 'completed',
              completed_at: task.completed_at ?? now,
            },
            { before: task, mayWait: true },
          ),
        // A turn of a repeating task never waits (F11): a busy provider holds
        // back the rest of those of its account (`writeAll`).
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
  }, [laneOf, queueFocusAfter, remainingOverdue, sayBatch, t]);

  // ── Carry-over section actions ──────────────────────────────────────────────

  /** Apply a date patch to a root and, when its list cascades, its actionable
   *  descendants too. The three date buttons funnel through here; Done goes via
   *  the shared status path so the status cascade stays centralised. */
  const applyDateAction = useCallback(
    async (root: Task, newDate: string | null, announcementKey: string): Promise<void> => {
      setBusy(true);
      const followers = cascadeFor(root.list_id) ? actionableDescendants(root.id, tasks) : [];
      const targets: Task[] = [root, ...followers];
      const ids = targets.map((task) => task.id);
      const saved: Task[] = [];
      queueFocusAfter(ids, [root.id]);
      try {
        // Sequential so a first-row failure surfaces without a half-applied family.
        let advanced = false;
        for (const target of targets) {
          // What the SOURCE can actually do with "move this one to that day".
          // iOS Reminders keeps the due date as the series anchor, so writing an
          // arbitrary day to a repeating reminder simply does not stick — and it
          // used to not stick SILENTLY: this dialog said "moved to today", the
          // reminder kept its old date, and today went on showing a read-only
          // preview with no checkbox.
          const move = occurrenceMoveTarget(
            target,
            newDate,
            taskListById.get(target.list_id)?.task_capabilities
              ?.reschedule_single_occurrence ?? true,
          );
          if (move.advanced) advanced = true;
          const write = () =>
            updateTask(
              { ...target, scheduled_date: move.date },
              { before: target, mayWait: true },
            );
          // Once the row itself moved, a subtask's failure never reads as
          // "nothing was changed" (decision 277). Mirrors the desktop.
          saved.push(
            await (target === root ? write() : writeAfterLanded('subtasks', write)),
          );
        }
        // Says what HAPPENED, not what was asked for. Advancing a series is not
        // the day that was tapped, and announcing the tap would be the same lie
        // in a politer form.
        const base = advanced
          ? t('dialogs.dayStartReview.carryOver.announceAdvancedSeries')
          : t(announcementKey, { title: root.title });
        const sentence = await withWaiting(
          followers.length > 0
            ? `${base} ${t('views.tasks.cascadeSuffix', { count: followers.length })}`
            : base,
          saved,
          t,
        );
        setResolvedIds((s) => {
          const next = new Set(s);
          ids.forEach((id) => next.add(id));
          return next;
        });
        sayDone(sentence);
        invalidateData();
      } catch (err) {
        // The row itself may wait, though a subtask's save was turned away.
        const said = await checkOffErrorMessage(err, t);
        sayFailed(await withWaiting(said, saved, t, { many: true }));
      } finally {
        setBusy(false);
      }
    },
    [
      cascadeFor,
      invalidateData,
      queueFocusAfter,
      sayDone,
      sayFailed,
      t,
      taskListById,
      tasks,
    ],
  );

  const carryToToday = useCallback(
    (task: Task) =>
      applyDateAction(task, todayIsoKey(), 'dialogs.dayStartReview.carryOver.announceToday'),
    [applyDateAction],
  );
  const carryToTomorrow = useCallback(
    (task: Task) =>
      applyDateAction(task, tomorrowIsoKey(), 'dialogs.dayStartReview.carryOver.announceTomorrow'),
    [applyDateAction],
  );
  const sendToBacklog = useCallback(
    (task: Task) =>
      applyDateAction(task, null, 'dialogs.dayStartReview.carryOver.announceBacklog'),
    [applyDateAction],
  );

  /** Every visible carry-over row plus, when its list cascades, its actionable
   *  descendants — the bulk target set. The Map dedups overlapping branches. */
  const collectBulkCarryTargets = useCallback((): Task[] => {
    // One question for every coupled row, not one per row across the bridge.
    const coupled = remainingSlipped.filter((row) => cascadeFor(row.list_id));
    // Only subtasks that are mine or nobody's come along.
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
  }, [cascadeFor, meFor, remainingSlipped, tasks]);

  const bulkCarry = useCallback(
    async (newDate: string | null, announcementKey: string) => {
      if (remainingSlipped.length === 0) return;
      setBusy(true);
      const targets = collectBulkCarryTargets();
      const ids = targets.map((task) => task.id);
      queueFocusAfter(ids);
      try {
        const { landed, saved, failure } = await writeAll(
          'batch',
          targets,
          (task) =>
            updateTask({ ...task, scheduled_date: newDate }, { before: task, mayWait: true }),
          { laneOf, canWait: () => true },
        );
        await sayBatch(
          landed,
          saved,
          failure,
          t(announcementKey, { count: remainingSlipped.length }),
        );
      } finally {
        setBusy(false);
      }
    },
    [collectBulkCarryTargets, laneOf, queueFocusAfter, remainingSlipped, sayBatch, t],
  );

  const allCarryToToday = useCallback(
    () => bulkCarry(todayIsoKey(), 'dialogs.dayStartReview.carryOver.announceAllToday'),
    [bulkCarry],
  );
  const allCarryToBacklog = useCallback(
    () => bulkCarry(null, 'dialogs.dayStartReview.carryOver.announceAllBacklog'),
    [bulkCarry],
  );

  // ── Delete ───────────────────────────────────────────────────────────────────
  // The only irreversible row action (done / backlog / today / tomorrow all
  // undo), so it confirms first — same as the calendar list's task delete.
  // A recurring DEVICE reminder gets the "only this / this and all following"
  // scope choice instead of the plain confirm (the overdue turn of a repeating
  // iOS reminder lands EXACTLY here, so this surface skipping the scope made
  // the choice look unimplemented).
  const deleteTaskAction = useCallback(
    (task: Task) => {
      const plainConfirm = () =>
        Alert.alert(
          t('dialogs.dayStartReview.delete'),
          t('dialogs.dayStartReview.confirmDelete', { title: task.title }),
          [
            { text: t('dialogs.confirm.cancel'), style: 'cancel' },
            {
              text: t('dialogs.dayStartReview.delete'),
              style: 'destructive',
              onPress: () => {
                void (async () => {
                  setBusy(true);
                  queueFocusAfter([task.id]);
                  try {
                    const shown = await apiDeleteTask(task, { mayWait: true });
                    const sentence = await deletedOrWaiting(
                      t('dialogs.dayStartReview.announceDeleted', { title: task.title }),
                      shown,
                      t,
                    );
                    setResolvedIds((s) => new Set(s).add(task.id));
                    sayDone(sentence);
                    invalidateData();
                  } catch (err) {
                    await failed(err);
                  } finally {
                    setBusy(false);
                  }
                })();
              },
            },
          ],
        );
      confirmDeleteTask(
        task,
        [...taskListById.values()],
        t,
        (message) => {
          // Removed or skipped, the row leaves TODAY's review either way (a
          // skipped occurrence now lives on its next turn), so it counts as
          // resolved and focus moves on like after the plain delete.
          setBusy(false);
          queueFocusAfter([task.id]);
          setResolvedIds((s) => new Set(s).add(task.id));
          sayDone(message);
          invalidateData();
        },
        (message) => {
          setBusy(false);
          announce(t('mobile.error', { message }));
        },
        plainConfirm,
        // Raise busy the moment a scope option starts (the plain path does the
        // same inside its Alert) — otherwise the still-visible row's other
        // buttons could act on the reminder mid-delete.
        () => setBusy(true),
      );
    },
    [announce, sayDone, failed, invalidateData, queueFocusAfter, t, taskListById],
  );

  // ── Snooze ───────────────────────────────────────────────────────────────────

  const snoozeLater = useCallback(() => {
    // The pass's sentence first, in the same announcement, where the opening
    // has not said it.
    const opening = leadOnClose();
    // Reachable as the hardware-back handler even while the behaviour read is
    // still in flight (the visible "Remind me later" button only renders once
    // loaded). Don't burn a 4-hour snooze before the user saw a single row —
    // the day is already marked reviewed, so a plain close suffices.
    if (behaviour != null) {
      void snoozeDayStartReview(4);
      const snoozed = t('dialogs.dayStartReview.snoozed');
      announce(opening != null ? `${opening} ${snoozed}` : snoozed);
      // Re-plan the pre-scheduled day-start notifications so none fires into
      // the fresh snooze window (the scheduler reads the snooze end).
      refreshRemindersSoon();
    } else if (opening != null) {
      announce(opening);
    }
    onClose();
  }, [announce, behaviour, leadOnClose, onClose, t]);
  // Reminders only, read and put away: the pass's sentence, where the
  // opening has not said it.
  const acknowledge = useCallback(() => {
    const opening = leadOnClose();
    if (opening != null) announce(opening);
    onClose();
  }, [announce, leadOnClose, onClose]);

  // ── Render helpers ────────────────────────────────────────────────────────────

  const dateMeta = (task: Task, kind: 'deadline' | 'carryOver'): string | null => {
    const iso = kind === 'deadline' ? task.deadline_date : task.scheduled_date;
    if (!iso) return null;
    return t(
      kind === 'deadline'
        ? 'dialogs.dayStartReview.deadlines.dateLabel'
        : 'dialogs.dayStartReview.carryOver.dateLabel',
      { date: formatDate(iso) },
    );
  };

  const rowLabel = (task: Task, meta: string | null): string => {
    const base = `${task.title}${prioritySuffix(tr, task.priority, priorityScale)}`;
    return (meta ? `${base}, ${meta}` : base) + pendingSuffix(tr, task);
  };

  const renderRow = (
    task: Task,
    kind: 'deadline' | 'carryOver',
    actions: { label: string; primary?: boolean; destructive?: boolean; onPress: () => void }[],
  ) => {
    const meta = dateMeta(task, kind);
    const marker = priorityMarker(task.priority, priorityScale);
    return (
      <View key={task.id} style={styles.row}>
        <Text
          ref={(node) => {
            rowTags.current[task.id] = node ? (findNodeHandle(node) ?? null) : null;
          }}
          accessible
          accessibilityRole="text"
          accessibilityLabel={rowLabel(task, meta)}
          style={styles.rowTitle}
        >
          <PendingGlyph task={task} />
          {task.title}
          {marker !== '' ? (
            <Text style={styles.rowPriority} importantForAccessibility="no">
              {'  '}
              {marker}
            </Text>
          ) : null}
        </Text>
        {meta != null && (
          <Text style={styles.rowMeta} aria-hidden>
            {meta}
          </Text>
        )}
        <View style={styles.rowActions}>
          {actions.map((action) => (
            <Pressable
              key={action.label}
              accessibilityRole="button"
              accessibilityLabel={action.label}
              accessibilityState={{ disabled: busy }}
              disabled={busy}
              onPress={action.onPress}
              style={({ pressed }) => [
                styles.actionButton,
                action.primary
                  ? styles.actionPrimary
                  : action.destructive
                    ? styles.actionDestructive
                    : styles.actionGhost,
                pressed && !busy && styles.actionPressed,
                busy && styles.actionDisabled,
              ]}
            >
              <Text
                style={[
                  styles.actionText,
                  action.primary
                    ? styles.actionTextPrimary
                    : action.destructive
                      ? styles.actionTextDestructive
                      : styles.actionTextGhost,
                ]}
                importantForAccessibility="no"
              >
                {action.label}
              </Text>
            </Pressable>
          ))}
        </View>
      </View>
    );
  };

  if (notice != null) {
    const closeNotice = () => {
      setNotice(null);
      void snoozeDayStartReview(4);
      refreshRemindersSoon();
      onClose();
    };
    return (
      <Modal visible={visible} animationType="slide" onRequestClose={closeNotice}>
        <View style={[styles.screen, { paddingTop: insets.top + 12 }]}>
          <Text accessibilityRole="header" style={styles.title}>
            {t('dialogs.dayStartReview.title')}
          </Text>
          <CloseOnlyNotice
            title={t('dialogs.dayStartReview.title')}
            sentence={notice}
            onClose={closeNotice}
          />
        </View>
      </Modal>
    );
  }

  return (
    <Modal
      visible={visible}
      animationType="slide"
      onRequestClose={remindersOnly ? acknowledge : snoozeLater}
      onShow={onShown}
    >
      <View style={[styles.screen, { paddingTop: insets.top + 12 }]}>
        <Text ref={titleRef} accessibilityRole="header" style={styles.title}>
          {t('dialogs.dayStartReview.title')}
        </Text>
        <Text style={styles.hint}>
          {t(
            remindersOnly
              ? 'dialogs.dayStartReview.hintRemindersOnly'
              : 'dialogs.dayStartReview.hint',
          )}
        </Text>

        {behaviour == null || (loading && totalRemaining === 0) ? (
          <View
            style={styles.center}
            accessible
            accessibilityRole="text"
            accessibilityLabel={t('mobile.loadingLabel')}
          >
            <ActivityIndicator />
            <Text style={styles.muted}>{t('mobile.loading')}</Text>
          </View>
        ) : (
          <ScrollView
            contentContainerStyle={[styles.list, { paddingBottom: insets.bottom + 24 }]}
            keyboardShouldPersistTaps="handled"
          >
            {hasReminders && (
              <View style={styles.section}>
                <Text accessibilityRole="header" style={styles.sectionHeading}>
                  {t('dialogs.dayStartReview.reminders.heading')}
                </Text>
                {reminderGroups.map((group) =>
                  group.tasks.length === 0 ? null : (
                    <View key={group.key} style={styles.reminderGroup}>
                      <Text style={styles.reminderSummary}>{group.summary}</Text>
                      {group.tasks.map((task) => (
                        <Pressable
                          key={task.id}
                          accessibilityRole="button"
                          accessibilityLabel={`${task.title}, ${group.why(task)}${pendingSuffix(tr, task)}`}
                          onPress={() => openTaskEditor(task)}
                          style={({ pressed }) => [
                            styles.reminderRow,
                            pressed && styles.actionPressed,
                          ]}
                        >
                          <Text style={styles.reminderTaskTitle} importantForAccessibility="no">
                            <PendingGlyph task={task} />
                            {task.title}
                          </Text>
                        </Pressable>
                      ))}
                    </View>
                  ),
                )}
              </View>
            )}

            {remainingOverdue.length > 0 && (
              <View style={styles.section}>
                <Text accessibilityRole="header" style={styles.sectionHeading}>
                  {t('dialogs.dayStartReview.deadlines.heading', {
                    count: remainingOverdue.length,
                  })}
                </Text>
                {remainingOverdue.map((task) =>
                  renderRow(task, 'deadline', [
                    {
                      label: t('dialogs.dayStartReview.deadlines.actions.done'),
                      primary: true,
                      onPress: () => void markCompleted(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.deadlines.actions.today'),
                      onPress: () => void deadlineToToday(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.deadlines.actions.backlog'),
                      onPress: () => void backToBacklog(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.delete'),
                      destructive: true,
                      onPress: () => deleteTaskAction(task),
                    },
                  ]),
                )}
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={t('dialogs.dayStartReview.deadlines.bulk.allDone')}
                  accessibilityState={{ disabled: busy }}
                  disabled={busy}
                  onPress={() => void completeAllOverdue()}
                  style={({ pressed }) => [
                    styles.bulkButton,
                    pressed && !busy && styles.actionPressed,
                    busy && styles.actionDisabled,
                  ]}
                >
                  <Text style={styles.bulkText} importantForAccessibility="no">
                    {t('dialogs.dayStartReview.deadlines.bulk.allDone')}
                  </Text>
                </Pressable>
              </View>
            )}

            {remainingSlipped.length > 0 && (
              <View style={styles.section}>
                <Text accessibilityRole="header" style={styles.sectionHeading}>
                  {t('dialogs.dayStartReview.carryOver.heading', {
                    count: remainingSlipped.length,
                  })}
                </Text>
                {remainingSlipped.map((task) =>
                  renderRow(task, 'carryOver', [
                    {
                      label: t('dialogs.dayStartReview.carryOver.actions.today'),
                      primary: true,
                      onPress: () => void carryToToday(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.carryOver.actions.tomorrow'),
                      onPress: () => void carryToTomorrow(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.carryOver.actions.backlog'),
                      onPress: () => void sendToBacklog(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.carryOver.actions.done'),
                      onPress: () => void markCompleted(task),
                    },
                    {
                      label: t('dialogs.dayStartReview.delete'),
                      destructive: true,
                      onPress: () => deleteTaskAction(task),
                    },
                  ]),
                )}
                <View style={styles.bulkRow}>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('dialogs.dayStartReview.carryOver.bulk.allToday')}
                    accessibilityState={{ disabled: busy }}
                    disabled={busy}
                    onPress={() => void allCarryToToday()}
                    style={({ pressed }) => [
                      styles.bulkButton,
                      styles.bulkButtonFlex,
                      pressed && !busy && styles.actionPressed,
                      busy && styles.actionDisabled,
                    ]}
                  >
                    <Text style={styles.bulkText} importantForAccessibility="no">
                      {t('dialogs.dayStartReview.carryOver.bulk.allToday')}
                    </Text>
                  </Pressable>
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={t('dialogs.dayStartReview.carryOver.bulk.allBacklog')}
                    accessibilityState={{ disabled: busy }}
                    disabled={busy}
                    onPress={() => void allCarryToBacklog()}
                    style={({ pressed }) => [
                      styles.bulkButton,
                      styles.bulkButtonFlex,
                      pressed && !busy && styles.actionPressed,
                      busy && styles.actionDisabled,
                    ]}
                  >
                    <Text style={styles.bulkText} importantForAccessibility="no">
                      {t('dialogs.dayStartReview.carryOver.bulk.allBacklog')}
                    </Text>
                  </Pressable>
                </View>
              </View>
            )}

            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t(
                remindersOnly
                  ? 'dialogs.dayStartReview.acknowledge'
                  : 'dialogs.dayStartReview.snooze',
              )}
              onPress={remindersOnly ? acknowledge : snoozeLater}
              style={({ pressed }) => [
                styles.snoozeButton,
                remindersOnly && styles.acknowledgeButton,
                pressed && styles.actionPressed,
              ]}
            >
              <Text
                style={[styles.snoozeText, remindersOnly && styles.acknowledgeText]}
                importantForAccessibility="no"
              >
                {t(
                  remindersOnly
                    ? 'dialogs.dayStartReview.acknowledge'
                    : 'dialogs.dayStartReview.snooze',
                )}
              </Text>
            </Pressable>
          </ScrollView>
        )}
      </View>
    </Modal>
  );
}

/** Local `YYYY-MM-DD` for tomorrow — the "Tomorrow" carry-over target. */
function tomorrowIsoKey(): string {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background, paddingHorizontal: 16 },
    title: { fontSize: 24, fontWeight: '800', color: c.textPrimary },
    hint: { fontSize: 15, color: c.textSecondary, marginTop: 8, marginBottom: 8 },
    center: { alignItems: 'center', gap: 8, paddingVertical: 32 },
    muted: { fontSize: 15, color: c.textSecondary },
    list: { gap: 20, paddingTop: 8 },
    section: { gap: 10 },
    sectionHeading: { fontSize: 18, fontWeight: '700', color: c.textPrimary },
    // Read-only reminders: a count summary per group, then each task as a tap
    // target that opens its editor. Lighter chrome than the actionable rows —
    // these inform, they don't carry per-row buttons.
    reminderGroup: { gap: 6 },
    reminderSummary: { fontSize: 15, fontWeight: '600', color: c.textSecondary },
    reminderRow: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      minHeight: 44,
      justifyContent: 'center',
    },
    reminderTaskTitle: { fontSize: 16, fontWeight: '600', color: c.link },
    row: {
      gap: 8,
      padding: 14,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowTitle: { fontSize: 17, fontWeight: '600', color: c.textPrimary },
    // Neutral marker — the glyph count (! vs !!!) conveys the level; colour
    // stays neutral so "low" isn't mis-signalled as danger. The SR label spells
    // the priority out via prioritySuffix.
    rowPriority: { fontSize: 15, color: c.textSecondary, fontWeight: '700' },
    rowMeta: { fontSize: 14, color: c.textSecondary },
    rowActions: { flexDirection: 'row', flexWrap: 'wrap', gap: 8, marginTop: 4 },
    actionButton: {
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      minHeight: 44,
      justifyContent: 'center',
      alignItems: 'center',
    },
    actionPrimary: { backgroundColor: c.accent },
    actionGhost: { borderWidth: 1, borderColor: c.border, backgroundColor: c.surface },
    actionDestructive: { borderWidth: 1, borderColor: c.danger, backgroundColor: c.surface },
    actionPressed: { backgroundColor: c.surfacePressed },
    actionDisabled: { opacity: 0.5 },
    actionText: { fontSize: 15, fontWeight: '600' },
    actionTextPrimary: { color: c.textOnAccent },
    actionTextGhost: { color: c.link },
    actionTextDestructive: { color: c.danger },
    bulkRow: { flexDirection: 'row', gap: 8 },
    bulkButton: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceSubtle,
      minHeight: 44,
      justifyContent: 'center',
      alignItems: 'center',
    },
    bulkButtonFlex: { flex: 1 },
    bulkText: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    snoozeButton: {
      paddingVertical: 14,
      paddingHorizontal: 16,
      borderRadius: 10,
      alignItems: 'center',
      marginTop: 8,
    },
    snoozeText: { fontSize: 16, fontWeight: '600', color: c.link },
    // Reminders-only: OK is the modal's PRIMARY and only explicit exit, so it
    // gets a filled button instead of the borderless link styling — otherwise
    // it reads as just another link like the reminder rows above it.
    acknowledgeButton: {
      backgroundColor: c.accent,
      minHeight: 44,
      justifyContent: 'center',
    },
    acknowledgeText: { color: c.textOnAccent },
  });
