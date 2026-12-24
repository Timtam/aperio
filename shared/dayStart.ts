// The day-start rules — this surface's door into `cal_core::day_start`.
//
// Which tasks are overdue, which slipped, which get pinned to today, which are
// reminded and in which group, how many days remain to a deadline, what "move
// to today" does to a task's dates, and whether a day-start checker fires now:
// that decision lives in the core now, and both surfaces ask it every morning —
// the desktop checkers and review dialog, the mobile checks and modal, and the
// mobile scheduler that asks about future days ahead of time. What stays here
// is the shell: the clock (today's key and the local time — the core reads
// none), building the question from what a caller holds (a user is its id; a
// list's identity and coupling are asked once per list), and laying the
// answer — positions — back over the caller's own task objects. No platform
// deps: storage and timers live in the platform layer.
//
// Pinned by `crates/cal-core/tests/fixtures/dayStart.json`, measured from the
// TypeScript this replaced; `dayStart.contract.test.ts` replays it through
// this door (all but four sections, which have no shell here and only the
// core reads), and the core's own contract test reads the same file.

import { todayIsoKey } from './taskDay';
import { isLeaving } from './taskSave';
import type {
  CarryOverDefault,
  DayStartIdentity,
  DayStartMoved,
  DayStartPlanWire,
  DayStartQuestion,
  DayStartReminderGroups,
  DayStartReminderSettings,
  DayStartTask,
  Task,
  TaskUser,
} from './types';

// ─────────────────────────────── The door ───────────────────────────────────

/** This surface's door into `cal_core::day_start`: one question, one answer. */
export interface DayStartRules {
  dayStartJson(inputJson: string): string;
}

let installedRules: DayStartRules | null = null;

/** Bind this surface's door into the core. */
export function installDayStartRules(rules: DayStartRules): void {
  installedRules = rules;
}

function ask<T>(question: DayStartQuestion): T {
  if (installedRules === null) {
    // Loud, not a local fallback. A fallback here would be the copy all over
    // again, and its failure is one nobody reports: a morning that offers
    // different tasks on the phone and on the desktop.
    throw new Error(
      'day-start rules used before installDayStartRules() — the surface must ' +
        'bind its door into cal_core::day_start at startup',
    );
  }
  return JSON.parse(installedRules.dayStartJson(JSON.stringify(question))) as T;
}

/** What the rules read of each task. A user is its id. */
function wire(tasks: Task[]): DayStartTask[] {
  return tasks.map((t) => ({
    id: t.id,
    list_id: t.list_id,
    status: t.status,
    parent_id: t.parent_id ?? null,
    scheduled_date: t.scheduled_date ?? null,
    scheduled_time: t.scheduled_time ?? null,
    deadline_date: t.deadline_date ?? null,
    deadline_reminder_days: t.deadline_reminder_days ?? null,
    assignees: t.assignees.map((a) => a.id),
    pending: t.pending ?? null,
  }));
}

/** The lists the tasks live in, each once, in first-seen order. */
function listsOf(tasks: Task[]): string[] {
  return [...new Set(tasks.map((t) => t.list_id))];
}

/** The account's own id per list; no `meFor`, no identities — nothing filtered. */
function identities(
  tasks: Task[],
  meFor: ((listId: string) => TaskUser | null) | undefined,
): DayStartIdentity[] {
  if (!meFor) return [];
  return listsOf(tasks).map((list_id) => ({ list_id, me: meFor(list_id)?.id ?? null }));
}

/** A window as the wire can carry it: `NaN` and the infinities are no window. */
function windowOf(days: number): number | null {
  return Number.isFinite(days) ? days : null;
}

function pick(tasks: Task[], positions: number[]): Task[] {
  return positions.map((i) => tasks[i]);
}

// ─────────────────────────────── The rules ──────────────────────────────────

