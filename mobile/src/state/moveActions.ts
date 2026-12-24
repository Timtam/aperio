// "Move or copy an item to another container" primitives — the RN port of the
// desktop moveActions, minus the drag-and-drop payloads (mobile has no DnD).
// Pure async functions over the cal-ffi bridge; the MoveCopyModal drives them.

import type { Task } from '@aperio/shared';
import {
  WITHOUT_TIMES,
  afterLanded,
  type AnewOptions,
  type AnewReads,
  type AnewWrite,
  assigneesAfterMove,
  changedOccurrencesOf,
  createsInSteps,
  colourOf,
  isSeriesOccurrence,
  movesInSteps,
  occurrenceIsoOf,
  organizerOf,
  inviteWayOf,
  prepareAnew,
  type PreparedAnew,
  seriesIdOf,
  removeOriginalAfterCopy,
  withMovedRows,
  writeWithoutWaiting,
  zonesWrittenInto,
} from '@aperio/shared';

import {
  addEventExdate,
  createEvent,
  getEventById,
  getWholeSeries,
  updateEvent,
  type CalendarEvent,
} from '../api/calendar';
import { createTask, updateTask } from '../api/client';

const anewReads: AnewReads<CalendarEvent> = { getEventById, getWholeSeries };

/**
 * Make ready what a move or a copy of `event` writes, with what it loses, for
 * the question before it; hand the answer on as `steps.prepared`, so the write
 * sends exactly that row (`prepareAnew`). Mirrors the desktop.
 */
export function prepareWrite(
  event: CalendarEvent,
  as: AnewWrite,
): Promise<PreparedAnew<CalendarEvent>> {
  return prepareAnew(event, as, anewReads);
}

export type MoveCopyMode = 'move' | 'copy';
/** For a recurring event: act on just the focused occurrence, or the whole
 *  series. Ignored for non-recurring events. */
export type MoveCopyScope = 'occurrence' | 'series';

/**
 * Pull a deferred task into the active backlog now by clearing its
 * `resurface_date` (DESIGN §9.12) — the mobile twin of the desktop's "Bring to
 * backlog" chip action. The existing update bridge writes `resurface_date`
 * verbatim, so a null clears it (no dedicated bridge needed).
 */
export async function surfaceTaskNow(task: Task): Promise<Task> {
  return updateTask({ ...task, resurface_date: null }, { before: task, mayWait: true });
}

/**
 * Move a task (and its direct children) to a different list. Passes the previous
 * `list_id` as the cross-adapter move hint (local stays a single UPDATE;
 * external adapters reroute as create-on-target + delete-from-source, which
 * changes the parent id), then re-threads each child onto the returned parent id
 * so the family stays connected.
 *
 * Returns the rows as the host returned them, the task first, then each
 * child: one whose original could not be deleted carries `original_left_in`
 * (decision 277), for the surface to say.
 */
export async function moveTaskToList(
  task: Task,
  targetListId: string,
  children: Task[],
  /** Where inside the target list it lands, or `null` for no section. The
   *  task's existing `section_id` is not it: that id means something only
   *  inside the list it just left. */
  sectionId: string | null,
  /** Written without times, as the person answered "Ohne Uhrzeit …" for a
   *  list that keeps whole days (`taskTimeLossQuestion`): the task and every
   *  subtask that goes along. */
  options: { withoutTimes?: boolean } = {},
): Promise<Task[]> {
  const times = options.withoutTimes ? WITHOUT_TIMES : {};
  const movedParent = await updateTask(
    {
      ...task,
      list_id: targetListId,
      section_id: sectionId,
      // The people of the list it leaves are not the target's.
      assignees: assigneesAfterMove(task, targetListId),
      ...times,
    },
    { before: task, previousListId: task.list_id },
  );
  const moved = [movedParent];
  try {
    for (const child of children) {
      const movedChild = await updateTask(
        {
          ...child,
          list_id: targetListId,
          parent_id: movedParent.id,
          // A family in two sections is the same surprise as one in two lists.
          section_id: sectionId,
          assignees: assigneesAfterMove(child, targetListId),
          ...times,
        },
        { before: child, previousListId: child.list_id },
      );
      moved.push(movedChild);
    }
  } catch (err) {
    // The task itself moved: a subtask's failure never reads as "nothing
    // was changed" (decision 277). The rows that came back go along, so an
    // original kept or a copy short of a part is still said, and the
    // subtasks that did not go (`moved[0]` is the task itself: the failing
    // child and every one after it) are named.
    throw withMovedRows(
      afterLanded(err, 'subtasks'),
      moved,
      children.slice(moved.length - 1).map((child) => child.title),
    );
  }
  return moved;
}

/**
 * Move or copy a task to another list, and into a section of it. A move
 * re-uses the shared move primitive; a copy creates a fresh parent row on the
 * target, then re-parents each child copy onto the new id — the original
 * family stays put. Copies land in a list whose MEMBERS differ, so they still
 * start unassigned; the section is now asked for rather than assumed.
 *
 * Returns the moved rows (see `moveTaskToList`); a copy deletes nothing and
 * returns none.
 */
