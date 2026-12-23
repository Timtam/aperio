import { useCallback, useEffect, useRef, useState } from 'react';
import { AppState } from 'react-native';

import {
  carriedCount,
  DAY_START_TAP_DATA,
  filterDeadlinePinTargets,
  planDayStart,
  reminderCount,
  shouldFireToday,
  silentCarryBatches,
  taskLane,
  todayIsoKey,
} from '@aperio/shared';
import type { Task, TaskUser } from '@aperio/shared';
import i18n from '../../i18n';

import { announceAround, whenNothingHeld } from '../a11y/speechHold';
import { getTaskById, getTasks, listTaskLists, updateTask } from '../api/client';
import { logLine } from '../api/logs';
import { navigationRef } from '../navigation/navigationRef';
import { taskOpenIn } from '../navigation/taskOpenIn';
import { dayStartPreschedulesOsNotification } from '../reminders/dayStartSchedule';
import { useAppLockLocked } from './appLockContext';
import { settleExternalCaches } from './cacheSettle';
import { notify } from './notify';
import { currentUserForList } from './currentUser';
import { readFiredDayKey, writeFiredDayKey } from './dayStartFired';
import { onDayStartReviewRequests } from './dayStartRequest';
import { isDayStartReviewSnoozed } from './dayStartSnooze';
import { whenDeviceAccessSettled } from './deviceAccessGate';
import { whenStartupSettled } from './startupGate';
import { effectiveForList, readTaskBehaviour } from './taskBehaviour';
import { useTaskStore } from './taskStoreContext';
import { writeSilentBatch, type SilentBatchDeps } from './silentTaskBatch';
import { withWaiting } from './waitingWords';

// The mobile day-start checks — the screen-reader-first twin of the desktop's
// DayStartReviewChecker (the pin, then the review). The desktop fires from a live
// minute-poller; iOS suspends background JS, so mobile runs the checks on launch
// + every foreground-resume (the same model as the reminder rescheduler), gated
// by the synced dayStartTrigger pref + a per-device per-slot fire-marker so a
// day's batch runs at most once. All best-effort + silent on failure.

/** Tasks across the given lists — the day-start pass's scope (the pin and the
 *  review) mirrors the desktop's (it reads `useTasks`, i.e. the SELECTED
 *  lists), so the checker's decision and the modal's re-derivation see the
 *  same set. */
async function loadTasksForLists(ids: string[]): Promise<Task[]> {
  const per = await Promise.all(ids.map((id) => getTasks(id).catch(() => [] as Task[])));
  return per.flat();
}

/** The lane of each task in a silent batch: its account (`writeAll`). */
async function taskLanes(): Promise<(task: Task) => string> {
  const lists = await listTaskLists().catch(() => []);
  const accountOf = new Map(lists.map((list) => [list.id, list.account_id]));
  return taskLane((listId) => accountOf.get(listId));
}

/** Whether a screen anywhere in the navigation has the task open
 *  (`taskOpenIn`), as the desktop asks its dialog frames; none before the
 *  container is ready. */
function taskOpenNow(task: Task): boolean {
  return navigationRef.isReady() && taskOpenIn(navigationRef.getRootState(), task);
}

/** The silent batches' reads and writes: the bridge, the screens, the log. */
async function silentBatchDeps(): Promise<SilentBatchDeps> {
  return {
    laneOf: await taskLanes(),
    current: (task) => getTaskById(task.id, task.list_id),
    isOpen: taskOpenNow,
    write: (task, before) => updateTask(task, { before, mayWait: true, unattended: true }),
    log: (level, line) => void logLine(level, line),
  };
}

/** The tasks of a silent batch open on a screen now. The desktop holds the
 *  whole pass while a dialog is open; the phone holds it while a task it
 *  would write is open, keeps the day's marker, and runs once the screens
 *  have closed (`useDayStartChecks`): a task skipped then would wait a day. */
function openOnScreen(what: string, targets: readonly Task[]): Task[] {
  const open = targets.filter(taskOpenNow);
  if (open.length > 0) {
    void logLine(
      'info',
      `day-start: ${what} deferred, ${open.length} task(s) open on a screen — runs when they close`,
    );
  }
  return open;
}

/** What the pin did: its sentence for the review's announcement (said only
 *  when no write failed), the tasks it waits for while a screen has them
 *  open, and whether the app lock stopped it before it wrote. */
interface PinOutcome extends StepOutcome {
  waitsFor: Task[];
  locked?: boolean;
}