/**
 * "Overdue" = a `deadline_date` strictly before the day AND not already
 * completed/cancelled. `scheduled_date` alone doesn't count — that's a planning
 * hint, not a missed commitment. A "project" parent (still has open subtasks)
 * is managed via its subtasks and returns here once they're all settled; a task
 * owned by a concrete OTHER user is someone else's to handle.
 */
export function filterOverdue(
  tasks: Task[],
  meFor?: (listId: string) => TaskUser | null,
  // The anchor day, like the reminder selectors carry it: the mobile
  // scheduler pre-computes FUTURE days' counts for ahead-of-time OS
  // notifications. Defaults to today — the live checkers pass nothing.
  dayKey: string = todayIsoKey(),
): Task[] {
  return pick(
    tasks,
    ask<number[]>({
      rule: 'overdue',
      tasks: wire(tasks),
      today: dayKey,
      identities: identities(tasks, meFor),
    }),
  );
}

/**
 * Tasks with a `scheduled_date` strictly before the day, still actionable
 * (`open` / `in_progress`), and NOT already in the overdue list (the deadline
 * is the bigger lever, shown in that section — and because that section's own
 * "today" answer, {@link movedToToday}, carries a lapsed plan along, the task
 * is fully settled there rather than half-answered in two places). When
 * `cascadeEnabledFor` is given, a slipped task in a cascading list is hidden if
 * an ancestor is also slipped (the user decides at the subtree root); only the
 * task's own list is asked. Omitted ⇒ cascade off for all.
 */
export function filterCarriedOver(
  tasks: Task[],
  options?: {
    cascadeEnabledFor?: (listId: string) => boolean;
    meFor?: (listId: string) => TaskUser | null;
  },
  /** Anchor day — see {@link filterOverdue}. */
  dayKey: string = todayIsoKey(),
): Task[] {
  const cascadeFor = options?.cascadeEnabledFor;
  return pick(
    tasks,
    ask<number[]>({
      rule: 'carried_over',
      tasks: wire(tasks),
      today: dayKey,
      identities: identities(tasks, options?.meFor),
      coupled_lists: cascadeFor ? listsOf(tasks).filter((listId) => cascadeFor(listId)) : [],
    }),
  );
}

/**
 * Walk all descendants of `rootId` and collect the ones still actionable
 * (`open` / `in_progress`) — for a parent-row verdict that should drag its open
 * children along while leaving settled (completed/cancelled) ones untouched.
 */
export function actionableDescendants(rootId: string, tasks: Task[]): Task[] {
  return pick(
    tasks,
    ask<number[]>({ rule: 'actionable_descendants', tasks: wire(tasks), root_id: rootId }),
  );
}

/**
 * {@link actionableDescendants} for several roots, in the order given — for the
 * carry-over batches, which need it for every slipped root. One question for
 * all of them: a question per root sent every task across the door each time,
 * which made a large batch hundreds of times slower than the walk it replaced.
 * No roots, no crossing. With `meFor`, only the tasks that are mine or
 * nobody's come along, as in every other day-start rule; the bulk carry-over
 * buttons pass it.
 */
export function actionableDescendantsOf(
  rootIds: string[],
  tasks: Task[],
  meFor?: (listId: string) => TaskUser | null,
): Task[][] {
  if (rootIds.length === 0) return [];
  const below = ask<number[][]>({
    rule: 'actionable_descendants_of',
    tasks: wire(tasks),
    root_ids: rootIds,
    identities: identities(tasks, meFor),
  });
  return below.map((positions) => pick(tasks, positions));
}