export async function moveOrCopyTask(
  task: Task,
  targetListId: string,
  mode: MoveCopyMode,
  children: Task[],
  sectionId: string | null,
  /** Written without times, as the person answered "Ohne Uhrzeit …" for a
   *  list that keeps whole days (`taskTimeLossQuestion`): the task and every
   *  subtask that goes along. */
  options: { withoutTimes?: boolean } = {},
): Promise<Task[]> {
  if (mode === 'move') {
    return moveTaskToList(task, targetListId, children, sectionId, options);
  }
  const bare = options.withoutTimes === true;
  const newParent = await createTask({
    list_id: targetListId,
    title: task.title,
    description: task.description,
    status: task.status,
    priority: task.priority,
    effort: task.effort,
    scheduled_date: task.scheduled_date,
    scheduled_time: bare ? null : task.scheduled_time,
    deadline_date: task.deadline_date,
    deadline_time: bare ? null : task.deadline_time,
    deadline_reminder_days: task.deadline_reminder_days,
    recurrence: task.recurrence,
    parent_id: null,
    section_id: sectionId,
    color_label: task.color_label,
    reminders: task.reminders,
    assignees: [],
    sound: task.sound,
  });
  // The copy of the task itself stands: a subtask's failure never reads as
  // "nothing was changed" (decision 277).
  try {
    for (const child of children) {
      await createTask({
        list_id: targetListId,
        title: child.title,
        description: child.description,
        status: child.status,
        priority: child.priority,
        effort: child.effort,
        scheduled_date: child.scheduled_date,
        scheduled_time: bare ? null : child.scheduled_time,
        deadline_date: child.deadline_date,
        deadline_time: bare ? null : child.deadline_time,
        deadline_reminder_days: child.deadline_reminder_days,
        recurrence: child.recurrence,
        parent_id: newParent.id,
        section_id: sectionId,
        color_label: child.color_label,
        reminders: child.reminders,
        assignees: [],
        sound: child.sound,
      });
    }
  } catch (err) {
    throw afterLanded(err, 'subtasks');
  }
  return [];
}

/**
 * Move or copy an event to another calendar, honouring the recurrence scope
 * (DESIGN.md §7.5 — "Only this event" vs. "Entire series").
 *
 *  - **series** → move the master row in place (external adapters reroute via
 *    the move hint), or copy it with its recurrence rule.
 *  - **occurrence** → create a STANDALONE single event (no recurrence) at the
 *    occurrence's concrete time on the target. For a MOVE we then EXDATE the
 *    source series so the instance is detached — created first, excluded second,
 *    so a failed create never silently drops the occurrence.
 *
 * Occurrence scope only takes effect for an actual expanded occurrence; a plain
 * master row falls back to whole-series behaviour.
 *
 * The whole series is moved or copied as the series: a row of a series (an
 * expanded occurrence, or a provider override) starts at that occurrence and
 * an override carries no rule, so the master is loaded. Written from the row,
 * the series started at that occurrence and could lose its rule.
 *
 * Returns the moved row of a whole-series move, the one write that deletes an
 * original: where it could not, the row carries `original_left_in` (decision
 * 277), for the surface to say. `null` for everything else.
 *
 * The row written takes the zones the core gives for `steps.target`
 * (`zonesWrittenInto`; a row with times none where the calendar stores none,
 * K7); where the target
 * cannot store them this throws `IntoCalendarRefusedError` before anything
 * is written, an occurrence's deletion included (K2). Mirrors the desktop.
 */
export async function moveOrCopyEvent(
  event: CalendarEvent,
  targetCalendarId: string,
  mode: MoveCopyMode,
  scope: MoveCopyScope = 'series',
  steps: AnewOptions<CalendarEvent> = {},
): Promise<CalendarEvent | null> {
  const asOccurrence = scope === 'occurrence' && isSeriesOccurrence(event);
  // The other calendar creates the series anew: in steps where it writes its
  // deleted and changed occurrences so (decisions 227, 265) and the account
  // does not move it itself. Mirrors the desktop.
  const wait = steps.wait ?? writeWithoutWaiting;
  const { row: source, changed } =
    steps.prepared ?? (await prepareWrite(event, { ...steps, mode, scope }));

  if (mode === 'move' && !asOccurrence) {
    const zones = zonesWrittenInto(source, steps.target);
    return wait(movesInSteps(source, steps.source, steps.target, changed), () =>
      updateEvent(
        { ...source, ...zones, calendar_id: targetCalendarId },
        source.calendar_id,
        changed,
      ),
    );
  }

  // Judged before anything is written (K2): one occurrence as the single it
  // becomes, on the zones it stood on (E6, T9); a series with the zones it
  // repeats on (T1).
  const zones = zonesWrittenInto(source, steps.target, asOccurrence);
  const created = await wait(
    !asOccurrence && createsInSteps(steps.target, source.recurrence, changed),
    () =>
      createEvent(
        {
          calendar_id: targetCalendarId,
          title: source.title,
          description: source.description,
          location: source.location,
          start: source.start,
          end: source.end,
          all_day: source.all_day,
          // Occurrence scope detaches into a single event; series keeps the
          // rule. Mirrors the desktop.
          recurrence: asOccurrence ? null : source.recurrence,
          ...changedOccurrencesOf(changed),
          ...zones,
          ...colourOf(source),
          reminders: source.reminders,
          sound: source.sound,
          attendees: source.attendees,
          ...organizerOf(source),
          ...inviteWayOf(source),
        },
      ),
  );

  if (mode === 'move' && asOccurrence) {
    const occIso = occurrenceIsoOf(event);
    if (occIso) {
      // The copy stands: a busy provider that kept the original is said as a
      // move whose original stayed, naming its calendar; any other failure
      // never reads as "nothing was changed" (decision 277). Mirrors the
      // desktop.
      const removed = await removeOriginalAfterCopy('source-delete', () =>
        addEventExdate(seriesIdOf(event), occIso, event.calendar_id),
      );
      if (!removed) return { ...created, original_left_in: event.calendar_id };
    }
  }
  return null;
}
