// Shared "move an item to another container" primitives, used by both the
// Move/Copy dialog and the drag-and-drop handlers so the two paths stay in
// lock-step. Pure async functions over the Tauri commands — no React.

import { invoke } from '@tauri-apps/api/core';
import { differenceInCalendarDays } from 'date-fns';

import {
  WITHOUT_TIMES,
  afterLanded,
  assigneesAfterMove,
  carriedEnd,
  endsByDateOf,
  invitationLocked,
  moveSeriesInstant,
  movedSeriesUntil,
  newSeriesRecurrence,
  occurrenceWrite,
  organizerOf,
  occurrenceZonesToSave,
  inviteWayOf,
  readSeriesRows,
  seriesDayKey,
  seriesZoneOf,
  shiftSeriesRule,
  type ExceptionCalendar,
  type NoticeCalendar,
  type ShiftRefusal,
  createsInSteps,
  droppedOnDay,
  intoCalendarRefusalOf,
  removeOriginalAfterCopy,
  withMovedRows,
  writeWithoutWaiting,
  zonesWrittenInto,
  type EndsByDateCalendar,
  type StepWriteOptions,
  type StepWriteTarget,
  type ZoneSaveRefusal,
} from '@aperio/shared';

import {
  addEventExdate,
  createEvent as apiCreateEvent,
  getEventById,
  getSeriesRows,
  setEventColor,
  updateEvent as apiUpdateEvent,
} from '../api/client';
import type { CalendarEvent, Task } from '../api/types';
import {
  isSeriesOccurrence,
  occurrenceIsoOf,
  seriesIdOf,
} from '../intl/recurrence';

// ── Drag-and-drop payloads ──────────────────────────────────────────────
//
// Items carry a JSON payload under a custom MIME type so a drop target in a
// different component (e.g. the sidebar) can resolve the dragged item
// without a shared store. The type is readable on `dragover` (via
// `dataTransfer.types`) to decide whether a row accepts the drop; the
// JSON body is only readable on `drop`.

export const TASK_DND_TYPE = 'application/aperio-task';
export const EVENT_DND_TYPE = 'application/aperio-event';

export interface TaskDragPayload {
  task: Task;
  /** Direct children, moved along with the parent on a cross-list drop. */
  children: Task[];
}

/** Arm a task drag. Also sets the legacy `text/aperio-task` id used by the
 *  week planner's day-drop (schedule-by-drop). */
export function setTaskDrag(
  dt: DataTransfer,
  task: Task,
  children: Task[],
): void {
  dt.setData(TASK_DND_TYPE, JSON.stringify({ task, children }));
  dt.setData('text/aperio-task', task.id);
  dt.effectAllowed = 'move';
}

export function readTaskDrag(dt: DataTransfer): TaskDragPayload | null {
  const raw = dt.getData(TASK_DND_TYPE);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as TaskDragPayload;
  } catch {
    return null;
  }
}

export function setEventDrag(dt: DataTransfer, event: CalendarEvent): void {
  dt.setData(EVENT_DND_TYPE, JSON.stringify(event));
  dt.effectAllowed = 'move';
}

export function readEventDrag(dt: DataTransfer): CalendarEvent | null {
  const raw = dt.getData(EVENT_DND_TYPE);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as CalendarEvent;
  } catch {
    return null;
  }
}

/**
 * Move a task into a different **section** within the same list (no list
 * change). Subtasks render under their parent regardless of section, so
 * only the parent's `section_id` changes. `null` ⇒ no section. The backend
 * routes the section change per provider (local / Todoist Sync / Vikunja
 * bucket). Returns the updated task.
 */
export async function moveTaskToSection(
  task: Task,
  sectionId: string | null,
): Promise<Task> {
  return invoke<Task>('update_task', {
    task: { ...task, section_id: sectionId },
  });
}

/**
 * Move a task (and its direct children) to a different **list**. Mirrors
 * the Move/Copy dialog: pass the previous `list_id` as the cross-adapter
 * move hint (local stays a single UPDATE; external adapters reroute as
 * create-on-target + delete-from-source, which changes the parent id), and
 * re-thread each child onto the returned parent id so the family stays
 * connected.
 *
 * Returns the rows as the host returned them, the task first, then each
 * child: one whose original could not be deleted carries `original_left_in`
 * (decision 277), for the surface to say.
 */