/**
 * The task as it stands after "move the lapsed deadline to today".
 *
 * Shared because the rule is the interesting part and both platforms have to
 * obey the same one — the desktop dialog and the mobile modal each own their
 * own write, and a rule that lives in two places is a rule that ends up
 * applied in one.
 *
 * The TIME stays. A deadline of 14:00 that slipped is still a 14:00 deadline;
 * clearing it would silently turn a commitment into "sometime today", which is
 * not what the user wrote and not what they asked for.
 *
 * A PLAN that also lapsed comes along: `filterCarriedOver` deliberately skips
 * anything the deadline section already shows, so a task whose deadline AND
 * plan lapsed never reaches the carry-over section, and answering "today" must
 * not leave the plan stranded in the past. A plan that is already today, or
 * still ahead, is the user's own arrangement and stays untouched.
 */
export function movedToToday<
  T extends {
    deadline_date?: string | null;
    scheduled_date?: string | null;
  },
>(task: T): T {
  const moved = ask<DayStartMoved>({
    rule: 'moved_to_today',
    today: todayIsoKey(),
    scheduled_date: task.scheduled_date ?? null,
  });
  return {
    ...task,
    deadline_date: moved.deadline_date,
    ...(moved.scheduled_date === undefined ? {} : { scheduled_date: moved.scheduled_date }),
  };
}

/**
 * Open / in_progress tasks whose `deadline_date` is today and that aren't
 * already pinned to today (`scheduled_date !== today`) — the silent
 * "by"-deadline auto-pin. The scheduled-date check keeps the batch idempotent
 * across re-launches inside the same calendar day. Never a project parent (its
 * subtasks carry the day plan), never a task owned by a concrete OTHER user.
 * `dayKey` is the day a morning's pass runs as (one day for all of it).
 */
export function filterDeadlinePinTargets(
  tasks: Task[],
  meFor?: (listId: string) => TaskUser | null,
  dayKey: string = todayIsoKey(),
): Task[] {
  return pick(
    tasks,
    ask<number[]>({
      rule: 'deadline_pin_targets',
      tasks: wire(tasks),
      today: dayKey,
      identities: identities(tasks, meFor),
    }),
  );
}

/** One day, however an empty one is spelled (`null`, absent, `''`). */
export function sameTaskDay(a: string | null | undefined, b: string | null | undefined): boolean {
  return (a || null) === (b || null);
}

/**
 * Whether a task still stands as a silent day-start batch (the carry-over,
 * the deadline pin) planned it: the same day, deadline and status. The batch
 * writes one task after the other, so a write can go out long after the plan;
 * a day the user set, a task completed, deleted or a deadline moved meanwhile
 * is the user's, and the batch leaves that task alone: a deletion that waits
 * would be taken back. Desktop and phone ask this before each write.
 */
export function standsAsPlanned(now: Task, planned: Task): boolean {
  return (
    sameTaskDay(now.scheduled_date, planned.scheduled_date) &&
    sameTaskDay(now.deadline_date, planned.deadline_date) &&
    now.status === planned.status &&
    !isLeaving(now)
  );
}

/**
 * What a silent carry-over announces: how many of its slipped rows (`roots`)
 * it wrote — what each brought along is not counted, and a row it left alone
 * was not carried. Where it left every row alone but wrote what one brought
 * along, those tasks are what moved, and they are counted.
 */
export function carriedCount(roots: readonly Task[], written: readonly Task[]): number {
  const rootsWritten = roots.filter((root) => written.includes(root)).length;
  return rootsWritten > 0 ? rootsWritten : written.length;
}

// ── Day-start TASK REMINDERS ────────────────────────────────────────────────
// Three reminders surfaced at the day-start trigger (alongside carry-over /
// deadline-pin), each gated by its own Settings toggle. Same structural rules as
// the other selectors: skip settled tasks, suppress "project" parents (their
// open subtasks are the real units), and never remind about a task owned by a
// concrete OTHER user.

/** Whole calendar days from `fromDayKey` (default: today) until
 *  `task.deadline_date`: 0 = that day, negative = past, null = no deadline, or
 *  a key that is not a `YYYY-MM-DD` day — refused rather than answered with a
 *  confident wrong number. Drives the countdown WINDOW check + the per-task
 *  "in N days" label. The anchor parameter lets the mobile scheduler pre-compute
 *  FUTURE days' reminder groups for ahead-of-time OS notifications. */