/** What a silent step of the pass did: its sentence, and the tasks it saved.
 *  Some may wait; the pass says that once, for all its steps. */
interface StepOutcome {
  sentence: string | null;
  saved: Task[];
}

/** Sentences said as one announcement; `null` when there is none. */
function joinSentences(...parts: Array<string | null>): string | null {
  const said = parts.filter((part): part is string => part != null && part !== '').join(' ');
  return said === '' ? null : said;
}

/** What the pass says, with what waits of the tasks it `saved`. */
async function sayWaiting(said: string | null, saved: readonly Task[]): Promise<string | null> {
  return said === null ? null : withWaiting(said, saved, i18n.t, { many: true });
}

/** Resolve "me" per list for `tasks` (session-cached) as a sync lookup for the
 *  day-start ownership filter — only my own / unassigned tasks are offered or
 *  auto-acted-on; a colleague's task is theirs to handle (DESIGN §9.7). */
async function meForTasks(
  tasks: Task[],
): Promise<(listId: string) => TaskUser | null> {
  const ids = Array.from(new Set(tasks.map((task) => task.list_id)));
  const entries = await Promise.all(
    ids.map(async (id) => [id, await currentUserForList(id)] as const),
  );
  const map = Object.fromEntries(entries) as Record<string, TaskUser | null>;
  return (listId: string) => map[listId] ?? null;
}

/**
 * Silent "by"-deadline auto-pin: tasks whose deadline is today (and aren't
 * already scheduled for today) get pinned to today so they surface on today's
 * calendar lanes — in the SELECTED lists, as on the desktop. Gated by
 * dayStartTrigger + the 'deadlinePin' fire-marker. The marker is written
 * BEFORE applying (idempotent — a partial run isn't re-fired).
 */
async function runDeadlinePin(
  selectedIds: string[],
  invalidateData: () => void,
  /** See runDayStartReview: a "nothing to pin" verdict only burns the marker
   *  on a CONFIRMED cache settle; a capped one retries next foreground. */
  settleConfirmed: boolean,
  /** Live app-lock probe — see runDayStartReview. */
  isLocked: () => boolean,
  /** The pass's day (`todayIsoKey` once the caches settled): its plans,
   *  markers and dates, also where the pass runs past midnight. */
  todayKey: string,
): Promise<PinOutcome> {
  const none: PinOutcome = { sentence: null, saved: [], waitsFor: [] };
  const behaviour = await readTaskBehaviour();
  const fired = await readFiredDayKey('deadlinePin');
  if (!shouldFireToday(behaviour.dayStartTrigger, fired, todayKey)) return none;
  // An empty selection is a transient dip, as for the review: keep the marker.
  if (selectedIds.length === 0) return none;
  const all = await loadTasksForLists(selectedIds);
  const targets = filterDeadlinePinTargets(all, await meForTasks(all), todayKey);
  // Re-probe the app lock AFTER the loads: the runs bail at entry too, but a
  // re-lock during the settle/fan-out must not let the pin mutate + announce
  // through the cover. No marker burned yet — the unlock re-run picks it up,
  // and the review waits for it: it plans from what the pin wrote.
  if (isLocked()) {
    void logLine('info', 'day-start: pin deferred (app locked) — unlock re-runs');
    return { ...none, locked: true };
  }
  if (targets.length === 0) {
    if (!settleConfirmed) {
      void logLine(
        'info',
        `day-start: pin found nothing on an UNSETTLED cache (tasks=${all.length}) — marker kept, next foreground retries`,
      );
      return none;
    }
    await writeFiredDayKey('deadlinePin', todayKey);
    return none;
  }
  const waitsFor = openOnScreen('pin', targets);
  if (waitsFor.length > 0) return { ...none, waitsFor };
  // Mark BEFORE applying (idempotent — a partial run isn't re-fired).
  await writeFiredDayKey('deadlinePin', todayKey);
  // Pin to today; leave scheduled_time untouched ("by 14:30" ≠ "at 14:30").
  const { written, saved, failure } = await writeSilentBatch(
    'pin',
    targets,
    (task) => ({ ...task, scheduled_date: todayKey }),
    await silentBatchDeps(),
  );
  if (written.length > 0) invalidateData();
  // Said only when no write failed, as on the desktop, and with the review's
  // announcement (`runDayStartReview`): a second one would cut this one off.
  // A failure is in the log and in the list of the pending changes, which says
  // it; a task the pin could not write is still slipped when the review plans,
  // which carries it to today where its list carries silently (never to the
  // backlog), and asks about it where its list asks.
  if (failure !== null || written.length === 0) return none;
  void logLine('info', `day-start: pinned ${written.length} by-deadline task(s) to today`);
  const said = i18n.t('dialogs.deadlinePin.announce', { count: written.length });
  return { ...none, sentence: said, saved };
}

