import { coreRule } from './core';
import type {
  SubtaskProgress,
  SubtaskProgressInput,
  Task,
  TaskEffort,
  TaskI18nKeys,
  TaskPriority,
  TaskStatus,
  TaskUser,
} from './types';

/**
 * Per-status glyph for the on-chip / on-row marker.
 *
 * Glyph-only — no SVG, no font dependency, no row-shift surprises across
 * locales. All four glyphs sit on a common visual spine (the circle) so the
 * user reads them as a progression rather than four unrelated symbols.
 *
 *   open        ○  empty circle (U+25CB)
 *   in_progress ◐  half-filled circle (U+25D0) — "started, not finished"
 *   completed   ●  filled circle (U+25CF)
 *   cancelled   ⊘  slashed circle — "abandoned / no longer pursued"
 *
 * All four are drawn from the same Geometric-Shapes family at a matching
 * nominal size so they read as ONE progression. `completed` uses U+25CF
 * (BLACK CIRCLE), the size-matched fill of the ○/◐ outline — NOT U+2B24
 * (BLACK LARGE CIRCLE), which renders visibly oversized against the others
 * on the mobile system fonts.
 *
 * Shared across every task surface so the symbols mean the same thing wherever
 * the user sees them.
 */
export function statusMarker(status: TaskStatus): string {
  switch (status) {
    case 'completed':
      return '●';
    case 'cancelled':
      return '⊘';
    case 'in_progress':
      return '◐';
    case 'open':
      return '○';
  }
}

/**
 * How many levels the user's priority system has — the synced
 * `tasks.twoLevelPriority` setting (Settings → Tasks), as a value rather than a
 * bare boolean so every reader says what it means.
 *
 *   - `'three'` — low / medium / high, the original system.
 *   - `'two'` — normal / important. Everything that is not the top level is
 *     simply normal, carries no indicator at all, and sorts in one band with
 *     the rest of normal. Modelled on a bullet journal, where the only mark a
 *     task gets is the star that says "this one".
 *
 * The STORED value is untouched by the setting. A task that arrived from a
 * provider as `low` stays `low` in the database and on the provider — the
 * two-level system is a lens over the same three values, so switching back and
 * forth loses nothing and no provider's data is rewritten behind the user's
 * back. That is also what makes the "collapse everything below the top" rule
 * safe for providers with five or six levels: their extra levels were already
 * folded into these three by their adapter, and this folds two of the three
 * into one for reading.
 */
export type { PriorityScale } from './generated/PriorityScale';
import type { PriorityScale } from './generated/PriorityScale';

// The priority RULES are `cal_core::task_priority`. The glyphs are not: the core
// answers with an order, a state or a KEY, and each surface picks its own
// characters, because an e-ink display plausibly wants different ones.

/**
 * Whether the task carries the TOP priority — the one level that survives in
 * the two-level system, where it is called "important" rather than "high".
 */
export function isImportantPriority(priority: TaskPriority): boolean {
  return coreRule('is_important', priority);
}

/**
 * The priority a task gets when the user clears "important" in the two-level
 * system: the value it already had, as long as that value is not the top one.
 *
 * Unchecking must not rewrite `low` into `medium`. Both read as "normal" and
 * both look identical on every surface, so the write would change nothing the
 * user can see while changing what other clients — and the three-level system,
 * if they switch back — display. `previous` is what the task carried before it
 * was marked important; `medium` is the neutral answer when there is none.
 */
export function normalPriority(previous?: TaskPriority | null): TaskPriority {
  return coreRule('normal_priority', previous ?? null);
}

/**
 * Per-priority glyph for the on-chip / on-row indicator.
 *
 * Three-level: exclamation marks, one per level — `!` low, `!!` medium, `!!!`
 * high. Two-level: a star on the important one and NOTHING on the rest, which
 * is the point of the second system — normal is the absence of a mark, not a
 * quieter mark.
 *
 * The glyph carries the meaning; the SR label still spells the priority out via
 * {@link prioritySuffix}. `scale` is required rather than defaulted so that
 * adding a surface cannot silently print exclamation marks to a user who turned
 * them off.
 */