export function daysUntilDeadline(
  task: Task,
  fromDayKey: string = todayIsoKey(),
): number | null {
  return ask<number | null>({
    rule: 'days_until_deadline',
    deadline_date: task.deadline_date ?? null,
    from: fromDayKey,
  });
}

/** The four Settings → Tasks reminder knobs (synced). */
export interface ReminderSettings {
  remindUntimedToday: boolean;
  remindDeadlineArrived: boolean;
  remindDeadlineCountdown: boolean;
  deadlineCountdownDays: number;
}

/** The three reminder groups, DE-DUPLICATED by task id. */
export interface ReminderGroups {
  /**
   * Planned for the day with no time of day (a timed task already shows on the
   * timeline), and not already due today.
   */
  untimed: Task[];
  /** The deadline is the day — whether or not the task is also planned for it. */
  dueToday: Task[];
  /**
   * The deadline is between one and the window's days away, inclusive — so a
   * window of 3 reminds three, two and one day before. A task's own
   * `deadline_reminder_days` wins when finite and at least 1; otherwise the
   * global `deadlineCountdownDays`. Not already in another group.
   */
  countdown: Task[];
}

/**
 * Build the three reminder groups for the day-start fire, each gated by its
 * toggle and DE-DUPLICATED so a task surfaces in exactly ONE group (and is
 * counted once). Priority: due-today > planned-today > countdown — a task the
 * deadline-pin just pinned to today (so it is both due and planned today) reads
 * as "due today", and a task already planned for today isn't also nagged about
 * its future deadline. Both the checker (count + notification + announcement)
 * and the dialog (rendered rows) call this, so the spoken count, the OS
 * notification, and the visible rows always agree.
 */
export function buildReminderGroups(
  tasks: Task[],
  settings: ReminderSettings,
  meFor?: (listId: string) => TaskUser | null,
  dayKey: string = todayIsoKey(),
): ReminderGroups {
  const groups = ask<DayStartReminderGroups>({
    rule: 'reminder_groups',
    tasks: wire(tasks),
    today: dayKey,
    identities: identities(tasks, meFor),
    settings: reminderSettingsWire(settings),
  });
  return {
    untimed: pick(tasks, groups.untimed),
    dueToday: pick(tasks, groups.due_today),
    countdown: pick(tasks, groups.countdown),
  };
}

/** Total de-duplicated reminder count across the three groups. */
export function reminderCount(groups: ReminderGroups): number {
  return groups.untimed.length + groups.dueToday.length + groups.countdown.length;
}

/** The reminder knobs as the wire carries them. */
function reminderSettingsWire(settings: ReminderSettings): DayStartReminderSettings {
  return {
    remind_untimed_today: settings.remindUntimedToday,
    remind_deadline_arrived: settings.remindDeadlineArrived,
    remind_deadline_countdown: settings.remindDeadlineCountdown,
    deadline_countdown_days: windowOf(settings.deadlineCountdownDays),
  };
}

// ── The day-start PLAN ──────────────────────────────────────────────────────

/** A list's day-start settings, resolved: its coupling and what it does with
 *  a task whose plan lapsed. */
export interface DayStartListChoice {
  cascade: boolean;
  carryOverDefault: CarryOverDefault;
}

/** The morning, over the caller's own task objects. */
export interface DayStartPlan {
  overdue: Task[];
  /** Slipped rows the review asks about. */
  askRows: Task[];
  /** Slipped rows carried to today, silently. */
  todayRows: Task[];
  /** Slipped rows carried to the backlog, silently. */
  backlogRows: Task[];
  /** What the today batch writes: each row, then what it brings along, and a
   *  task due today below a row sent to the backlog, which goes to today with
   *  no row of its own. */
  todayTargets: Task[];
  /** What the backlog batch writes. */
  backlogTargets: Task[];
  reminders: ReminderGroups;
  /** What opens the review: overdue, asked, and every reminder. */
  surfaced: number;
}