/**
 * Silent carry-over batch (one action) — the mobile twin of the desktop
 * runAutoCarryOverBatch. Shifts the scheduled_date (today or null) of every
 * target the day-start plan collected: each slipped root plus, when its list
 * couples, what it brings along. Its sentence counts the ROOTS it wrote
 * (descendants are an implementation detail; where every root was left alone,
 * what moved is counted), as the desktop does, and comes back for the review
 * to say with its own (one announcement: a second would cut the first off).
 * No visual undo-toast: mobile has no toast surface yet, and the
 * screen-reader announce — the channel that matters here — is covered.
 */
async function runAutoCarryOverBatch(
  action: 'today' | 'backlog',
  roots: readonly Task[],
  targets: Task[],
  /** The pass's day (see runDeadlinePin). */
  todayKey: string,
): Promise<StepOutcome> {
  const none: StepOutcome = { sentence: null, saved: [] };
  if (targets.length === 0) return none;
  const newDate = action === 'today' ? todayKey : null;
  const { written, saved, failure } = await writeSilentBatch(
    `carry-over to ${action}`,
    targets,
    (task) => ({ ...task, scheduled_date: newDate }),
    await silentBatchDeps(),
  );
  // Said only when no write failed, as on the desktop. The list of the pending
  // changes says a failure, which is also in the log, and the review that
  // follows reads the tasks again.
  if (failure !== null || written.length === 0) return none;
  const sentence = i18n.t(
    action === 'today'
      ? 'dialogs.dayStartReview.carryOver.autoToday'
      : 'dialogs.dayStartReview.carryOver.autoBacklog',
    { count: carriedCount(roots, written) },
  );
  return { sentence, saved };
}

/**
 * The unified day-start review gate — the mobile twin of DayStartReviewChecker.
 * Reads overdue (lapsed deadline) + slipped (lapsed scheduled day) across the
 * SELECTED lists, splits slipped rows by each list's carry-over default, runs
 * the silent batch for the today/backlog lists, and opens the review modal iff
 * there's still something to decide (an overdue row or a slipped row whose list
 * voted 'ask'). Gated by dayStartTrigger + the 'dayStartReview' fire-marker +
 * the 4-hour snooze. A snooze bail does NOT mark fired — the gate re-runs once
 * the snooze expires. It takes the pin's sentence (`lead`) into its own and
 * answers what the pass says and whether it opens the review — the pass does
 * both (`useDayStartChecks`), never through the lock cover — or, where it did
 * not run, the tasks it waits for while a screen has them open.
 */