export async function moveTaskToList(
  task: Task,
  targetListId: string,
  children: Task[],
  /**
   * Where inside the target list it lands — a section id, or `null` for none.
   *
   * Explicit, and required, because the old code carried the task's existing
   * `section_id` across: an id that means something only inside the list the
   * task just left. Every caller that has no section in mind says `null`,
   * which is the honest answer for a drag onto a list; the move/copy dialog
   * asks the user and passes what they chose.
   */
  sectionId: string | null,
  /** Written without times, as the person answered "Ohne Uhrzeit …" for a
   *  list that keeps whole days (`taskTimeLossQuestion`): the task and every
   *  subtask that goes along. */
  options: { withoutTimes?: boolean } = {},
): Promise<Task[]> {
  const times = options.withoutTimes ? WITHOUT_TIMES : {};
  const movedParent = await invoke<Task>('update_task', {
    task: {
      ...task,
      list_id: targetListId,
      section_id: sectionId,
      // The people of the list it leaves are not the target's.
      assignees: assigneesAfterMove(task, targetListId),
      ...times,
    },
    previousListId: task.list_id,
  });
  const moved = [movedParent];
  try {
    for (const child of children) {
      const movedChild = await invoke<Task>('update_task', {
        task: {
          ...child,
          list_id: targetListId,
          parent_id: movedParent.id,
          // A family in two sections is the same surprise as one in two lists.
          section_id: sectionId,
          assignees: assigneesAfterMove(child, targetListId),
          ...times,
        },
        previousListId: child.list_id,
      });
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
 * Schedule a task on a specific day (sets `scheduled_date`, keeps the
 * time-of-day). Used by the week/month planner day-drop. Bumps
 * `updated_at` so sync engines pick up the change.
 */
export async function scheduleTaskOnDay(
  task: Task,
  dayKey: string,
): Promise<Task> {
  return invoke<Task>('update_task', {
    task: {
      ...task,
      scheduled_date: dayKey,
      updated_at: new Date().toISOString(),
    },
  });
}

/**
 * Schedule a task on a specific day AND wall-clock minute (drag onto the
 * hour grid in the day/week grid views). Sets `scheduled_date` plus
 * `scheduled_time` in the editor's `HH:MM:00` wire shape, so the task
 * turns into a timed chip positioned at the drop time.
 */
export async function scheduleTaskAtTime(
  task: Task,
  dayKey: string,
  minuteOfDay: number,
): Promise<Task> {
  const hh = String(Math.floor(minuteOfDay / 60)).padStart(2, '0');
  const mm = String(minuteOfDay % 60).padStart(2, '0');
  return invoke<Task>('update_task', {
    task: {
      ...task,
      scheduled_date: dayKey,
      scheduled_time: `${hh}:${mm}:00`,
      // A planned BLOCK moves as a block, the way a dragged event keeps its
      // duration. Spreading the old end unchanged made the same gesture do two
      // different things: dropped later, the end fell behind the start and the
      // store dropped it, so the length vanished with no announcement; dropped
      // earlier, the block silently grew to a plan the user never made.
      scheduled_end_time: shiftedEnd(task, minuteOfDay),
      updated_at: new Date().toISOString(),
    },
  });
}

/** The block's end after a drag to `minuteOfDay`, keeping its LENGTH. `null`
 *  when the task has no block, or when keeping the length would run the end
 *  past midnight — a block belongs to one day, and half of one is not what the
 *  user dropped. */
function shiftedEnd(task: Task, minuteOfDay: number): string | null {
  const toMinutes = (hhmmss: string): number | null => {
    const [h, m] = hhmmss.split(':').map(Number);
    return Number.isFinite(h) && Number.isFinite(m) ? h * 60 + m : null;
  };
  if (!task.scheduled_time || !task.scheduled_end_time) return null;
  const start = toMinutes(task.scheduled_time);
  const end = toMinutes(task.scheduled_end_time);
  if (start == null || end == null || end <= start) return null;
  const shifted = minuteOfDay + (end - start);
  if (shifted >= 24 * 60) return null;
  const hh = String(Math.floor(shifted / 60)).padStart(2, '0');
  const mm = String(shifted % 60).padStart(2, '0');
  return `${hh}:${mm}:00`;
}

/**
 * Pull a deferred task into the active backlog now by clearing its
 * `resurface_date` (DESIGN §9.12). The "Zukünftig" group's context-menu
 * action — the user decides they want the task back before its scheduled
 * resurface day.
 */
export async function surfaceTaskNow(task: Task): Promise<Task> {
  return invoke<Task>('update_task', {
    task: {
      ...task,
      resurface_date: null,
      updated_at: new Date().toISOString(),
    },
  });
}

/**
 * Send a task back to the **backlog**: clears the scheduled date/time so it's
 * unscheduled, but KEEPS the deadline. A deadline is independent data (when the
 * task is *due*, not when you planned to work on it), so unscheduling must not
 * silently drop it — that was a data-loss bug. A backlog task with a deadline
 * still surfaces on its deadline day in the calendar + the backlog's deadline
 * rail, and the day-start review still flags it as the deadline nears. Mirrors
 * the plan dialog's "back to backlog" — a completed task reopens to `open`.
 */
export async function moveTaskToBacklog(task: Task): Promise<Task> {
  return invoke<Task>('update_task', {
    task: {
      ...task,
      scheduled_date: null,
      scheduled_time: null,
      status: task.status === 'completed' ? 'open' : task.status,
      updated_at: new Date().toISOString(),
    },
  });
}

/**
 * Move an event to a different **calendar**. For a recurring series we move
 * the master (never a single occurrence); the previous `calendar_id` is the
 * cross-adapter move hint, so external adapters reroute as create+delete
 * rather than PUT-to-a-nonexistent-resource.
 *
 * A row of a series (an expanded occurrence, or a provider override) is not the
 * master: its start is that occurrence's, and an override carries no rule.
 * Written as the series it moved the series start to that occurrence, and could
 * drop the rule, so the master is loaded and moved as it is, with its real
 * deletions only (`newSeriesRowOf`).
 *
 * Returns the moved row: where its original could not be deleted, it carries
 * `original_left_in` (decision 277), for the surface to say.
 *
 * `steps.source` is the calendar the series is moved from: its end is settled
 * on that calendar's facts before it goes (`carriedEnd`, 140a).
 *
 * `steps.target` is the calendar it goes to: it takes the zones the core
 * gives for it (`zonesWrittenInto`; a row with times none where the calendar
 * stores none, K7); where it
 * cannot store them this throws `IntoCalendarRefusedError` and writes
 * nothing (K2).
 */
export async function moveEventToCalendar(
  event: CalendarEvent,
  targetCalendarId: string,
  steps: StepWriteOptions = {},
): Promise<CalendarEvent> {
  const series = await newSeriesRowOf(event, endsByDateOf(steps.source));
  const zones = zonesWrittenInto(series, steps.target);
  // The other calendar creates the series anew: in steps where it writes its
  // deletions so (decisions 227, 265).
  return (steps.wait ?? writeWithoutWaiting)(
    createsInSteps(steps.target, series.recurrence),
    () => apiUpdateEvent({ ...series, ...zones, calendar_id: targetCalendarId }, series.calendar_id),
  );
}

/**
 * The whole series `event` belongs to, as the NEW series a move, a copy or a
 * duplicate writes (decisions 224, 259): the master (`seriesRowOf`), its rows
 * read by its id, and as exceptions exactly its real deletions
 * (`newSeriesRecurrence`). An occurrence changed elsewhere is no deletion: the
 * new series shows it at its usual time. A single event is itself. A read that
 * fails is a series that could not be loaded, and nothing is written.
 *
 * `endsByDate` is whether the calendar the series is read from stores its end
 * as a date (`endsByDateOf`): its end is settled on that before it is written
 * anywhere (`carriedEnd`, 140a, D1).
 */
export async function newSeriesRowOf(event: CalendarEvent, endsByDate: boolean): Promise<CalendarEvent> {
  const series = await seriesRowOf(event);
  if (!series.recurrence?.rrule) return series;
  let rows: CalendarEvent[];
  try {
    rows = (await readSeriesRows(series, series.start, getSeriesRows)).rows;
  } catch {
    throw new SeriesNotLoadedError(series.id);
  }
  return { ...series, recurrence: newSeriesRecurrence(series, rows, endsByDate) };
}

/** The row that stands for the whole series `event` belongs to: `event` itself
 *  when it is that row, else the loaded master. Throws when the master cannot
 *  be loaded, so nothing is written from an occurrence's fields. */
async function seriesRowOf(event: CalendarEvent): Promise<CalendarEvent> {
  const seriesId = seriesIdOf(event);
  if (event.id === seriesId) return event;
  const master = await getEventById(seriesId, event.calendar_id);
  if (!master) {
    throw new SeriesNotLoadedError(seriesId);
  }
  return master;
}

/** What a move or copy writes, as far as a surface says it before it asks. */
export interface WrittenByMove {
  /** The reminders it writes, for the question before it (review round 6). */
  reminders: CalendarEvent['reminders'];
  /** Why the target calendar cannot take its zones (K2); absent where it can. */
  refusal?: ZoneSaveRefusal;
}

/**
 * What a move or copy of `event` into `target` writes, for what the surface
 * says before it asks anything: the reminders (review round 6) and why the
 * target cannot take its zones (K2, `intoCalendarRefusalOf`). Both read the
 * row the write writes: one occurrence where only it goes, as the single it
 * becomes, else the series row — the loaded master, as the write loads it,
 * never a changed occurrence's own. A master that cannot be loaded gives the
 * event's reminders and no refusal: the write itself then refuses, writing
 * nothing.
 */
export async function writtenByMove(
  event: CalendarEvent,
  scope: MoveCopyScope = 'series',
  target: StepWriteTarget | null | undefined = null,
): Promise<WrittenByMove> {
  if (scope === 'occurrence' && isSeriesOccurrence(event)) {
    return { reminders: event.reminders, refusal: intoCalendarRefusalOf(event, target, true) };
  }
  let series: CalendarEvent;
  try {
    series = await seriesRowOf(event);
  } catch {
    return { reminders: event.reminders };
  }
  return { reminders: series.reminders, refusal: intoCalendarRefusalOf(series, target) };
}

export type MoveCopyMode = 'move' | 'copy';
/** For a recurring event: act on just the focused occurrence, or the whole
 *  series. Ignored for non-recurring events. */
export type MoveCopyScope = 'occurrence' | 'series';

/**
 * Move or copy an event to another calendar, honouring the recurrence scope
 * (DESIGN.md §7.5 — "Nur diesen Termin" vs. "Gesamte Serie").
 *
 *  - **series** → move the master row, or copy it with its recurrence rule.
 *  - **occurrence** → create a STANDALONE single event (no recurrence) at the
 *    occurrence's concrete time on the target. For a MOVE we then EXDATE the
 *    source series so the instance is detached — created first, excluded
 *    second, so a failed create never silently drops the occurrence.
 *
 * `occurrence` scope only takes effect for an actual expanded occurrence; a
 * plain master row falls back to whole-series behaviour. The whole series is
 * moved or copied as the series: from a row of a series the master is loaded
 * (see `moveEventToCalendar`), so a copy starts where the series starts.
 *
 * Returns the moved row of a whole-series move, the one write that deletes an
 * original (see `moveEventToCalendar`); `null` for everything else.
 *
 * The row written takes the zones the core gives for `steps.target`
 * (`zonesWrittenInto`); where the target cannot store them this throws
 * `IntoCalendarRefusedError` before anything is written, an occurrence's
 * deletion included (K2).
 */
export async function moveOrCopyEvent(
  event: CalendarEvent,
  targetCalendarId: string,
  mode: MoveCopyMode,
  scope: MoveCopyScope = 'series',
  steps: StepWriteOptions = {},
): Promise<CalendarEvent | null> {
  const asOccurrence = scope === 'occurrence' && isSeriesOccurrence(event);

  // Whole-series move is the only path that updates the existing row in place
  // (and lets external adapters reroute via the move hint). Everything else
  // creates a row on the target.
  if (mode === 'move' && !asOccurrence) {
    return moveEventToCalendar(event, targetCalendarId, steps);
  }

  const source = asOccurrence ? event : await newSeriesRowOf(event, endsByDateOf(steps.source));
  // Judged before anything is written (K2): one occurrence as the single it
  // becomes, on the zones it stood on (E6, T9); a series with the zones it
  // repeats on (T1).
  const zones = zonesWrittenInto(source, steps.target, asOccurrence);
  const created = await (steps.wait ?? writeWithoutWaiting)(
    !asOccurrence && createsInSteps(steps.target, source.recurrence),
    () =>
      apiCreateEvent(
        {
          calendar_id: targetCalendarId,
          title: source.title,
          description: source.description,
          location: source.location,
          start: source.start,
          end: source.end,
          all_day: source.all_day,
          // Occurrence scope detaches into a single event; series keeps the
          // rule.
          recurrence: asOccurrence ? null : source.recurrence,
          ...zones,
          color_label: source.color_label,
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
      // never reads as "nothing was changed" (decision 277).
      const removed = await removeOriginalAfterCopy('source-delete', () =>
        addEventExdate(seriesIdOf(event), occIso, event.calendar_id),
      );
      if (!removed) return { ...created, original_left_in: event.calendar_id };
    }
  }
  return null;
}

/**
 * Move an event to another calendar DAY (drag-and-drop in the week /
 * month planners): `moveEventToSlot` with no time of day. A timed event
 * keeps its time of day on its own clock (E13): a single or one occurrence
 * lands on the dropped day (K1, `droppedOnDay`), a whole series moves by the
 * days dragged (K6), and on this device either can start at another time;
 * `onLanded` reports where. Only a single or occurrence without a zone, and
 * an all-day event, keep the device's time of day (`setDate`); a whole
 * series without a zone moves on UTC.
 *
 * Recurrence scope mirrors §7.5:
 *  - **series** — move every occurrence by the same distance: the master's
 *    start, end and exceptions, and its rule through `cal_core::series_shift`
 *    (see `moveSeries`). A rule that cannot move by whole days throws
 *    `SeriesShiftRefusedError`.
 *  - **occurrence** — detach: create a STANDALONE event on the target
 *    day, then EXDATE the source occurrence (created first, excluded
 *    second, so a failed create never loses the occurrence). A provider
 *    override — an occurrence changed before — moves in place instead, by
 *    its own id, as the editor saves it.
 *
 * Returns false for a same-day drop (no-op — matches the task DnD
 * behaviour for the "dragged a few pixels" misfire).
 */
export async function moveEventToDay(
  event: CalendarEvent,
  targetDayKey: string,
  scope: MoveCopyScope = 'series',
  sourceCalendar?: (NoticeCalendar & ExceptionCalendar & { read_only?: boolean }) | null,
  options: MoveOptions = {},
): Promise<boolean> {
  return moveEventToSlot(event, targetDayKey, null, scope, sourceCalendar, options);
}

/** How a move of a whole series goes out, and what the caller hears back. */
export interface MoveOptions {
  /** The series as the provider saved it, when the whole series moved: it
   *  names deleted occurrences that came back and could not be deleted again
   *  (decision 253), for the caller to say. */
  onSeriesSaved?: (saved: CalendarEvent) => void;
  /** The user's yes to the question a refused move asked (decision 250): the
   *  whole series' write goes out with `accepts_exception_loss`, on that one
   *  write only. */
  acceptsLoss?: boolean;
  /** The calendar the series is stored in: where it stores a series' end as
   *  a date, an end the 105a guard alone reads as a cut moves as the end of
   *  its own date (`carriedEnd`, 140a). Not found, the 105a reading. */
  calendar?: EndsByDateCalendar | null;
  /** Where the dragged row's start landed, once it is written: also where a
   *  later step of the same move then fails (a carved-out copy whose
   *  original stayed or could not be skipped, a colour that did not follow,
   *  277), never where the write itself fails, which may not have landed. A
   *  drop on a day keeps its time of day on its own clock, so on this device
   *  it can start at another time, or in rare weeks on another day (K1, K6);
   *  the caller says where. */
  onLanded?: (start: string) => void;
}

/**
 * Move an event to a day AND, optionally, to a time of day.
 *
 * `minuteOfDay === null` keeps the time of day and only shifts the date — what
 * a drop on a month cell or a week day HEADER means. A timed event keeps it on
 * its own clock, its zone's (E13): a single or one occurrence lands on the
 * dropped day where this device shows it there (K1, `droppedOnDay`), a whole
 * series moves by the days dragged (K6); the end keeps the time that passes
 * after the start (102a). An all-day one moves by the device's days. A number
 * moves the start
 * to that minute and carries the DURATION with it, which is what a drop inside
 * the hour grid means: the user aimed at a time, and an event that changed
 * length because it was dragged would be a bug, not a feature.
 *
 * All-day events ignore the minute. They have no time to place, their bar
 * lives in a different lane, and turning one into a timed event because it was
 * dropped over the grid would be a much bigger decision than a drag can carry.
 *
 * Returns false when nothing would change — same day, same time — so a
 * "dragged a few pixels" misfire stays silent instead of writing a no-op to
 * the provider.
 */
export async function moveEventToSlot(
  event: CalendarEvent,
  targetDayKey: string,
  minuteOfDay: number | null,
  scope: MoveCopyScope = 'series',
  sourceCalendar?: (NoticeCalendar & ExceptionCalendar & { read_only?: boolean }) | null,
  options: MoveOptions = {},
): Promise<boolean> {
  // 77a: only the organizer moves their meeting. This is the only place that
  // can say so for a dragged OCCURRENCE — carving one out writes a new event
  // and an EXDATE, so neither the host nor the adapter ever sees an update to
  // refuse, and the organizer would get a decline for a drag.
  if (invitationLocked(sourceCalendar, event)) {
    throw new InvitationLockedError(event.title);
  }
  // A calendar Aperio cannot write to keeps its appointments where they are.
  if (sourceCalendar?.read_only === true) {
    throw new CalendarReadOnlyError(event.title);
  }
  const [y, m, d] = targetDayKey.split('-').map(Number);
  if (!y || !m || !d) return false;
  const delta = differenceInCalendarDays(
    new Date(y, m - 1, d),
    new Date(event.start),
  );
  const start = new Date(event.start);
  const minute = event.all_day ? null : minuteOfDay;
  const currentMinute = start.getHours() * 60 + start.getMinutes();
  if (delta === 0 && (minute === null || minute === currentMinute)) return false;
  let newStart: string;
  let newEnd: string;
  if (minute === null) {
    const dropped = droppedOnDay(event, targetDayKey);
    if (dropped === null) return false;
    ({ start: newStart, end: newEnd } = dropped);
  } else {
    // A drop in the hour grid names a time on this device's clock (T13). Only
    // the START is placed; the end follows it by the duration, measured
    // before anything shifts: a drop names a start.
    const when = new Date(start);
    when.setDate(when.getDate() + delta);
    when.setHours(Math.floor(minute / 60), minute % 60, 0, 0);
    newStart = when.toISOString();
    newEnd = new Date(
      when.getTime() + new Date(event.end).getTime() - start.getTime(),
    ).toISOString();
  }

  // What a drag of ONE occurrence does to its series: write the occurrence
  // itself where the provider can hold an exception, carve it out where it
  // cannot (decision 79b, the rule the editors share).
  const write = occurrenceWrite({
    row: event,
    calendar: sourceCalendar,
    scope: scope === 'occurrence' ? 'occurrence' : 'series',
  });
  if (write.kind === 'in-place') {
    // The occurrence stays IN its series. Carving it out created a copy next
    // to it, and on Exchange an exception moved far from its slot then stayed
    // behind as a duplicate.
    const landed = await apiUpdateEvent({
      ...event,
      // Its own id where the provider already holds the exception, the minted
      // one where this drag is what creates it.
      id: write.id,
      start: newStart,
      end: newEnd,
      // An exception is one instance and owns no rule. Its zones are the
      // row's: the series' on an expanded occurrence, its own on an
      // exception (T9).
      recurrence: null,
      ...occurrenceZonesToSave({
        row: event,
        allDay: event.all_day,
        openedAllDay: event.all_day,
      }),
    });
    // It stands from here on, whatever a later step does (277).
    options.onLanded?.(newStart);
    // Exchange will not move an exception past a neighbouring occurrence and
    // detaches it as a single with an id of its own. A colour Aperio keeps on
    // the device, keyed by the override's id, follows it there.
    if (landed?.id && landed.id !== write.id && event.color_label) {
      await setEventColor(landed.id, landed.calendar_id, event.color_label);
      await setEventColor(event.id, event.calendar_id, null).catch(
        () => undefined,
      );
    }
    return true;
  }

  if (write.kind === 'carve-out') {
    const created = await apiCreateEvent({
      calendar_id: event.calendar_id,
      title: event.title,
      description: event.description,
      location: event.location,
      start: newStart,
      end: newEnd,
      all_day: event.all_day,
      recurrence: null,
      // The standalone event keeps the zones the occurrence stood on (E6, T9).
      ...occurrenceZonesToSave({
        row: event,
        allDay: event.all_day,
        openedAllDay: event.all_day,
      }),
      color_label: event.color_label,
      reminders: event.reminders,
      sound: event.sound,
      attendees: event.attendees,
      ...organizerOf(event),
      ...inviteWayOf(event),
    });
    // The copy stands from here on, whatever the skip does (277), and the
    // caller says where.
    options.onLanded?.(newStart);
    // The standalone copy stands: a busy provider that kept the occurrence
    // in its series is said as a move whose original stayed — dragging again
    // would make a second copy; any other failure of the skip is a later
    // step's, never "nothing was changed" (277).
    const removed = await removeOriginalAfterCopy('skip', () =>
      addEventExdate(write.seriesId, write.occurrence, event.calendar_id),
    );
    if (!removed) throw new OriginalKeptError(created.title, event.calendar_id);
    return true;
  }

  if (!isSeriesOccurrence(event) && !event.recurrence?.rrule) {
    await apiUpdateEvent({
      ...event,
      id: seriesIdOf(event),
      start: newStart,
      end: newEnd,
    });
    options.onLanded?.(newStart);
    return true;
  }
  return moveSeries(event, newStart, delta, minute, options);
}

export type { ShiftRefusal };

/** Moving someone else's meeting to another day or time was refused (77a):
 *  only the organizer may. The surface says so, naming the meeting. */
/**
 * A drag whose copy landed while a busy provider kept the occurrence it left
 * in its series (decision 277): the view says it as a move whose original
 * stayed (`originalKeptSentence`), naming the calendar, and reads again.
 */
export class OriginalKeptError extends Error {
  readonly title: string;
  readonly calendarId: string;

  constructor(title: string, calendarId: string) {
    super(`"${title}" was moved; its original in ${calendarId} stayed`);
    this.name = 'OriginalKeptError';
    this.title = title;
    this.calendarId = calendarId;
  }
}

/** A drag of an appointment in a calendar Aperio cannot write to (an iCal
 *  subscription, a read-only share): nothing was moved. */
export class CalendarReadOnlyError extends Error {
  readonly title: string;

  constructor(title: string) {
    super(`"${title}" is in a calendar Aperio cannot write to; nothing was moved`);
    this.name = 'CalendarReadOnlyError';
    this.title = title;
  }
}

export class InvitationLockedError extends Error {
  readonly title: string;

  constructor(title: string) {
    super(`"${title}" is organized by someone else; nothing was moved`);
    this.name = 'InvitationLockedError';
    this.title = title;
  }
}

/** Moving a whole series was refused: its rule cannot move by whole days. The
 *  surface says why and offers to move only the occurrence. */
export class SeriesShiftRefusedError extends Error {
  readonly reason: ShiftRefusal;

  constructor(reason: ShiftRefusal) {
    super(`the series cannot move by whole days (${reason})`);
    this.name = 'SeriesShiftRefusedError';
    this.reason = reason;
  }
}

/** The series a dragged row belongs to could not be loaded, so nothing was
 *  written: an occurrence's own fields cannot stand in for the series. The
 *  surface names the event in the user's language. */
export class SeriesNotLoadedError extends Error {
  readonly seriesId: string;

  constructor(seriesId: string) {
    super(`the series ${seriesId} could not be loaded; nothing was changed`);
    this.name = 'SeriesNotLoadedError';
    this.seriesId = seriesId;
  }
}

const DAY_MS = 86_400_000;

/**
 * Move a whole series the way a drop moved one of its rows: `event` (an
 * occurrence, a provider override, or the series' own row) dropped `delta`
 * device days after its own, at `dropped`'s time of day when `minute` is
 * given.
 *
 * Every occurrence moves by the same distance: the MASTER's start, end and
 * exceptions, and — through `cal_core::series_shift` — its rule, so a Monday
 * rule becomes a Tuesday rule and UNTIL moves along. The dragged row may be an
 * occurrence or a provider override, whose start is not the series', so the
 * master is loaded. A rule that cannot move by whole days throws
 * {@link SeriesShiftRefusedError}, and nothing is written.
 *
 * The move is read off the dragged row on the series' own clock (its zone, or
 * UTC without one), where the rule is read: the days between its old and new
 * start there, and its new time of day there. Placing the drop on the master's
 * date with the device's clock put the series an hour off whenever the device's
 * offset differed between the two dates. A drop on a day moves it by the
 * days dragged, `delta`, on that clock (K6): read off the device's shifted
 * start, a row near midnight on the series' clock moved a day too far or too
 * few in a week the two clocks change apart. In such a week the dragged row
 * can then show a day off on this device; the caller says where it landed.
 */
async function moveSeries(
  event: CalendarEvent,
  dropped: string,
  delta: number,
  minute: number | null,
  { onSeriesSaved, acceptsLoss, calendar, onLanded }: MoveOptions,
): Promise<boolean> {
  const seriesId = seriesIdOf(event);
  const master =
    event.id === seriesId && event.recurrence?.rrule
      ? event
      : await getEventById(seriesId, event.calendar_id);
  const recurrence = master?.recurrence;
  if (!master || !recurrence?.rrule) {
    throw new SeriesNotLoadedError(seriesId);
  }
  const tzid = seriesZoneOf(master);
  // An all-day series counts its days on the device's calendar (48a); a timed
  // one on the clock it stores.
  const allDay = master.all_day === true;
  const dayOf = (iso: string) => Date.parse(seriesDayKey(iso, tzid, allDay)) / DAY_MS;
  const days = minute === null ? delta : Math.round(dayOf(dropped) - dayOf(event.start));

  // An all-day series is a run of local days: it stays at local midnight.
  const onDevice = (iso: string) => {
    const when = new Date(iso);
    when.setDate(when.getDate() + delta);
    return when.toISOString();
  };
  let start: string;
  let end: string;
  let timeChanges = false;
  if (master.all_day) {
    start = onDevice(master.start);
    end = onDevice(master.end);
  } else {
    start = moveSeriesInstant(
      master.start,
      tzid,
      allDay,
      days,
      minute === null ? undefined : dropped,
    );
    timeChanges = start !== moveSeriesInstant(master.start, tzid, allDay, days);
    end = new Date(
      Date.parse(start) + Date.parse(master.end) - Date.parse(master.start),
    ).toISOString();
  }
  if (Date.parse(start) === Date.parse(master.start)) return false;

  // The end settled on its own calendar first, so it moves as one end (D4).
  const rrule = carriedEnd(
    recurrence.rrule,
    { start: master.start, allDay, tzid: tzid ?? null },
    endsByDateOf(calendar),
  );
  const answer = shiftSeriesRule(
    rrule,
    seriesDayKey(master.start, tzid, allDay),
    days,
    timeChanges,
    movedSeriesUntil(rrule, tzid, allDay, master.start, start),
  );
  if (answer.outcome === 'refused') {
    throw new SeriesShiftRefusedError(answer.reason);
  }
  const saved = await apiUpdateEvent({
    ...master,
    start,
    end,
    recurrence: {
      ...recurrence,
      rrule: answer.rrule,
      // Each exception moves like the occurrence it cancels, so they still
      // meet. An all-day series takes its start's time on the series' clock,
      // which a clock change on the device moves by an hour.
      exceptions: recurrence.exceptions.map((iso) =>
        moveSeriesInstant(
          iso,
          tzid,
          allDay,
          days,
          timeChanges || allDay ? start : undefined,
        ),
      ),
    },
    // The consent the question gave rides this one write (decision 250).
    ...(acceptsLoss ? { accepts_exception_loss: true } : {}),
  });
  onSeriesSaved?.(saved);
  // The dragged row moved as each occurrence did.
  onLanded?.(
    allDay
      ? onDevice(event.start)
      : moveSeriesInstant(event.start, tzid, allDay, days, timeChanges ? start : undefined),
  );
  return true;
}