export function priorityMarker(
  priority: TaskPriority,
  scale: PriorityScale,
): string {
  if (scale === 'two') return isImportantPriority(priority) ? '★' : '';
  switch (priority) {
    case 'high':
      return '!!!';
    case 'low':
      return '!';
    case 'medium':
      return '!!';
  }
}

// ──────────────────────────── Keys and progress ─────────────────────────────
//
// The i18n KEY every state, effort and priority is announced with comes from
// the core as ONE table, kept here: the views ask per chip, and the words never
// change while the app runs. How far a parent's subtasks are is answered for
// every parent of a list at once and remembered per task array, because the
// views ask per row.
//
// Pinned by `crates/cal-core/tests/fixtures/taskStatus.json`;
// `taskStatus.contract.test.ts` and the core's own contract test read it.

let keyTable: TaskI18nKeys | null = null;
// A Map, not the parsed object: ids are free text (a CalDAV UID is the id),
// and a plain-object lookup would find `Object.prototype` behind a childless
// parent called `constructor`.
const progressByList = new WeakMap<readonly Task[], Map<string, SubtaskProgress>>();

/** The key table, asked for once. */
function keys(): TaskI18nKeys {
  if (keyTable === null) {
    keyTable = coreRule('task_i18n_keys');
  }
  return keyTable;
}

/**
 * i18n key for the SR-announced priority label, or `null` when there is nothing
 * to announce — `medium` in the three-level system, and everything below the
 * top in the two-level one.
 *
 * Two-level says "important", not "high priority": in a system with one mark,
 * naming a level the user cannot choose between would describe a scale that is
 * no longer there.
 */
export function priorityI18nKey(
  priority: TaskPriority,
  scale: PriorityScale,
): string | null {
  return keys().priority[scale][priority];
}

/**
 * SR-friendly priority suffix for aria-labels. Empty string when there is
 * nothing to say, so it can be appended unconditionally to any task label.
 * Comma-prefixed, so the calling i18n template
 * (`{{state}}{{priority}}{{progress}}`) needs no conditional.
 */
export function prioritySuffix(
  t: (key: string, vars?: Record<string, unknown>) => string,
  priority: TaskPriority,
  scale: PriorityScale,
): string {
  const key = priorityI18nKey(priority, scale);
  return key ? `, ${t(key)}` : '';
}

/**
 * i18n key for the SR-announced effort label, or `null` for `medium` (the
 * neutral default — no announcement, mirroring `priorityI18nKey`).
 */
export function effortI18nKey(effort: TaskEffort): string | null {
  return keys().effort[effort];
}

/**
 * SR-friendly effort suffix for aria-labels (", großer Aufwand"). Empty string
 * for `medium` so it appends unconditionally. Comma-prefixed like
 * {@link prioritySuffix}. Always present regardless of the visual-sizing toggle,
 * so a screen-reader user always hears the effort.
 */
export function effortSuffix(
  t: (key: string, vars?: Record<string, unknown>) => string,
  effort: TaskEffort,
): string {
  const key = effortI18nKey(effort);
  return key ? `, ${t(key)}` : '';
}

/**
 * What a screen reader says of a task that repeats, '' for one that does not. A repeat
 * Aperio cannot read is one too.
 */
export function repeatSuffix(
  t: (key: string) => string,
  task: Pick<Task, 'recurrence' | 'unread_repeat'>,
): string {
  const repeats = task.recurrence || task.unread_repeat;
  return repeats ? t('views.tasks.recurringOccurrence') : '';
}