async function runDayStartReview(
  selectedIds: string[],
  invalidateData: () => void,
  /** Whether the cache settle CONFIRMED the external caches are warm. A
   *  "nothing to review" verdict is only believed — and only burns the
   *  once-a-day marker — on a confirmed settle; on a capped one the next
   *  foreground retries instead of silencing the review for the day. */
  settleConfirmed: boolean,
  /** Live app-lock probe. The run bails at ENTRY while locked, but the
   *  settle + fan-outs above this point can span a minute — long enough to
   *  background the app and re-lock. Checked again before the marker burns;
   *  the pass checks once more before it speaks or opens the review (an RN
   *  Modal, which would present ABOVE the lock cover fully interactive). */
  isLocked: () => boolean,
  /** The pin's sentence, said with the review's own. */
  lead: string | null,
  /** What the pin saved: some may wait. */
  pinned: readonly Task[],
  /** The pass's day (see runDeadlinePin). */
  todayKey: string,
): Promise<ReviewOutcome> {
  const quiet: ReviewOutcome = { ran: false, said: null, opens: false, waitsFor: [] };
  const behaviour = await readTaskBehaviour();
  const fired = await readFiredDayKey('dayStartReview');
  if (!shouldFireToday(behaviour.dayStartTrigger, fired, todayKey)) return quiet;
  // Snooze respects the user's "remind me later" choice. Do NOT mark fired —
  // the next eligible tick should run the gate once the snooze expires. NB: this
  // bail also defers the day's TASK REMINDERS (announcement + notification +
  // modal) — they're computed below this gate, so a snooze suppresses them too,
  // and they re-surface together with the review once the snooze expires.
  if (await isDayStartReviewSnoozed()) return quiet;
  if (selectedIds.length === 0) {
    // An empty selection is USUALLY a transient dip — a shrunken catalog read
    // mid-refresh trims the reconciled selection until the lists reappear —
    // not "this user has no lists". Burning the marker here silenced the
    // review for the WHOLE day at exactly the moment the data was at its
    // worst. Keep the marker and let the next foreground retry; a genuinely
    // list-less user pays one cheap re-check per foreground.
    void logLine(
      'info',
      'day-start: review skipped (empty selection) — marker kept, next foreground retries',
    );
    return quiet;
  }

  const all = await loadTasksForLists(selectedIds);
  const meFor = await meForTasks(all);

  // ── Day-start TASK REMINDERS ────────────────────────────────────────────
  // Three read-only nudges, each gated by its own toggle, sharing this same
  // 'dayStartReview' fire-marker so they surface once a day with the review.
  // Built by the core's day-start plan, so a task lands in exactly ONE
  // group (due-today > planned-today > countdown) and the spoken count, the OS
  // notification, and the modal's rendered rows all agree. The predicates skip
  // settled tasks, project parents, and other-user tasks (via `meFor`).
  const plan = planDayStart(
    all,
    {
      reminders: {
        remindUntimedToday: behaviour.remindUntimedToday,
        remindDeadlineArrived: behaviour.remindDeadlineArrived,
        remindDeadlineCountdown: behaviour.remindDeadlineCountdown,
        deadlineCountdownDays: behaviour.deadlineCountdownDays,
      },
      // Slipped rows split by each list's carry-over default: 'today' /
      // 'backlog' run silently, 'ask' surfaces in the modal. A mix produces a
      // hybrid.
      listSettings: (listId) => effectiveForList(behaviour, listId),
      meFor,
    },
    todayKey,
  );
  const { overdue, askRows, todayTargets, backlogTargets } = plan;
  const reminders = plan.reminders;
  const reminderTotal = reminderCount(reminders);

  // Late lock re-probe: a re-lock during the settle/fan-out must not burn the
  // marker, speak task details through the cover, or present the review Modal
  // above it. Nothing surfaced yet — the unlock effect re-runs the whole pass.
  if (isLocked()) {
    void logLine('info', 'day-start: review deferred (app locked) — unlock re-runs');
    return quiet;
  }

  // ── The decision, and the ONLY honest places to burn the day marker ──────
  // `surfaced` opens the modal; `autoTargets` acts silently — also a task due
  // today below a row sent to the backlog, which goes to today with no row of
  // its own (`cal_core::day_start::plan`). A day with neither
  // is only BELIEVED (and marked done) when the settle confirmed the caches
  // were warm — a zero verdict on cold/partial data used to burn the marker
  // and silence the review for the whole day, which is exactly the failure
  // a screen-reader user cannot see happening.
  const surfaced = plan.surfaced;
  const autoTargets = todayTargets.length + backlogTargets.length;
  if (surfaced + autoTargets === 0) {
    if (!settleConfirmed) {
      void logLine(
        'info',
        `day-start: review found nothing on an UNSETTLED cache (tasks=${all.length}, selection=${selectedIds.length}) — marker kept, next foreground retries`,
      );
      return quiet;
    }
    await writeFiredDayKey('dayStartReview', todayKey);
    void logLine(
      'info',
      `day-start: review found nothing (tasks=${all.length}, selection=${selectedIds.length}) — day marked done`,
    );
    return quiet;
  }
  const waitsFor = openOnScreen('review', [...todayTargets, ...backlogTargets]);
  if (waitsFor.length > 0) return { ...quiet, waitsFor };
  // Something to say or to do: mark the day BEFORE announcing/acting, so a
  // partial failure below can't replay the silent batch or the announcements
  // on the next foreground.
  await writeFiredDayKey('dayStartReview', todayKey);

  // Coalesce the pin's sentence, the per-group lines and each silent batch's
  // sentence into ONE polite live announcement, said once the batches are
  // done: back-to-back `announceForAccessibility` calls would each interrupt
  // the previous, so a screen-reader user would only ever hear the last one.
  // Joined they read as a single utterance — said by the review with its own
  // first one where the pass opens it (`DayStartReviewModal`'s `lead`).
  const reminderParts: string[] = [];
  if (reminders.untimed.length > 0) {
    reminderParts.push(
      i18n.t('dialogs.dayStartReview.reminders.untimedToday', {
        count: reminders.untimed.length,
      }),
    );
  }
  if (reminders.dueToday.length > 0) {
    reminderParts.push(
      i18n.t('dialogs.dayStartReview.reminders.deadlineArrived', {
        count: reminders.dueToday.length,
      }),
    );
  }
  if (reminders.countdown.length > 0) {
    // Summary only — the per-task remaining days (1..window) differ, so the
    // spoken roll-up stays generic ("N tasks with an upcoming deadline").
    reminderParts.push(
      i18n.t('dialogs.dayStartReview.reminders.countdown', {
        count: reminders.countdown.length,
      }),
    );
  }
  if (surfaced > 0 && !dayStartPreschedulesOsNotification(behaviour.dayStartTrigger)) {
    // One combined OS notification for the "you're not looking at Aperio"
    // reach — but ONLY for the modes the reminder scheduler does NOT
    // pre-schedule ('app-start' / the '00:00' default). For an explicit
    // morning HH:MM the ahead-of-time OS notification already fired at the
    // trigger instant; posting another here would double-notify minutes
    // apart. The live announcement above (the assistive-tech channel) and the
    // review modal always run regardless. The count is `surfaced` — the same
    // sum that opens the dialog — so the notification never claims fewer
    // tasks than the review it points at.
    void notify(
      i18n.t('dialogs.dayStartReview.reminders.notificationTitle'),
      i18n.t('dialogs.dayStartReview.reminders.notificationBody', { count: surfaced }),
      'day-start reminders notification',
      // A tap opens the review, as on the pre-scheduled one.
      DAY_START_TAP_DATA,
    );
  }

  // A batch runs when it has something to write (`silentCarryBatches`).
  const carried: string[] = [];
  const saved = [...pinned];
  for (const batch of silentCarryBatches(plan)) {
    const done = await runAutoCarryOverBatch(
      batch.action,
      batch.roots,
      batch.targets,
      todayKey,
    );
    if (done.sentence !== null) carried.push(done.sentence);
    saved.push(...done.saved);
  }
  if (autoTargets > 0) invalidateData();
  // The reminder lines are the review's group summaries, with no stop of
  // their own: closed here as a sentence, or the next one runs on.
  const reminderSentence = reminderParts.length > 0 ? `${reminderParts.join('. ')}.` : null;
  const said = await sayWaiting(joinSentences(lead, reminderSentence, ...carried), saved);

  void logLine(
    'info',
    `day-start: review tasks=${all.length} overdue=${overdue.length} ask=${askRows.length} auto=${autoTargets} reminders=${reminderTotal} -> ${surfaced > 0 ? 'open modal' : 'silent batch only'}`,
  );

  // Open the modal iff there's still a decision to make OR a reminder to show
  // (the reminders section is informational but still a reason to surface the
  // modal).
  return { ran: true, said, opens: surfaced > 0, waitsFor: [] };
}