/**
 * The whole morning in one question: the overdue tasks, the slipped rows split
 * by each list's carry-over default, what the silent batches write, the
 * reminder groups, and the count that opens the review. The desktop checker,
 * the mobile checks and the mobile scheduler (for a future `dayKey`) ask this;
 * they used to compose it inline, three times.
 *
 * A batch writes each of its rows and, where the row's list couples, the
 * actionable tasks below it that are mine or nobody's. A slipped row one of
 * them brings along is that root's: the parent decides, and the row leaves its
 * own part. `listSettings` is asked once for every list the tasks live in.
 */
export function planDayStart(
  tasks: Task[],
  options: {
    reminders: ReminderSettings;
    listSettings: (listId: string) => DayStartListChoice;
    meFor?: (listId: string) => TaskUser | null;
  },
  dayKey: string = todayIsoKey(),
): DayStartPlan {
  const plan = ask<DayStartPlanWire>({
    rule: 'plan',
    tasks: wire(tasks),
    today: dayKey,
    identities: identities(tasks, options.meFor),
    lists: listsOf(tasks).map((listId) => {
      const chosen = options.listSettings(listId);
      return {
        list_id: listId,
        cascade: chosen.cascade,
        carry_over_default: chosen.carryOverDefault,
      };
    }),
    settings: reminderSettingsWire(options.reminders),
  });
  return {
    overdue: pick(tasks, plan.overdue),
    askRows: pick(tasks, plan.ask),
    todayRows: pick(tasks, plan.today),
    backlogRows: pick(tasks, plan.backlog),
    todayTargets: pick(tasks, plan.today_targets),
    backlogTargets: pick(tasks, plan.backlog_targets),
    reminders: {
      untimed: pick(tasks, plan.reminders.untimed),
      dueToday: pick(tasks, plan.reminders.due_today),
      countdown: pick(tasks, plan.reminders.countdown),
    },
    surfaced: plan.surfaced,
  };
}

/** One silent carry-over batch: where it carries, the rows it carries (what
 *  its announcement counts, `carriedCount`), and what it writes. */
export interface SilentCarryBatch {
  action: 'today' | 'backlog';
  roots: Task[];
  targets: Task[];
}

/**
 * The silent carry-over batches a day-start plan runs, today's first, on both
 * hosts. A batch runs when it has something to write, also with no row of its
 * own: a task due today below a row sent to the backlog goes to today alone.
 */
export function silentCarryBatches(plan: DayStartPlan): SilentCarryBatch[] {
  const batches: SilentCarryBatch[] = [
    { action: 'today', roots: plan.todayRows, targets: plan.todayTargets },
    { action: 'backlog', roots: plan.backlogRows, targets: plan.backlogTargets },
  ];
  return batches.filter((batch) => batch.targets.length > 0);
}

/** The Settings → Tasks day-start-trigger pref: `'app-start'` or an `HH:MM`. */
export type DayStartTrigger = string;

/**
 * Whether a day-start checker should fire now:
 *   - `'app-start'`: fire iff never fired (lastFiredDayKey null).
 *   - `HH:MM`: fire iff not yet fired for `todayKey` AND the local clock has
 *     crossed the threshold. Unparseable / out-of-range ⇒ fire immediately.
 * The clock and the marker are passed in; the shell reads only the local hour
 * and minute off `now`.
 */
export function shouldFireToday(
  trigger: DayStartTrigger,
  lastFiredDayKey: string | null,
  todayKey: string,
  now: Date = new Date(),
): boolean {
  return ask<boolean>({
    rule: 'should_fire',
    trigger,
    last_fired: lastFiredDayKey,
    today: todayKey,
    now_hour: now.getHours(),
    now_minute: now.getMinutes(),
  });
}