/**
 * The chip-class modifier token for an effort's visual tile size, or '' for
 * `small` — the whole scale sits one step above the original mapping (tester
 * feedback): small renders at the neutral base size (no class), medium at the
 * former "large" size, large bigger still. Single source of truth for the
 * effort→size hook: a caller builds `${prefix}--effort-${token}` only when
 * the token is non-empty AND the user's `visualEffortSizing` pref is on.
 */
export function effortSizeModifier(effort: TaskEffort): string {
  return effort === 'small' ? '' : effort;
}

/**
 * i18n key for the SR-announced state suffix. Keys live under
 * `views.tasks.state*`. Adding a new TaskStatus value? The core's match is
 * exhaustive, the published table grows a field, and this lookup stops
 * compiling until the generated `StatusKeys` carries it — plus the locale
 * files.
 */
export function statusI18nKey(status: TaskStatus): string {
  return keys().status[status];
}

/**
 * Count completed children of `parentId` among `allTasks`. Returns `null` when
 * the parent has no children at all. "Done" means `completed`; `cancelled`
 * rows drop out of the total so the fraction reflects what's left to do.
 *
 * One crossing per task ARRAY, not per row: the core answers for every parent
 * of the list at once, and the answer is kept as long as the array lives —
 * the views hand the same list to every row they render.
 */
export function subtaskProgress(
  parentId: string,
  allTasks: readonly Task[],
): { done: number; total: number } | null {
  let byParent = progressByList.get(allTasks);
  if (byParent === undefined) {
    // Only what the count reads crosses; a task carries far more.
    const input: SubtaskProgressInput = {
      tasks: allTasks.map((t) => ({
        id: t.id,
        status: t.status,
        parent_id: t.parent_id ?? null,
      })),
    };
    byParent = new Map(Object.entries(coreRule('subtask_progress', input)));
    progressByList.set(allTasks, byParent);
  }
  return byParent.get(parentId) ?? null;
}

/**
 * SR-friendly progress suffix for aria-labels. Empty string when the task has
 * no children. Resolves through `views.tasks.subtaskProgress` which already
 * starts with a comma separator.
 */
export function subtaskProgressSuffix(
  t: (key: string, vars?: Record<string, unknown>) => string,
  parentId: string,
  allTasks: readonly Task[],
): string {
  return progressSuffix(t, subtaskProgress(parentId, allTasks));
}

/** {@link subtaskProgressSuffix} of what is already known: how far the tasks below a
 *  row are, where it has any. */
export function progressSuffix(
  t: (key: string, vars?: Record<string, unknown>) => string,
  below: SubtaskProgress | null,
): string {
  return below ? t('views.tasks.subtaskProgress', { ...below }) : '';
}

/**
 * The parent task's title when `task` is a subtask whose parent is present in
 * `allTasks`, else null. Used to label a subtask chip in context wherever it
 * surfaces on its own (calendar grid, backlog rail).
 */
export function subtaskParentTitle(
  task: Task,
  allTasks: Task[],
): string | null {
  if (!task.parent_id) return null;
  return allTasks.find((p) => p.id === task.parent_id)?.title ?? null;
}

/**
 * SR-friendly suffix naming the task a subtask is below (", Unteraufgabe von X"), or ''
 * where it is below none. Resolves through `views.tasks.subtaskParent`, which starts
 * with a comma separator.
 */
export function parentSuffix(
  t: (key: string, vars?: Record<string, unknown>) => string,
  above: string | null,
): string {
  return above ? t('views.tasks.subtaskParent', { parent: above }) : '';
}

/**
 * SR-friendly assignee suffix for aria-labels. Empty string when the task has
 * no assignees. Resolves through `views.tasks.assigneeSuffix`, which starts
 * with a comma separator. Shared across every task surface so an assignment is
 * announced wherever the task appears.
 */
export function assigneeSuffix(
  t: (key: string, vars?: Record<string, unknown>) => string,
  assignees: TaskUser[],
): string {
  if (assignees.length === 0) return '';
  return t('views.tasks.assigneeSuffix', {
    names: assignees.map((a) => a.name).join(', '),
  });
}