/** What the review did: whether it ran (and took the pin's sentence into
 *  `said`), whether it opens the modal, and the tasks it waits for while a
 *  screen has them open. */
interface ReviewOutcome {
  ran: boolean;
  said: string | null;
  opens: boolean;
  waitsFor: Task[];
}

// One run at a time across launch + the foreground listener.
let inFlight = false;

// `settleExternalCaches` moved to ./cacheSettle — the reminder scheduler's
// launch pass needs the identical wait, and two copies of a timing-sensitive
// primitive would drift.

/**
 * Mount once inside the TaskStore provider: run the day-start checks on launch
 * (once the catalog + selection have hydrated) + every foreground-resume (the
 * latter catches a date rollover while away). Returns the review-modal state so
 * the mounting component can render the modal — the modal must overlay any tab,
 * and the checker lives above the navigator, so a navigation screen would be the
 * wrong tool; an app-level modal driven by this flag is the fit.
 */
export function useDayStartChecks(): {
  reviewOpen: boolean;
  closeReview: () => void;
  /** The review was opened by a tap on its notification. */
  reviewRequested: boolean;
  /** What the morning's pass did before it opened the review, for the
   *  review to say with its own first announcement. */
  reviewLead: string | null;
} {
  const { invalidateData, selectedTaskListIds, taskListsLoading, refreshTaskLists } =
    useTaskStore();
  const [reviewOpen, setReviewOpen] = useState(false);

  // The AppState listener registers once; it reads the live selection +
  // catalog-loading state through refs so it never needs re-subscribing when
  // either changes.
  const selectionRef = useRef(selectedTaskListIds);
  selectionRef.current = selectedTaskListIds;
  const loadingRef = useRef(taskListsLoading);
  loadingRef.current = taskListsLoading;
  // While the app lock covers the app, the checks HOLD: the review is an RN
  // Modal, which would present ABOVE the lock cover fully interactive, and
  // even the spoken announcements would read task details through the lock.
  // The unlock flips this false and the effect below runs the deferred pass.
  const appLocked = useAppLockLocked();
  const appLockedRef = useRef(appLocked);
  appLockedRef.current = appLocked;

  const [reviewRequested, setReviewRequested] = useState(false);
  const [reviewLead, setReviewLead] = useState<string | null>(null);
  // Bump the data version first so the modal's own `useTasks` re-reads from
  // the bridge rather than a possibly-stale warm cache — the pass read the
  // bridge directly (a separate fan-out), so this keeps the modal
  // authoritative over what it acts on and makes its loading-guard meaningful.
  //
  // Where the review is open already (left open overnight, a tap meanwhile),
  // it said its opening long ago: the sentence is said here instead, and a
  // lead it has not said yet stays.
  const reviewOpenNow = useRef(false);
  const openReview = useCallback(
    (lead: string | null) => {
      if (reviewOpenNow.current) {
        if (lead != null) announceAround(lead);
        return;
      }
      reviewOpenNow.current = true;
      invalidateData();
      setReviewLead(lead);
      setReviewOpen(true);
    },
    [invalidateData],
  );
  // The tasks the pass waits for: open on a screen when it would have written
  // them. Once none is open any more, the pass runs (the effect below).
  const waitingFor = useRef<Task[]>([]);
  const closeReview = useCallback(() => {
    reviewOpenNow.current = false;
    setReviewOpen(false);
    setReviewRequested(false);
    setReviewLead(null);
  }, []);

  // A tap on the day-start notification (`ReminderTapRouter`) asks for the
  // review; `openAfterPass` makes today's pass open it when it ends.
  const [requested, setRequested] = useState(false);
  const openAfterPass = useRef(false);
  // That tap was told the pass waits for an open task (`tapWaitsTask`): once.
  const tapToldWait = useRef(false);
  const openRequested = useCallback(
    (lead: string | null = null) => {
      setReviewRequested(true);
      openReview(lead);
    },
    [openReview],
  );
  // What a pass had still to say and open when it ended under the lock cover
  // or before the store had hydrated: the pass that follows (the unlock's,
  // the catalog-ready one's) says it with its own, and opens the review —
  // the same day only: a later day's pass has its own to say.
  const held = useRef<{ say: string | null; opens: boolean; day: string }>({
    say: null,
    opens: false,
    day: '',
  });

  const runInner = useCallback(() => {
    void (async () => {
      if (inFlight) return;
      if (appLockedRef.current) return;
      // A pass waits for tasks open on a screen: it runs once they close
      // (the navigation listener below), not again on each foreground or
      // unlock meanwhile.
      if (waitingFor.current.some(taskOpenNow)) return;
      waitingFor.current = [];
      inFlight = true;
      // What this pass says, and whether it opens the review: first what an
      // earlier one held back today.
      let passDay = todayIsoKey();
      const heldToday = held.current.day === passDay;
      let say = heldToday ? held.current.say : null;
      let opens = heldToday && held.current.opens;
      held.current = { say: null, opens: false, day: passDay };
      // The pass stopped before it ran, the store still hydrating: what it
      // has goes to the pass that follows, a tap's opening too.
      let later = false;
      try {
        // A cheap marker precheck FIRST, so the settle below (which kicks a
        // warm pass) only ever runs when a day-start slot is actually still
        // due — not on every foreground-resume all day long.
        const behaviour = await readTaskBehaviour();
        const todayKey = passDay;
        const pinDue = shouldFireToday(
          behaviour.dayStartTrigger,
          await readFiredDayKey('deadlinePin'),
          todayKey,
        );
        const reviewDue =
          shouldFireToday(
            behaviour.dayStartTrigger,
            await readFiredDayKey('dayStartReview'),
            todayKey,
          ) &&
          // A snoozed review would bail inside runDayStartReview anyway (without
          // marking fired); checking here keeps a snoozed morning from kicking a
          // full warm pass on every foreground-resume for nothing.
          !(await isDayStartReviewSnoozed());
        if (!pinDue && !reviewDue) return;
        // The start check may be asking the OS for the device calendars right
        // now: the review must not open under that alert, nor judge the frozen
        // cache a grant is about to replace (decision 166).
        await whenDeviceAccessSettled();
        // The settle below takes a couple of seconds at best and a slow-network
        // morning at worst — say so, politely, or the review modal's focus grab
        // lands mid-task for a screen-reader user with no warning that anything
        // was still pending.
        announceAround(i18n.t('dialogs.dayStartReview.checking'));
        // Warm every registered external account (unforced) and wait it out,
        // so the cache-only reads below see today's data — see
        // settleExternalCaches for why waiting on an ALREADY-running pass is
        // not enough. Then re-read the catalog: the pass may have surfaced
        // lists (a cold device-reminders account) that the launch read
        // missed, and the reconciler must adopt them into the selection
        // before the review decides what today holds.
        const settleStart = Date.now();
        const settle = await settleExternalCaches();
        await refreshTaskLists().catch(() => {});
        // The reconciled selection lands via setState; yield one macrotask so
        // the provider commits and `selectionRef` reflects it. (React flushes
        // batched updates in a microtask — a timer runs strictly after.)
        await new Promise((resolve) => setTimeout(resolve, 0));
        void logLine(
          'info',
          `day-start: due (pin=${pinDue} review=${reviewDue}), settle ${settle} in ${
            Date.now() - settleStart
          }ms, selection=${selectionRef.current.size}`,
        );
        const confirmed = settle === 'confirmed';
        const isLocked = () => appLockedRef.current;
        // The pin and the review read the SELECTED lists, so they wait for
        // the store to hydrate (an empty pre-hydration selection would mark
        // the day fired with nothing to do). The catalog-ready effect below
        // re-runs us then.
        if (loadingRef.current) {
          void logLine(
            'info',
            'day-start: catalog still hydrating — pass deferred to the catalog-ready effect',
          );
          later = true;
          return;
        }
        // The pass runs as one day: the one it is once the caches have
        // settled, which can take minutes. Its plans, writes and markers are
        // all on it, also where its writes then run past midnight, and each
        // run checks again that its slot is due on it. What an earlier pass
        // held back stays with its own day.
        const settledDay = todayIsoKey();
        if (settledDay !== passDay) {
          passDay = settledDay;
          say = null;
          opens = false;
        }
        const pin = await runDeadlinePin(
          [...selectionRef.current],
          invalidateData,
          confirmed,
          isLocked,
          passDay,
        );
        // The lock came down while the pin read: the review waits for it too,
        // as it plans from what the pin writes.
        if (pin.locked === true) return;
        say = joinSentences(say, pin.sentence);
        // A task the pin would write is open on a screen: the whole pass
        // waits, the review too, as the desktop's waits for a dialog. The
        // pin's sentence is said now, on its own.
        if (pin.waitsFor.length > 0) {
          say = await sayWaiting(say, pin.saved);
          waitingFor.current = pin.waitsFor;
          return;
        }
        const review = await runDayStartReview(
          [...selectionRef.current],
          invalidateData,
          confirmed,
          isLocked,
          say,
          pin.saved,
          passDay,
        );
        waitingFor.current = review.waitsFor;
        // The review took the pin's sentence into its own. Where it did not
        // run, or waits for a screen, the pin's is said on its own.
        if (review.ran) {
          say = review.said;
          opens = opens || review.opens;
        } else {
          say = await sayWaiting(say, pin.saved);
        }
      } catch (err) {
        // Best-effort — a bridge hiccup must never crash launch/foreground.
        // But leave a trace: this catch used to swallow the whole morning
        // without a word, which made "the dialog just never came" undiagnosable.
        void logLine(
          'warn',
          `day-start: run failed: ${err instanceof Error ? err.message : String(err)}`,
        );
      } finally {
        // What became of your waiting changes is said only once: the review's
        // focus would cut it off. Only where the review opens now: a pass that
        // stopped early must not hold up the run that goes on with it.
        const stopped = later || appLockedRef.current || waitingFor.current.length > 0;
        if (!stopped && (opens || openAfterPass.current)) await whenNothingHeld();
        inFlight = false;
        if (later || appLockedRef.current) {
          // Never through the lock cover: the review is an RN Modal, which
          // would present ABOVE it fully interactive, and the sentence would
          // read task details through it. The unlock runs the pass again, and
          // a tap's opening (`openAfterPass`) waits for it.
          held.current = { say, opens, day: passDay };
        } else {
          // A tap asked for the review while this pass was due or running:
          // it opens now, after the pass has settled, carried and spoken — or,
          // where the pass waits for tasks open on a screen, once it has run.
          // Then the tap is told so, with the pass's sentence: a second
          // announcement would cut the first off.
          const waits = waitingFor.current.length > 0;
          const tapped = openAfterPass.current && !waits;
          if (tapped) openAfterPass.current = false;
          if (openAfterPass.current && waits && !tapToldWait.current) {
            tapToldWait.current = true;
            say = joinSentences(say, i18n.t('dialogs.dayStartReview.tapWaitsTask'));
          }
          if (tapped) openRequested(say);
          else if (opens) openReview(say);
          else if (say != null) announceAround(say);
        }
      }
    })();
  }, [invalidateData, openReview, openRequested, refreshTaskLists]);

  const run = useCallback(() => {
    // Startup-gated: the deadline-pin + review passes fan out over every
    // list, and at launch that competed with the visible screen's first
    // reads. Pre-gate triggers coalesce into one
    // deferred run (the fire-markers make repeats no-ops anyway); once the
    // gate is open this is a plain pass-through (foreground resumes).
    // The cache-settle wait lives INSIDE runInner, after its marker
    // precheck, so it costs a warm kick only while a day-start slot is due.
    whenStartupSettled('dayStart', runInner);
  }, [runInner]);

  // The tap opens the review — also when today's pass has run or a snooze
  // holds, because the user asked. But while today's pass is still due, or
  // running, it waits for the pass: the pass settles the caches, carries the
  // slipped rows silently and speaks first, and a review opened before it
  // would show rows about to move under the focus and hear the pass talk over
  // it. Held, like every pass here, while the lock covers the app.
  useEffect(
    () =>
      onDayStartReviewRequests({
        open: () => {
          // A pass running now takes the tap at once: its end opens the
          // review with its sentence. Recorded here, not in an effect a pass
          // may end before.
          if (inFlight) {
            openAfterPass.current = true;
            tapToldWait.current = false;
            return;
          }
          setRequested(true);
        },
        close: closeReview,
      }),
    [closeReview],
  );
  useEffect(() => {
    if (!requested || appLocked) return;
    setRequested(false);
    // A pass that started since the tap opens the review when it ends, with
    // its own sentence: recorded before any read, or a pass ending meanwhile
    // would speak alone.
    if (inFlight) {
      openAfterPass.current = true;
      tapToldWait.current = false;
      return;
    }
    void (async () => {
      const behaviour = await readTaskBehaviour();
      const due =
        shouldFireToday(
          behaviour.dayStartTrigger,
          await readFiredDayKey('dayStartReview'),
          todayIsoKey(),
        ) && !(await isDayStartReviewSnoozed());
      // A pass waiting for an open task (the pin's, say) holds the tap too,
      // also where the review is marked already.
      if (inFlight || due || waitingFor.current.length > 0) {
        openAfterPass.current = true;
        // The pass waits for a task open on a screen: say so, as the desktop
        // does for an open dialog. The review opens once the pass has run.
        // A pass that finds one open only now says so when it ends.
        tapToldWait.current = waitingFor.current.some(taskOpenNow);
        if (tapToldWait.current) {
          announceAround(i18n.t('dialogs.dayStartReview.tapWaitsTask'));
        }
        run();
        return;
      }
      openRequested();
    })().catch(() => openRequested());
  }, [requested, appLocked, openRequested, run]);

  // Launch + catalog-ready: fire once the task-list catalog + selection have
  // hydrated (taskListsLoading flips false). Re-firing here is harmless — the
  // inFlight guard + the fire-marker make repeat runs no-ops.
  useEffect(() => {
    if (taskListsLoading) return;
    run();
  }, [taskListsLoading, run]);

  // Foreground-resume: catches a date rollover (or a snooze expiry) while away.
  useEffect(() => {
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'active') run();
    });
    return () => sub.remove();
  }, [run]);

  // Unlock: the passes above bailed while the app lock was up — run the
  // morning's checks now that someone proved they may see them.
  useEffect(() => {
    if (!appLocked) run();
  }, [appLocked, run]);

  // A pass waited for tasks open on a screen: it runs once none of them is
  // open any more.
  useEffect(
    () =>
      navigationRef.addListener('state', () => {
        if (waitingFor.current.length === 0) return;
        if (waitingFor.current.some(taskOpenNow)) return;
        waitingFor.current = [];
        run();
      }),
    [run],
  );

  return { reviewOpen, closeReview, reviewRequested, reviewLead };
}
