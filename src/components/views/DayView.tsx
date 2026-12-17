import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { endOfDay, isSameDay, startOfDay } from 'date-fns';

import { useAnnouncer } from '../../a11y/announcerContext';
import { useAutoFocus } from '../../hooks/useAutoFocus';
import { useDayStepCue } from '../../hooks/useDayStepCue';
import { usePageTurnAnnouncement } from '../../hooks/usePageTurnAnnouncement';
import { useDeferredLoading } from '../../hooks/useDeferredLoading';
import { useDateFormat } from '../../intl/dateFormat';
import {
  labelsLookup,
  resolveEventColor,
  resolveTaskColor,
} from '../../intl/eventColor';
import { eventCoversDay, eventDayTimes, multiDayInfo } from '../../intl/multiDay';
import {
  isSeriesOccurrence,
  occurrenceIsoOf,
  seriesIdOf,
  thisAndFutureDeletedKey,
} from '../../intl/recurrence';
import { useCalendarStore } from '../../state/calendarStoreContext';
import { canSetTaskTime } from '../../state/taskMoves';
import {
  EVENT_DND_TYPE,
  CalendarReadOnlyError,
  InvitationLockedError,
  moveEventToSlot,
  readEventDrag,
  readTaskDrag,
  scheduleTaskAtTime,
  scheduleTaskOnDay,
  setEventDrag,
  setTaskDrag,
  TASK_DND_TYPE,
  type MoveCopyScope,
  OriginalKeptError,
  SeriesNotLoadedError,
  SeriesShiftRefusedError,
  type ShiftRefusal,
} from '../../state/moveActions';
import { MoveEventScopeDialog } from '../MoveEventScopeDialog';
import { useExceptionsLossQuestion } from '../ExceptionsLossQuestion';
import { useDialogState } from '../../state/dialogStateContext';
import { useEvents } from '../../state/useEvents';
import { useEventGroups } from '../../state/useEventGroups';
import { useTaskListShowCompleted } from '../../state/useTaskListShowCompleted';
import { useChipContextMenu } from '../../state/useChipContextMenu';
import { useTaskDeleteRequest } from '../../state/useTaskDeleteRequest';
import { useTaskStatusToggle } from '../../state/useTaskStatusToggle';
import { useTasks } from '../../state/useTasks';
import { useViewState } from '../../state/viewStateContext';
import { visibleRange } from '../../state/viewMath';
import { localDateKey } from '../../intl/dateKey';
import {
  expandScheduledRecurringTasks,
  filterTasksOnDay,
  type DayTaskEntry,
  isRecurringProjection,
  mergeDayItems,
  recurringSeriesTaskId,
} from '../../intl/taskDay';
import { useCurrentUserByList } from '../../state/currentUser';
import {
  assigneeSuffix,
  effortSizeModifier,
  effortSuffix,
  priorityMarker,
  prioritySuffix,
  statusI18nKey,
  statusMarker,
  subtaskParentSuffix,
  subtaskProgressSuffix,
} from '../../intl/taskStatus';
import { useTaskCascadeEnabled } from '../../state/taskCascadeContext';
import {
  duplicateEvent,
  duplicatedSentence,
  duplicateFailedSentence,
} from '../duplicateActions';
import { DeleteEventConfirm } from '../DeleteEventConfirm';
import { getDayLog } from '../../api/client';
import {
  deleteEventByUser,
  skipOccurrenceByUser,
} from '../../state/invitationSendOffers';
import { useDayMarkers } from '../../state/useDayMarkers';
import { useDayMarkersChanged } from '../../state/dayMarkersChanged';
import { DayLogDialog } from '../DayLogDialog';
import { DeleteEventScopeDialog } from '../DeleteEventScopeDialog';
import { GroupSuggestionNotice } from '../GroupSuggestionNotice';
import { deleteThisAndFuture } from '../../state/deleteSeriesFromOccurrence';
import type {
  CalendarEvent,
  ColorLabel,
  Task,
  TaskList,
} from '../../api/types';
import {
  collapseEventGroups,
  compactDaySummary,
  type DayLog,
  deletionsNotRestoredSentence,
  dropMinuteInWindow,
  eventBlockFactor,
  eventInstanceKey,
  eventSpanForDay,
  eventWriteErrorMessage,
  exceptionsLossOf,
  groupBadge,
  invitationLocked,
  layoutDayColumn,
  MINUTES_PER_DAY,
  minutesFromMidnight,
  type PositionedSpan,
  type PriorityScale,
  shownInNotice,
  spokenDaySummary,
  type TimedSpan,
  withDeletionsNotRestored,
  writeErrorMessage,
  originalKeptSentence,
  calendarWeekName,
  calendarWeekOf,
} from '@aperio/shared';

/** Base block height (rem) a LIST-mode event row gets at `eventBlockFactor === 1`
 *  (a point / ≤1h event) — ≈ one natural row plus a little fill. The list-mode row
 *  uses a STRICT height (not min-height) of `factor × this`, with the time + title
 *  on one wrapping flow clipped to fit, so the row height reads DURATION at a
 *  glance and a long title can never inflate a short event past a long one. A 4h
 *  event is ~4× a 1h via the shared linear `eventBlockFactor` curve (floor 1, cap
 *  6). rem (not em) so the small row font doesn't shrink the scale; a touch taller
 *  than WeekView's 2.25rem because DayView rows are a bit taller. */
const DAY_LIST_BLOCK_BASE_REM = 2.5;

/** The slot's CSS `min-height` (1.2em, see `.day-list__slot`) as a fraction of
 *  the FULL-DAY canvas, so a floored late-night option can be clamped to stay
 *  on-canvas. With a narrower visible window the canvas is shorter, so the same
 *  absolute min-height is a LARGER fraction — callers scale this up via
 *  `slotStyle`'s `minFraction` arg (see the window-aware value in DayView).
 *  Matches WeekView's MIN_SLOT_FRACTION. */
const MIN_SLOT_FRACTION = 0.018;

/** How much taller than the base 1.2em slot floor the effort classes render
 *  a TASK chip (`.day-task--effort-medium` 1.9em / `--effort-large` 2.6em in
 *  styles.css). The top-clamp must reserve the REAL rendered height, or a
 *  floored chip near the window end paints past the canvas bottom — the
 *  desktop twin of mobile's GRID_TASK_EFFORT_PX floor. '' (small, or sizing
 *  off) keeps the base floor. Matches WeekView's effortSlotFactor. */
function effortSlotFactor(effortMod: string): number {
  if (effortMod === 'medium') return 1.9 / 1.2;
  if (effortMod === 'large') return 2.6 / 1.2;
  return 1;
}

/** Absolute placement of a timed chip's `<li>` inside the visible-window
 *  hour-grid (positioning is purely visual; DOM order is unchanged). `minFraction`
 *  is the floored option's min-height as a fraction of the CURRENT canvas (the
 *  window, which may be < 24h) — used by the TOP clamp that keeps a floored
 *  min-height option (a window-edge point) from extending below the canvas. */
function slotStyle(
  p: PositionedSpan,
  minFraction = MIN_SLOT_FRACTION,
): React.CSSProperties {
  const eh = Math.min(1, Math.max(p.heightFraction, minFraction));
  const top = Math.max(0, Math.min(p.topFraction, 1 - eh));
  return {
    position: 'absolute',
    top: `${top * 100}%`,
    height: `${p.heightFraction * 100}%`,
    left: `${(p.columnIndex / p.columnCount) * 100}%`,
    width: `${(1 / p.columnCount) * 100}%`,
  };
}

/** One chip in the "outside the visible hours" band (before/after the window).
 *  Holds just what the decorative band needs; the real a11y is the clipped
 *  listbox option this duplicates. */
interface OutsideBandEntry {
  key: string;
  title: string;
  /** Localised start time, e.g. "06:00" — so the band reads "06:00 Title". */
  time: string;
  colorHex?: string;
  onOpen: () => void;
}

/** Decorative band of the events/tasks that fall outside the visible day window
 *  — rendered above (before) / below (after) the hour-grid, mirroring the
 *  all-day band. `aria-hidden`: each entry is also a clipped, navigable listbox
 *  option (that's where the a11y lives), so the bars are `tabIndex={-1}` and
 *  exist only for sighted users. Returns null when empty. */
function OutsideBand({
  entries,
  edge,
  label,
}: {
  entries: OutsideBandEntry[];
  edge: 'before' | 'after';
  label: string;
}) {
  if (entries.length === 0) return null;
  return (
    <div
      className={`day-grid__outside day-grid__outside--${edge}`}
      aria-hidden="true"
    >
      <span className="day-grid__outside-label">{label}</span>
      {entries.map((e) => (
        <button
          key={e.key}
          type="button"
          tabIndex={-1}
          className="day-grid__outside-bar"
          style={
            e.colorHex
              ? ({ '--event-color': e.colorHex } as React.CSSProperties)
              : undefined
          }
          onClick={e.onOpen}
        >
          {e.time && <span className="day-grid__outside-time">{e.time}</span>}
          <span className="day-grid__outside-title">{e.title}</span>
        </button>
      ))}
    </div>
  );
}

/**
 * Day view — flat listbox of the focused day's events.
 *
 * Phase 3 keeps it deliberately simple: the events of the active day are
 * rendered as `role="option"` items inside a `role="listbox"`, with
 * keyboard navigation via `aria-activedescendant`. The 15-minute slot
 * grid + slot focus from DESIGN.md section 3.3 returns alongside the
 * event-creation dialog in a later phase.
 *
 * Why listbox rather than a non-interactive list: with the listbox
 * pattern the screen reader stays in focus mode and reads the active
 * option as it changes — just like Week/Month view. A bare
 * `tabIndex=-1` section lacks a clear interactive role and lets NVDA
 * fall back to browse mode, which would break arrow navigation.
 */
export function DayView() {
  const { t, i18n } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { ask: askLoss, dialog: lossDialog } = useExceptionsLossQuestion();
  const { anchor, setAnchor, pageTurn, weekStartsOn, weekNumbers } =
    useViewState();
  const { openEventDialog, openTaskDialog, openMoveCopy, invalidateData, stepWriteWait } =
    useDialogState();
  // A Ctrl+D on its way (see the handler).
  const duplicating = useRef(false);

  const range = useMemo(() => visibleRange('day', anchor), [anchor]);
  const { events, calendarById, loading } = useEvents(range);
  const { tasks, taskListById } = useTasks();
  const {
    visualEffortSizing,
    dayViewMode,
    dayStartMin,
    dayEndMin,
    priorityScale,
  } = useTaskCascadeEnabled();
  // Compact-list layout vs the proportional hour-grid. In list mode the timed
  // listbox is normal vertical flow (no positioned 24h canvas), the ruler +
  // all-day band are not rendered, and each option is sized inline instead of a
  // slot (events by a STRICT duration height, tasks by effort). The a11y model —
  // role=listbox/option, ids, aria-activedescendant, keyboard, labels — is
  // byte-for-byte identical to grid mode.
  const listMode = dayViewMode === 'list';
  // Visible day window (synced pref). The hour-grid spans [dayStartMin, dayEndMin]
  // instead of a fixed 0–24, so the canvas height + ruler shrink to the window
  // and timed items are positioned relative to it (see slotByIdx / layoutDayColumn).
  // Default 0/1440 reproduces the full day exactly. `--day-hours` drives the CSS
  // height; `--day-grid-line-frac` shifts the hourly gridline pattern so the lines
  // land on whole hours even when the window starts on a half-hour.
  const windowMin = Math.max(1, dayEndMin - dayStartMin);
  const dayHours = windowMin / 60;
  const gridLineFrac = ((60 - (dayStartMin % 60)) % 60) / 60;
  // Bake the windowed canvas height straight into an inline style (the number
  // interpolated into the string) rather than driving it through a React-inline
  // CSS custom property: a custom prop consumed inside calc() proved unreliable
  // here (same reason MonthView sets its row min-height inline, not via a var).
  // `--hour-px` itself is CSS-defined, so it resolves fine.
  const gridHeight = `calc(${dayHours} * var(--hour-px, 3.75rem))`;
  const gridLineOffset = `calc(${gridLineFrac} * var(--hour-px, 3.75rem))`;
  // The slot min-height (MIN_SLOT_FRACTION of the FULL day) as a fraction of the
  // current (possibly narrower) window, so a floored point keeps its on-canvas
  // clamp at any window size. Capped so a very narrow window stays sane.
  const slotMinFraction = Math.min(
    0.5,
    (MIN_SLOT_FRACTION * MINUTES_PER_DAY) / windowMin,
  );
  // Whole-hour ruler ticks inside the window, INCLUDING the window-end hour so
  // the chosen end is labelled (e.g. 7…23 for a 7–23 window) — but never 24:00,
  // the degenerate full-day end (so the default stays 0…23 as before).
  const rulerHours = useMemo(() => {
    const out: number[] = [];
    for (
      let h = Math.ceil(dayStartMin / 60);
      h * 60 <= dayEndMin && h * 60 < MINUTES_PER_DAY;
      h += 1
    ) {
      out.push(h);
    }
    return out;
  }, [dayStartMin, dayEndMin]);
  const currentUserByList = useCurrentUserByList(tasks);
  // Hide tasks assigned to a concrete OTHER user from MY calendar (mine +
  // unassigned stay) — the day-start review's ownership filter (DESIGN §9.7).
  const meFor = useCallback(
    (listId: string) => currentUserByList[listId] ?? null,
    [currentUserByList],
  );
  const toggleTaskStatus = useTaskStatusToggle();
  const { shouldShow: shouldShowCompletedForList } =
    useTaskListShowCompleted();
  // The chip menu hands a locked invitation's delete to this view's own
  // flow, which asks first (83b). The view defines it further down, so the
  // menu gets a stable wrapper.
  const requestDeleteRef = useRef<(event: CalendarEvent) => void>(() => {});
  const requestDeleteFromMenu = useCallback(
    (event: CalendarEvent) => requestDeleteRef.current(event),
    [],
  );
  const {
    openForEvent: openEventMenu,
    openForTask: openTaskMenu,
    openForTaskProjection: openTaskProjectionMenu,
  } = useChipContextMenu({ requestDelete: requestDeleteFromMenu });
  const { colorLabels, sectionColorById, sectionsByList, loadSections, taskLists, calendars } =
    useCalendarStore();
  const labelById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);

  // Load sections for the lists with tasks here so a colored section
  // cascades to its tasks in this view too (cached + cheap; empty for
  // section-less backends). Mirrors TaskView.
  const listIdsWithTasks = useMemo(
    () => Array.from(new Set(tasks.map((task) => task.list_id))),
    [tasks],
  );
  useEffect(() => {
    for (const listId of listIdsWithTasks) {
      if (!(listId in sectionsByList)) void loadSections(listId);
    }
  }, [listIdsWithTasks, sectionsByList, loadSections]);

  // Pick up multi-day all-day events on every day of their span — see
  // intl/multiDay for the rationale.
  const eventsOnDay = useMemo(
    () => events.filter((ev) => eventCoversDay(ev, anchor)),
    [events, anchor],
  );
  // Which of them Aperio has been told mean the same appointment.
  // With the day's range the hook also repairs members whose provider id
  // changed — the evidence is exactly here: a member whose stored start is
  // today, whose id resolves to nothing, and whose signature matches one row.
  const healRange = useMemo(
    () => ({ start: startOfDay(anchor), end: endOfDay(anchor) }),
    [anchor],
  );
  // …and hands back the rows to show: a videoconference meeting whose
  // appointment is in view and not grouped with it is a duplicate, and stays
  // hidden (DESIGN-event-groups.md, Stufe 4).
  const { groups, events: eventsToday } = useEventGroups(eventsOnDay, healRange);
  // One row per appointment instead of one per copy (DESIGN-event-groups.md,
  // Stufe 1). The folded-away members keep their place in the group's own
  // record; what disappears here is the repetition, not the data.
  const collapsed = useMemo(
    () => collapseEventGroups(eventsToday, groups, seriesIdOf),
    [eventsToday, groups],
  );
  const dayEvents = useMemo(() => collapsed.map((row) => row.event), [collapsed]);
  /** The group behind a rendered row, when it stands for one. */
  const groupRowOf = useMemo(() => {
    const byKey = new Map<string, (typeof collapsed)[number]>();
    for (const row of collapsed) byKey.set(eventInstanceKey(row.event), row);
    return byKey;
  }, [collapsed]);

  // Expand recurring SCHEDULED tasks into per-day occurrences for this single
  // day — so a task recurring every day/week shows here on its due day even when
  // its stored `scheduled_date` is another turn of the series (like a recurring
  // event). The occurrence on the task's own date is the real, interactive task;
  // an occurrence on any OTHER day is a read-only projection (isRecurringProjection)
  // that opens the series on activate, offers no complete/reschedule/delete,
  // and carries the reduced projection menu (edit + go to the current task)
  // (the current instance advances the series on completion). Non-recurring /
  // from-completion / backlog tasks pass through untouched.
  const expandedTasks = useMemo(() => {
    const key = localDateKey(anchor);
    return expandScheduledRecurringTasks(tasks, key, key);
  }, [tasks, anchor]);

  // Resolve a (possibly projected) task back to its real series task so opening
  // a projection opens the underlying task, not a non-existent occurrence id. A
  // no-op for a real task.
  const seriesTaskOf = useCallback(
    (task: Task): Task => {
      if (!isRecurringProjection(task)) return task;
      const id = recurringSeriesTaskId(task.id);
      return tasks.find((x) => x.id === id) ?? task;
    },
    [tasks],
  );

  // One dispatcher for every task context-menu site: a real task gets the full
  // menu, a projection gets the two things it can honour — edit the series,
  // and jump this view to the day the current (real) row sits on.
  /** The row a "go to the current task" jump parks the cursor on, and the
   *  day it lies on; `arrived` once the view stood on that day. */
  const pendingFocusTask = useRef<{
    taskId: string;
    dayKey: string;
    arrived: boolean;
    found: boolean;
  } | null>(null);
  const openAnyTaskMenu = useCallback(
    (task: Task, position?: { x: number; y: number }, onAfter?: () => void) => {
      if (!isRecurringProjection(task)) {
        return openTaskMenu(task, position, onAfter);
      }
      const seriesTask = seriesTaskOf(task);
      return openTaskProjectionMenu(
        seriesTask,
        (day) => {
          // Park the listbox cursor on the real row once the new day renders:
          // aria-activedescendant here is index-based, so without this the
          // old index silently lands on whatever row inherits it.
          pendingFocusTask.current = {
            taskId: seriesTask.id,
            dayKey: localDateKey(day),
            arrived: false,
            found: false,
          };
          setAnchor(day);
        },
        position,
        onAfter,
      );
    },
    [openTaskMenu, openTaskProjectionMenu, seriesTaskOf, setAnchor],
  );

  // Tasks visible on this day (§9.4): scheduled, On-deadline, or
  // By-deadline window. Same filter as WeekView, including the
  // per-list "show completed" sidebar toggle.
  const dayTasks = useMemo(
    () =>
      filterTasksOnDay(
        expandedTasks,
        localDateKey(anchor),
        shouldShowCompletedForList,
        meFor,
        priorityScale,
      ),
    [expandedTasks, anchor, shouldShowCompletedForList, meFor, priorityScale],
  );

  // Split tasks into "timed" (carry a deadline_time on this specific
  // day) and "untimed" (everything else). Timed tasks slot into the
  // events listbox sorted by time so a 14:00 task deadline appears
  // between a 13:00 meeting and a 15:00 standup — the bug fix the
  // user asked for. Untimed tasks still render in the dedicated
  // section below the listbox.
  const dayKey = useMemo(() => localDateKey(anchor), [anchor]);
  const { timedItems, untimedTasks } = useMemo(() => {
    const { timed, untimed } = mergeDayItems(
      dayEvents,
      dayTasks,
      dayKey,
      (ev) => new Date(ev.start).getTime(),
    );
    return { timedItems: timed, untimedTasks: untimed };
  }, [dayEvents, dayTasks, dayKey]);

  // Hour-grid placement: each timed item gets an absolute slot (top/height by
  // start + duration, side-by-side on overlap) inside the 24h canvas. Keyed by
  // the item's index so the chip map applies it; DOM order (and therefore
  // SR/keyboard nav) is untouched. Mirrors WeekView's per-column logic for the
  // single day column.
  const slotByIdx = useMemo(() => {
    const map = new Map<number, PositionedSpan>();
    const spans: TimedSpan[] = [];
    const slotIdxs: number[] = [];
    timedItems.forEach((item, idx) => {
      let s: TimedSpan | null = null;
      if (item.kind === 'event') {
        // All-day events stay out of the timed grid (they have no meaningful
        // hour placement); they still render in DOM order without a slot.
        if (!item.event.all_day) {
          s = eventSpanForDay(
            new Date(item.event.start),
            new Date(item.event.end),
            anchor,
          );
        }
      } else {
        // A timed task is a point unless the user planned a block for it, in
        // which case it occupies its hours exactly like an event does — that
        // is what a planned block IS. An unparseable time falls back to
        // midnight so the item ALWAYS gets a slot and never flows static
        // inside the positioned canvas (which would corrupt the grid).
        const m = minutesFromMidnight(item.entry.time ?? '');
        const end = minutesFromMidnight(item.entry.endTime ?? '');
        const startMin = m ?? 0;
        s = {
          startMin,
          endMin: end != null && end > startMin ? end : startMin,
        };
      }
      if (s) {
        spans.push(s);
        slotIdxs.push(idx);
      }
    });
    const positions = layoutDayColumn(spans, {
      startMin: dayStartMin,
      endMin: dayEndMin,
    });
    slotIdxs.forEach((idx, k) => map.set(idx, positions[k]));
    return map;
  }, [timedItems, anchor, dayStartMin, dayEndMin]);

  // Items ENTIRELY outside the visible window (placement 'before' / 'after')
  // aren't placed on the canvas: their listbox option is clipped (visually
  // hidden but still navigable, reading the real time off its label — exactly
  // like an all-day option), and the SIGHTED representation is a compact band
  // above (before) / below (after) the grid. Mirrors the .day-grid__allday
  // pattern. Built in time order; events AND timed tasks both land here.
  const outsideBands = useMemo(() => {
    const before: OutsideBandEntry[] = [];
    const after: OutsideBandEntry[] = [];
    timedItems.forEach((item, idx) => {
      const slot = slotByIdx.get(idx);
      if (!slot || slot.placement === 'in') return;
      let entry: OutsideBandEntry;
      if (item.kind === 'event') {
        const ev = item.event;
        // Cross-midnight event: its tail on day 2 runs 00:00–…, so show the
        // clamped THIS-DAY start (like the grid chip + aria-label do), not the
        // misleading absolute start.
        const startStr = multiDayInfo(ev, anchor)
          ? eventDayTimes(fmt, ev, anchor).startStr
          : fmt.format(new Date(ev.start), 'p');
        entry = {
          key: `ev-${eventInstanceKey(ev)}`,
          title: ev.title,
          time: startStr,
          colorHex: resolveEventColor(ev, calendarById, labelById).hex ?? undefined,
          onOpen: () => openEventDialog(ev),
        };
      } else {
        const task = item.task;
        const t0 = item.entry.time;
        entry = {
          key: `task-${task.id}`,
          title: task.title,
          time: t0 ? fmt.format(new Date(`${dayKey}T${t0}`), 'p') : '',
          colorHex:
            resolveTaskColor(task, taskListById, labelById, sectionColorById)
              .hex ?? undefined,
          onOpen: () => openTaskDialog(seriesTaskOf(task)),
        };
      }
      (slot.placement === 'before' ? before : after).push(entry);
    });
    return { before, after };
  }, [
    timedItems,
    slotByIdx,
    anchor,
    calendarById,
    labelById,
    taskListById,
    sectionColorById,
    dayKey,
    fmt,
    openEventDialog,
    openTaskDialog,
    seriesTaskOf,
  ]);

  // Window-boundary time as a localised "HH:MM" for the outside-band labels.
  // 1440 is the end-of-day sentinel (no real Date), so spell it literally.
  const clockAt = (min: number): string => {
    if (min >= MINUTES_PER_DAY) return '24:00';
    const hh = String(Math.floor(min / 60)).padStart(2, '0');
    const mm = String(min % 60).padStart(2, '0');
    return fmt.format(new Date(`${dayKey}T${hh}:${mm}:00`), 'p');
  };

  // All-day events have no hour placement, so they get no slot — their <li>
  // stays a (visually-hidden) option in the listbox for SR/keyboard, while the
  // sighted representation is this band above the grid. Mirrors WeekView's
  // clipped `--in-lane` option + visible all-day lane.
  const allDayEvents = useMemo(
    () =>
      timedItems.flatMap((it) =>
        it.kind === 'event' && it.event.all_day ? [it.event] : [],
      ),
    [timedItems],
  );

  /**
   * Everything the listbox holds: the timed items, then the day's UNDATED
   * tasks.
   *
   * Those tasks used to be buttons in a band of their own — one tab stop each,
   * outside the list, after it. So reading a day with a screen reader meant
   * arrowing the events, leaving the list, then tabbing through the tasks one
   * by one, and the two halves of "what is on today" answered to different
   * keys. They are options here now, and the band below stays as the SIGHTED
   * view of the same rows — the pattern the outside-the-window band already
   * uses.
   *
   * Appended rather than merged by time on purpose: they have no time. They
   * come after everything that does, which is also where the band draws them.
   *
   * The slot map is built from the TIMED items alone, so an appended index
   * simply has no slot — the option renders without a canvas position, exactly
   * as an all-day event does.
   */
  const listItems = useMemo(
    () => [
      ...timedItems,
      ...untimedTasks.map((entry) => ({
        kind: 'task' as const,
        task: entry.task,
        entry,
        sortKey: Number.POSITIVE_INFINITY,
      })),
    ],
    [timedItems, untimedTasks],
  );

  const [focusIndex, setFocusIndex] = useState(0);

  // If the day changes (or events arrive) and the previous focus index
  // is past the end of the new list, snap back to the last valid item.
  useEffect(() => {
    if (focusIndex >= listItems.length) {
      setFocusIndex(Math.max(0, listItems.length - 1));
    }
  }, [listItems.length, focusIndex]);

  // Loading indicator is gated on `showLoading` (the deferred
  // variant), not the raw `loading` flag. That way a sub-200ms
  // local fetch — which is what happens whenever the user switches
  // views with cached data — never flashes "Lädt …". Only genuine
  // waits (CalDAV cold start, slow iCal feed) cross the threshold
  // and surface the indicator + the SR announcement.
  // Restarted on every new day (see WeekView).
  const showLoading = useDeferredLoading(loading, 200, range.start.getTime());
  useEffect(() => {
    if (showLoading) announce(t('views.loading'));
  }, [showLoading, announce, t]);

  const idPrefix = useId();
  const itemId = useCallback(
    (i: number) => `${idPrefix}-item-${i}`,
    [idPrefix],
  );

  // The timed list is now a 24h-tall internal scroll region, and
  // aria-activedescendant (unlike a real DOM .focus()) does NOT auto-scroll the
  // active option into view — so an option on a scrolled-away hour would be
  // off-screen for sighted / low-vision keyboard users. Scroll it into view
  // whenever the active option (focusIndex) changes. Mirrors WeekView.
  useEffect(() => {
    // List mode is a normal vertical flow (.day-grid--flow has no internal
    // scroll region), so the active option is already in the page scroll — the
    // nudge would needlessly move the page. Only the grid's canvas needs it. An
    // all-day or outside-window option is clipped at static y0 (no positioned
    // slot), so scrolling THAT into view would yank the canvas to the top — skip
    // it (it's shown in its band); nudge only in-window options.
    if (
      listMode ||
      listItems.length === 0 ||
      slotByIdx.get(focusIndex)?.placement !== 'in'
    )
      return;
    document
      .getElementById(itemId(focusIndex))
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    // `dayKey` is a dep so switching to a different day always re-scrolls the
    // active option into view, even when the new day has the same item count
    // and focusIndex is unchanged (otherwise the effect wouldn't re-run).
  }, [focusIndex, itemId, listItems.length, dayKey, listMode, slotByIdx]);
  const listRef = useAutoFocus<HTMLUListElement>(!loading);

  // What a day change says (TODO B15 step 3). NVDA in the list reads only the
  // active entry, which keeps its place when the day changes, so after a day
  // change made with the focus in the list that entry names the new date in
  // front — and the week with it when the day lies in another week. Moving to
  // another entry, or leaving the list, drops it. Paged from outside the
  // list, the day is announced instead.
  const dayWeek = useMemo(
    () => calendarWeekOf(dayKey, weekStartsOn),
    [dayKey, weekStartsOn],
  );
  const [dayStep, dropDayStep] = useDayStepCue(
    dayKey,
    dayWeek.firstDay,
    listRef.current?.contains(document.activeElement) ?? false,
  );
  const dayWithWeek = (withWeek: boolean) =>
    withWeek
      ? t('views.day.dayWithWeek', {
          day: fmt.format(anchor, 'PPPP'),
          week: calendarWeekName(t, dayWeek),
        })
      : fmt.format(anchor, 'PPPP');
  const dayName = dayWithWeek(weekNumbers && dayStep.crossedWeek);
  // The page turn the day last moved at. Today pressed on today moves
  // nothing; it is said as the date alone, not with the week an older step
  // crossed.
  const [dayMovedAt, setDayMovedAt] = useState({ dayKey, pageTurn });
  let movedAt = dayMovedAt;
  if (dayMovedAt.dayKey !== dayKey) {
    movedAt = { dayKey, pageTurn };
    setDayMovedAt(movedAt);
  }
  const dayAnnouncement = dayWithWeek(
    weekNumbers && dayStep.crossedWeek && movedAt.pageTurn === pageTurn,
  );
  /** The name of entry `i`, with the new day in front where it carries it. */
  const withDayCue = (i: number, entry: string) =>
    dayStep.inWidget && i === focusIndex
      ? t('views.day.entryAfterDayChange', { day: dayName, entry })
      : entry;
  /** A move the user makes to another entry: the day was said, drop it. A
   *  key that cannot move (↑ on the first entry) moves nothing and drops
   *  nothing, or NVDA would read the same entry as if it were another. */
  const moveFocus = useCallback(
    (next: number) => {
      // The user's own move ends a jump's hold on the cursor.
      pendingFocusTask.current = null;
      if (next !== focusIndex) dropDayStep();
      setFocusIndex(next);
    },
    [dropDayStep, focusIndex],
  );

  // After a "go to the current task" jump: once the target day's list holds
  // the series task, park the cursor on its row, and keep it there while the
  // day's entries arrive — on a day not loaded yet the untimed task is listed
  // first and its events come after, and an index held alone would land on
  // an event, which Delete then offered to delete. Held, as in the week and
  // month views (`selectOnDay`), until the user moves, the day changes or
  // the task leaves the day after it was found (review round 2):
  // a day served from the cache counts as loaded at once, and the reload
  // behind it may still add an event above the task (review round 1). The
  // jump said the day itself, so the entry does not say it again.
  useEffect(() => {
    const target = pendingFocusTask.current;
    if (target == null) return;
    if (dayKey !== target.dayKey) {
      if (target.arrived) pendingFocusTask.current = null;
      return;
    }
    target.arrived = true;
    const idx = listItems.findIndex(
      (it) => it.kind === 'task' && it.task.id === target.taskId,
    );
    if (idx >= 0) {
      target.found = true;
      setFocusIndex(idx);
      dropDayStep();
    } else if (target.found) {
      // Found before and gone now (deleted, done and hidden): the cursor
      // stays a plain index, as `following` leaves it in the week view.
      pendingFocusTask.current = null;
    }
  }, [listItems, dayKey, dropDayStep]);
  usePageTurnAnnouncement(dayAnnouncement, listRef, { pending: loading });
  // A day change in the list onto a day whose entries were still loading:
  // the page turn left it to the list. Once they have settled, say the day if
  // the list stayed empty — once per day change, so deleting the day's last
  // entry later says nothing of the kind.
  const lastDay = useRef(dayKey);
  const awaitingDay = useRef<string | null>(null);
  useEffect(() => {
    if (lastDay.current !== dayKey) {
      lastDay.current = dayKey;
      awaitingDay.current = loading && dayStep.inWidget ? dayKey : null;
    }
    if (loading || awaitingDay.current !== dayKey) return;
    awaitingDay.current = null;
    if (dayStep.inWidget && listItems.length === 0) {
      announce(dayAnnouncement);
      dropDayStep();
    }
  }, [dayKey, loading, listItems.length, dayStep.inWidget, announce, dayAnnouncement, dropDayStep]);

  const [confirmTarget, setConfirmTarget] = useState<CalendarEvent | null>(
    null,
  );
  const [scopeTarget, setScopeTarget] = useState<CalendarEvent | null>(null);
  const [dayLogOpen, setDayLogOpen] = useState(false);

  // What this day was marked with. Read here rather than inside the dialog so
  // the heading can carry the summary while the dialog is shut — the whole
  // ask was an overview without opening anything.
  const { markers: dayMarkerVocabulary } = useDayMarkers();
  const [dayLog, setDayLogState] = useState<DayLog | null>(null);
  // Which read is current: paging days fires one per day, they contend for the
  // same DB lock, and an earlier one landing last would leave yesterday's
  // markers on today's heading with nothing to correct it.
  const dayLogSeq = useRef(0);
  const refreshDayLog = useCallback(async () => {
    const mine = (dayLogSeq.current += 1);
    try {
      const loaded = await getDayLog(dayKey);
      if (dayLogSeq.current === mine) setDayLogState(loaded);
    } catch {
      // A day that cannot be read simply says nothing — this is an
      // annotation, and a failed read must not take the view with it.
      if (dayLogSeq.current === mine) setDayLogState(null);
    }
  }, [dayKey]);
  useEffect(() => {
    void refreshDayLog();
  }, [refreshDayLog]);
  // The dialog's own close already re-reads; this covers the other two ways
  // this day can change under the view — a marker renamed in settings, and a
  // tick that arrived from another device on the last sync round.
  useDayMarkersChanged(() => {
    void refreshDayLog();
  });
  const daySymbols = useMemo(
    () => compactDaySummary(dayLog, dayMarkerVocabulary),
    [dayLog, dayMarkerVocabulary],
  );
  const daySpoken = useMemo(
    () =>
      spokenDaySummary(dayLog, dayMarkerVocabulary, t('dialogs.dayLog.summaryLead')),
    [dayLog, dayMarkerVocabulary, t],
  );

  // Drag-to-time: a task chip dropped onto the hour-grid canvas gets the
  // drop position's wall-clock time (snapped to 15 min) as its scheduled
  // day + time, so it turns into a timed chip right where it landed. Grid
  // mode only — the compact list has no time geometry to read a minute off.
  const [gridDragOver, setGridDragOver] = useState(false);
  // Where the current drag of one of OUR grid chips started (cleared on its
  // dragend). The browser can misfire a few-pixel drag out of a double-click
  // on a chip; the week planner's day-drop no-ops those via its same-day
  // check, but on the time path ANY drop writes a minute — so drops that
  // barely moved from this point are ignored (a deliberate reposition
  // travels at least a slot).
  const dragOriginRef = useRef<{ x: number; y: number } | null>(null);
  const handleGridDragOver = (e: React.DragEvent<HTMLElement>) => {
    if (listMode) return;
    // Events as well as tasks. The canvas used to accept only tasks, which is
    // why an event could be dragged (the chips have always been draggable) and
    // never dropped anywhere: a day view has only one day, so a move that
    // cannot change the TIME cannot change anything at all.
    const types = e.dataTransfer.types;
    if (!types.includes(TASK_DND_TYPE) && !types.includes(EVENT_DND_TYPE)) {
      return;
    }
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
    setGridDragOver(true);
  };
  const handleGridDragLeave = (e: React.DragEvent<HTMLElement>) => {
    // Moving between the canvas' own chips isn't a leave.
    if (
      e.relatedTarget instanceof Node &&
      e.currentTarget.contains(e.relatedTarget)
    ) {
      return;
    }
    setGridDragOver(false);
  };
  // A recurring event asks the §7.5 scope question before it moves, exactly as
  // the week planner does — "only this occurrence" and "the whole series" mean
  // very different things and a drag cannot express which.
  const [pendingEventDrop, setPendingEventDrop] = useState<{
    event: CalendarEvent;
    minute: number;
    /** The day it was dropped on, so the answer lands there even when the view
     *  has moved on meanwhile. */
    dayKey: string;
    /** Why moving the whole series was refused, when it was. */
    refused?: ShiftRefusal;
  } | null>(null);

  // Plain functions, like the drag handlers around them: `clockAt` is rebuilt
  // every render, so wrapping these in useCallback would memoise nothing.
  const performEventTimeDrop = async (
    ev: CalendarEvent,
    minute: number,
    scope: MoveCopyScope,
    targetDayKey: string,
    acceptsLoss = false,
  ) => {
    try {
      let back: string[] | undefined;
      const moved = await moveEventToSlot(
        ev,
        targetDayKey,
        minute,
        scope,
        calendarById.get(ev.calendar_id),
        {
          onSeriesSaved: (saved) => {
            back = saved.deletions_not_restored;
          },
          acceptsLoss,
          calendar: calendarById.get(ev.calendar_id),
        },
      );
      if (!moved) return; // dropped back on its own time — nothing happened
      // Deleted occurrences of the series that came back and could not be
      // deleted again (decision 253) are said in place of the plain move.
      announce(
        deletionsNotRestoredSentence(back, ev.title, i18n.language, t) ??
          t('views.eventMovedToTime', {
            title: ev.title,
            date: fmt.format(new Date(`${targetDayKey}T00:00:00`), 'PPP'),
            time: clockAt(minute),
          }),
      );
      invalidateData();
    } catch (err) {
      if (err instanceof CalendarReadOnlyError) {
        announce(t('views.readOnlyCalendar.moveRefused', { title: ev.title }));
        return;
      }
      if (err instanceof InvitationLockedError) {
        // 77a: only the organizer moves their meeting. Said, not silently
        // swallowed, and nothing was written.
        announce(t('dialogs.event.invitation.moveRefused', { title: ev.title }));
        return;
      }
      if (err instanceof SeriesShiftRefusedError) {
        if (isSeriesOccurrence(ev)) {
          // Ask again, offering only this occurrence.
          setPendingEventDrop({
            event: ev,
            minute,
            dayKey: targetDayKey,
            refused: err.reason,
          });
        } else {
          // The series' own row has no single occurrence to move instead.
          announce(
            t('dialogs.moveScope.refusedAnnouncement', {
              title: ev.title,
              reason: t(`dialogs.moveScope.refusal.${err.reason}`),
            }),
          );
        }
        return;
      }
      if (err instanceof SeriesNotLoadedError) {
        announce(t('dialogs.moveScope.seriesLoadFailed', { title: ev.title }));
        return;
      }
      if (err instanceof OriginalKeptError) {
        // The copy stands at the new slot; the occurrence it left could
        // not be skipped while the provider is busy (277).
        invalidateData();
        announce(
          originalKeptSentence(
            [{ title: err.title, original_left_in: err.calendarId }],
            (id) => calendars.find((c) => c.id === id)?.name,
            t,
          ) ?? eventWriteErrorMessage(err, t),
        );
        return;
      }
      // A move that would drop occurrences of the series asks, after the
      // scope question, in a dialog of its own (decision 250); yes moves it
      // again with the consent, on that write only. A view the user has
      // left cannot ask, and says the sentence below.
      const loss = exceptionsLossOf(err);
      if (
        loss &&
        !acceptsLoss &&
        askLoss(loss, ev.title, () => {
          void performEventTimeDrop(ev, minute, scope, targetDayKey, true);
        })
      ) {
        return;
      }
      // A move that failed may have landed in part — a carved-out copy
      // stands — so the grid reads again (decision 277).
      invalidateData();
      // In words, a provider's refusal included (decisions 243-253: a move
      // that would drop occurrences of the series says what and how many).
      announce(eventWriteErrorMessage(err, t));
    }
  };

  const handleEventTimeDrop = (ev: CalendarEvent, minute: number) => {
    if (refuseLockedDrag(ev)) return;
    if (isSeriesOccurrence(ev) || ev.recurrence?.rrule) {
      setPendingEventDrop({ event: ev, minute, dayKey });
      return;
    }
    void performEventTimeDrop(ev, minute, 'series', dayKey);
  };

  /** Minute of day the pointer let go on, from the canvas geometry. */
  const dropMinuteFrom = (e: React.DragEvent<HTMLElement>): number => {
    const rect = e.currentTarget.getBoundingClientRect();
    const fraction =
      rect.height > 0 ? (e.clientY - rect.top) / rect.height : 0;
    return dropMinuteInWindow(fraction, {
      startMin: dayStartMin,
      endMin: dayEndMin,
    });
  };

  /** A drag that ended within a few pixels of where it started — a
   *  double-click misfire, not a reposition. */
  const isMisfire = (e: React.DragEvent<HTMLElement>): boolean => {
    const origin = dragOriginRef.current;
    return (
      origin != null &&
      Math.abs(e.clientX - origin.x) < 8 &&
      Math.abs(e.clientY - origin.y) < 8
    );
  };

  const handleGridDrop = (e: React.DragEvent<HTMLElement>) => {
    setGridDragOver(false);
    if (listMode) return;
    const droppedEvent = readEventDrag(e.dataTransfer);
    if (droppedEvent) {
      e.preventDefault();
      if (isMisfire(e)) return;
      handleEventTimeDrop(droppedEvent, dropMinuteFrom(e));
      return;
    }
    const payload = readTaskDrag(e.dataTransfer);
    if (!payload) return;
    e.preventDefault();
    if (isMisfire(e)) {
      return;
    }
    const minute = dropMinuteFrom(e);
    const clock = `${String(Math.floor(minute / 60)).padStart(2, '0')}:${String(minute % 60).padStart(2, '0')}:00`;
    // Write the CURRENT row, not the dragstart snapshot — a sync refresh can
    // land mid-drag, and re-sending the stale snapshot with a fresh
    // updated_at would silently revert another device's edit.
    const current =
      tasks.find((row) => row.id === payload.task.id) ?? payload.task;
    void (async () => {
      try {
        // Google Tasks and Exchange keep whole days. Writing
        // the minute there succeeds and the value is gone by the next refresh,
        // so the drop takes the DAY — which those sources can hold — and says
        // that is what happened rather than announcing a time that will not
        // survive the trip.
        const keepsTime = canSetTaskTime(
          taskLists.find((l) => l.id === current.list_id),
        );
        if (keepsTime) {
          await scheduleTaskAtTime(current, dayKey, minute);
        } else {
          // The time goes with it. `scheduleTaskOnDay` keeps a time-of-day by
          // design — that is right for the week planner's day drop — but here
          // the announcement says the time was not kept, and an announcement
          // is the only feedback a screen-reader user gets. Leaving a stale
          // time behind would send the chip back to an hour nowhere near where
          // it was dropped while claiming otherwise. It is also the only way
          // left to clear a time the editor no longer offers on this list.
          await scheduleTaskOnDay(
            { ...current, scheduled_time: null, scheduled_end_time: null },
            dayKey,
          );
        }
        announce(
          t(keepsTime ? 'views.taskScheduledAtTime' : 'views.taskScheduledDayOnly', {
            title: current.title,
            date: fmt.format(new Date(`${dayKey}T00:00:00`), 'PPP'),
            time: fmt.format(new Date(`${dayKey}T${clock}`), 'p'),
          }),
        );
        invalidateData();
      } catch (err) {
        // The person dropped it: said, never only logged (decision 273).
        invalidateData();
        announce(writeErrorMessage(err, t));
      }
    })();
  };

  const performDelete = useCallback(
    async (
      ev: CalendarEvent,
      scope: 'occurrence' | 'this_and_future' | 'series',
      sendCancellations = false,
    ) => {
      try {
        const occIso = occurrenceIsoOf(ev);
        if (scope === 'occurrence' && occIso) {
          await skipOccurrenceByUser(
            seriesIdOf(ev),
            occIso,
            ev.calendar_id,
            sendCancellations,
            ev,
          );
          announce(
            t(
              sendCancellations
                ? 'dialogs.event.occurrenceCancelled'
                : 'dialogs.event.occurrenceDeleted',
              { title: ev.title },
            ),
          );
        } else if (scope === 'this_and_future' && occIso) {
          // At the first occurrence there is nothing to keep, and the whole
          // series goes; the sentence says which (decision 118).
          // Its cut can bring deleted occurrences back too (253): any that
          // could not be deleted again are said with it.
          const cut: { back?: readonly string[] } = {};
          const outcome = await deleteThisAndFuture(ev, occIso, sendCancellations, (saved) => {
            cut.back = saved.deletions_not_restored;
          });
          announce(
            withDeletionsNotRestored(
              t(thisAndFutureDeletedKey(outcome, sendCancellations), {
                title: ev.title,
              }),
              cut.back,
              i18n.language,
              t,
            ),
          );
        } else {
          await deleteEventByUser(seriesIdOf(ev), ev.calendar_id, sendCancellations);
          announce(
            t(
              sendCancellations
                ? 'dialogs.event.meetingCancelled'
                : 'dialogs.event.deleted',
              { title: ev.title },
            ),
          );
        }
        // The DeleteEventScope / Confirm dialogs are local view state,
        // not part of DialogState, so closing them won't trigger a
        // refetch automatically. Bump the data version ourselves so
        // useEvents re-reads after the mutation lands on the server.
        invalidateData();
      } catch (err) {
        // A delete that failed may have landed in part — a series cut short
        // — so the grid reads again (decision 277).
        invalidateData();
        // In words, as the editors say it: a provider's refusal included, such
        // as a cut on a clock Aperio cannot read (decision 256).
        announce(eventWriteErrorMessage(err, t));
      }
    },
    [announce, t, i18n.language, invalidateData],
  );

  /** Someone else's meeting does not move: said before a scope question
   *  nothing could answer (77a). */
  const refuseLockedDrag = useCallback(
    (ev: CalendarEvent): boolean => {
      const calendar = calendarById.get(ev.calendar_id);
      // A calendar Aperio cannot write to keeps its appointments where they
      // are: said before anything is asked or written.
      if (calendar?.read_only === true) {
        announce(t('views.readOnlyCalendar.moveRefused', { title: ev.title }));
        return true;
      }
      if (!invitationLocked(calendar, ev)) return false;
      announce(t('dialogs.event.invitation.moveRefused', { title: ev.title }));
      return true;
    },
    [calendarById, announce, t],
  );
  const { requestTaskDelete, taskDeleteDialog } = useTaskDeleteRequest();
  const requestDelete = useCallback((ev: CalendarEvent) => {
    // A calendar Aperio cannot write to: said, and nothing asked (the Delete
    // key; editor and menu offer no Delete there).
    if (calendarById.get(ev.calendar_id)?.read_only === true) {
      announce(t('views.readOnlyCalendar.deleteRefused', { title: ev.title }));
      return;
    }
    // Only an EXPANDED occurrence has a specific instance to delete, so only it
    // gets the occurrence-vs-series choice. A recurring MASTER row (e.g. an
    // unparseable RRULE that couldn't be expanded) has no single occurrence —
    // offering "this occurrence" there would fall through to a full-series
    // delete — so it takes the plain confirm (which deletes the series).
    if (isSeriesOccurrence(ev)) {
      setScopeTarget(ev);
    } else {
      setConfirmTarget(ev);
    }
  }, [calendarById, announce, t]);
  // The menu's hand-off points at this view's flow.
  requestDeleteRef.current = requestDelete;

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      const focusedItem = listItems[focusIndex];
      // Ctrl+D duplicates the focused event in place; Shift+M opens
      // the move/copy dialog. Bare keys cover the rest of the listbox
      // navigation. Both shortcuts are event-only — duplicating a
      // task deadline doesn't have a clear meaning, and Move/Copy of
      // tasks lives in TaskView.
      if (e.ctrlKey || e.metaKey) {
        if (e.key.toLowerCase() === 'd' && !e.shiftKey && !e.altKey) {
          e.preventDefault();
          if (focusedItem?.kind === 'event') {
            const ev = focusedItem.event;
            // A calendar Aperio cannot write to takes no copy of its own
            // appointment either: said, and nothing written.
            if (calendars.find((c) => c.id === ev.calendar_id)?.read_only === true) {
              announce(t('views.readOnlyCalendar.duplicateRefused', { title: ev.title }));
              return;
            }
            // One at a time: a second Ctrl+D while the first still reads or
            // writes would write the series twice.
            if (duplicating.current) return;
            duplicating.current = true;
            void duplicateEvent(ev, {
              wait: stepWriteWait((err) => duplicateFailedSentence(err, ev.title, t)),
              target: calendars.find((c) => c.id === ev.calendar_id),
              source: calendars.find((c) => c.id === ev.calendar_id),
            })
              .then(
                (source) => {
                  // Written outside the view's own dialogs: re-read explicitly.
                  invalidateData();
                  announce(duplicatedSentence(source, t));
                },
                (err: unknown) => {
                  // A failure may have written: what may stand shows on the next read.
                  invalidateData();
                  // Said in the dialog already where it waited (210).
                  if (!shownInNotice(err)) announce(duplicateFailedSentence(err, ev.title, t));
                },
              )
              .finally(() => {
                duplicating.current = false;
              });
          }
        }
        return;
      }
      if (e.altKey) return;
      if (e.shiftKey && e.key.toLowerCase() === 'm') {
        e.preventDefault();
        if (focusedItem?.kind === 'event') {
          openMoveCopy({ kind: 'event', event: focusedItem.event });
        }
        return;
      }
      if (listItems.length === 0) return;
      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault();
          moveFocus(Math.min(focusIndex + 1, listItems.length - 1));
          return;
        case 'ArrowUp':
          e.preventDefault();
          moveFocus(Math.max(focusIndex - 1, 0));
          return;
        case 'Home':
          e.preventDefault();
          moveFocus(0);
          return;
        case 'End':
          e.preventDefault();
          moveFocus(listItems.length - 1);
          return;
        case 'Enter': {
          // Enter always opens the editor — for events the
          // EventDialog, for tasks the TaskDialog.
          e.preventDefault();
          if (focusedItem?.kind === 'event') {
            openEventDialog(focusedItem.event);
          } else if (focusedItem?.kind === 'task') {
            // A projection opens its underlying series (seriesTaskOf).
            openTaskDialog(seriesTaskOf(focusedItem.task));
          }
          return;
        }
        case ' ':
        case 'Spacebar': {
          // Space opens events (no other meaningful action) but
          // toggles done/open on tasks. Matches TaskView's existing
          // Space-to-check convention and the user-visible
          // checkbox marker on the chip.
          e.preventDefault();
          if (focusedItem?.kind === 'event') {
            openEventDialog(focusedItem.event);
          } else if (
            focusedItem?.kind === 'task' &&
            // A read-only projection has no completion of its own — the current
            // instance owns it, so Space is a no-op here.
            !isRecurringProjection(focusedItem.task)
          ) {
            void toggleTaskStatus(focusedItem.task);
          }
          return;
        }
        case 'Delete':
        case 'Backspace': {
          e.preventDefault();
          // An event takes its own flow (a series asks which part); a task
          // asks and is deleted, as in the tasks view (Toni, 2026-12-16).
          if (focusedItem?.kind === 'event') {
            requestDelete(focusedItem.event);
          } else if (focusedItem?.kind === 'task') {
            requestTaskDelete(focusedItem.task);
          }
          return;
        }
        case 'ContextMenu':
        case 'F10': {
          if (e.key === 'F10' && !e.shiftKey) return;
          // Shift+F10 / Menu key: open the chip context menu near
          // the focused row, mirroring the platform convention.
          e.preventDefault();
          if (focusedItem) {
            const target = e.currentTarget as HTMLElement;
            const id = itemId(focusIndex);
            const node = target.ownerDocument?.getElementById(id);
            const rect = node?.getBoundingClientRect();
            const pos = rect
              ? { x: rect.left, y: rect.bottom }
              : undefined;
            if (focusedItem.kind === 'event') {
              void openEventMenu(focusedItem.event, pos);
            } else {
              void openAnyTaskMenu(focusedItem.task, pos);
            }
          }
          return;
        }
        default:
          return;
      }
    },
    [
      listItems,
      focusIndex,
      moveFocus,
      invalidateData,
      openEventDialog,
      openTaskDialog,
      openMoveCopy,
      announce,
      t,
      requestDelete,
      requestTaskDelete,
      toggleTaskStatus,
      seriesTaskOf,
      openEventMenu,
      openAnyTaskMenu,
      itemId,
      stepWriteWait,
      calendars,
    ],
  );

  const today = useMemo(() => new Date(), []);
  const isToday = isSameDay(today, anchor);

  return (
    <section className="view view--day" aria-label={fmt.format(anchor, 'PPPP')}>
      {/* Above the day, and only when there is something to ask: the whole
          proactive surface of event groups is one dismissible row. */}
      <GroupSuggestionNotice events={eventsToday} groups={groups} />
      <header className="view__header">
        {/* The summary rides the heading's own accessible name rather than
            standing as its own element. The ask was an overview from every
            view; paying a swipe per day for it would be the opposite of
            that. Sighted readers get the symbols beside the date. */}
        <h2
          aria-current={isToday ? 'date' : undefined}
          aria-label={
            daySpoken ? `${fmt.format(anchor, 'PPPP')}. ${daySpoken}` : undefined
          }
        >
          {fmt.format(anchor, 'PPPP')}
          {daySymbols && (
            <span className="view__day-markers" aria-hidden="true">
              {' '}
              {daySymbols}
            </span>
          )}
        </h2>
        <button
          type="button"
          className="form__action"
          onClick={() => setDayLogOpen(true)}
        >
          {t('dialogs.dayLog.openButton')}
        </button>
      </header>

      {showLoading && (
        <p className="view__loading" aria-hidden="true">
          {t('views.loading')}
        </p>
      )}

      {/* The timed list is a 24h-tall positioned hour-canvas (see .day-list in
          styles.css). A leading hour-ruler carries the hour numbers (00–23) so
          the time reads off the grid; the canvas + ruler scroll together as one
          internal region. Purely visual — the listbox keeps its role, IDs,
          aria-activedescendant and keyboard handlers unchanged. */}
      {/* All-day events sit above the hour-grid (they have no hour position).
          Decorative: each event also stays a clipped option in the listbox
          below, so SR/keyboard navigation reaches it on every day it covers. */}
      {!listMode && allDayEvents.length > 0 && (
        <div className="day-grid__allday" aria-hidden="true">
          {allDayEvents.map((ev) => {
            const color = resolveEventColor(ev, calendarById, labelById);
            return (
              <button
                key={`allday-${eventInstanceKey(ev)}`}
                type="button"
                tabIndex={-1}
                className="day-grid__allday-bar"
                style={
                  color.hex
                    ? ({ '--event-color': color.hex } as React.CSSProperties)
                    : undefined
                }
                onClick={() => openEventDialog(ev)}
              >
                <span className="day-grid__allday-title">{ev.title}</span>
              </button>
            );
          })}
        </div>
      )}

      {/* Events/tasks before the window start — a compact band above the grid
          (sighted view; the a11y is the clipped options in the listbox). */}
      {!listMode && (
        <OutsideBand
          entries={outsideBands.before}
          edge="before"
          label={t('views.day.outsideBefore', { time: clockAt(dayStartMin) })}
        />
      )}

      <div className={'day-grid' + (listMode ? ' day-grid--flow' : '')}>
        {/* Hour ruler — the hour numbers, read off the grid instead of the
            chips. aria-hidden; the time stays in each option's accessible
            label. Top-aligned with the canvas so the numbers line up with the
            gridlines; both scale to the visible window via the inline height.
            Grid mode only — the compact list reads the time off each option's
            label, not a ruler. */}
        {!listMode && (
          <div className="day-grid__ruler" aria-hidden="true">
            <div
              className="day-grid__ruler-scale"
              style={{ height: gridHeight }}
            >
              {rulerHours.map((h) => (
                <span
                  key={h}
                  className="day-grid__ruler-hour"
                  style={{
                    top: `${((h * 60 - dayStartMin) / windowMin) * 100}%`,
                  }}
                >
                  {String(h).padStart(2, '0')}
                </span>
              ))}
            </div>
          </div>
        )}
        <ul
          ref={listRef}
          role="listbox"
          data-region-target
          tabIndex={0}
          aria-label={t('views.day.eventList')}
          // Grid mode: the canvas height + gridline offset scale to the visible
          // window (inline, so a React custom prop in calc() can't silently fail).
          // List mode: no positioned canvas — let .day-list--flow drive height.
          style={
            listMode
              ? undefined
              : { height: gridHeight, backgroundPositionY: gridLineOffset }
          }
          aria-activedescendant={
            listItems.length > 0 ? itemId(focusIndex) : undefined
          }
          onKeyDown={handleKeyDown}
          onBlur={(e) => {
            // The day was said; coming back, the entry need not say it again.
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
              dropDayStep();
            }
          }}
          onDragOver={handleGridDragOver}
          onDragLeave={handleGridDragLeave}
          onDrop={handleGridDrop}
          className={
            'day-list' +
            (listMode ? ' day-list--flow' : '') +
            (gridDragOver ? ' day-list--drag-over' : '')
          }
        >
        {listItems.length === 0 ? (
          <li role="presentation" className="day-list__empty">
            {t('views.day.empty')}
          </li>
        ) : (
          listItems.map((item, i) => {
            const focused = i === focusIndex;
            // Absolute slot inside the 24h canvas (every timed item has one —
            // see slotByIdx). Positioning is purely visual; the <li> keeps its
            // option role, id, aria-selected and DOM position unchanged. In
            // list mode there's no canvas — the option flows normally and is
            // sized inline instead (events by a STRICT duration height, tasks by
            // effort), so suppress the slot here.
            const slot = listMode ? undefined : slotByIdx.get(i);
            // In-window → positioned canvas slot. Outside the window → the
            // option is clipped (the band above/below is the sighted view).
            const slotIn = slot?.placement === 'in';
            const slotOut = slot != null && slot.placement !== 'in';
            if (item.kind === 'task') {
              const task = item.task;
              // A read-only future occurrence of a recurring task — no
              // drag/toggle/menu; it opens its series on activate.
              const projection = isRecurringProjection(task);
              // The effective time-of-day is the core's answer on the day
              // row: scheduled_time when on the scheduled day, deadline_time
              // when on the deadline day, the schedule winning on a same-day
              // collision.
              const timeOnDay = item.entry.time;
              // A planned block reads as a span, the same shape an event
              // announces — "09:00 to 10:30" rather than a bare start, which
              // would leave a listener with no idea how long the day's plan
              // takes.
              const endOnDay = item.entry.endTime;
              const timeStr = timeOnDay
                ? endOnDay
                  ? t('views.timeRange', {
                      start: fmt.format(new Date(`${dayKey}T${timeOnDay}`), 'p'),
                      end: fmt.format(new Date(`${dayKey}T${endOnDay}`), 'p'),
                    })
                  : fmt.format(new Date(`${dayKey}T${timeOnDay}`), 'p')
                : '';
              const color = resolveTaskColor(
                task,
                taskListById,
                labelById,
                sectionColorById,
              );
              const state = t(statusI18nKey(task.status));
              const priorityGlyph = priorityMarker(task.priority, priorityScale);
              const effortMod = visualEffortSizing
                ? effortSizeModifier(task.effort)
                : '';
              return (
                <li
                  key={`task-${task.id}`}
                  id={itemId(i)}
                  role="option"
                  aria-selected={focused}
                  aria-label={withDayCue(
                    i,
                    t('views.day.taskLabel', {
                      title: task.title,
                      time: timeStr,
                      state,
                      priority: prioritySuffix(t, task.priority, priorityScale),
                      progress: subtaskProgressSuffix(t, task.id, tasks),
                      assignee: assigneeSuffix(t, task.assignees),
                    }) +
                      subtaskParentSuffix(t, task, tasks) +
                      effortSuffix(t, task.effort) +
                      (task.recurrence ? t('views.tasks.recurringOccurrence') : ''),
                  )}
                  className={
                    'day-list__item day-list__item--task' +
                    (focused ? ' day-list__item--focused' : '') +
                    (projection ? ' day-list__item--projection' : '') +
                    ` day-list__item--${task.status.replace('_', '-')}` +
                    // Deliberately reuses the `day-task--effort-*` size family
                    // (not a `day-list__item--*` one) so both DayView task
                    // surfaces — this agenda row + the grid chip — resize
                    // identically by effort.
                    (effortMod ? ` day-task--effort-${effortMod}` : '') +
                    (slotIn ? ' day-list__slot' : '') +
                    (slotOut ? ' day-list__item--outside' : '') +
                    // No slot, no outside band, and a positioned canvas to sit
                    // in: an UNDATED task. Clipped like an all-day event — it
                    // stays a navigable option, and the band under the grid is
                    // where a sighted user sees it. In list mode there is no
                    // canvas, so it flows as a plain visible row.
                    (!slotIn && !slotOut && !listMode
                      ? ' day-list__item--allday'
                      : '')
                  }
                  style={{
                    ...(slotIn && slot
                      ? slotStyle(
                          slot,
                          slotMinFraction * effortSlotFactor(effortMod),
                        )
                      : {}),
                    ...(color.hex
                      ? ({ '--event-color': color.hex } as React.CSSProperties)
                      : {}),
                  }}
                  // A projection is read-only: not draggable, opens its series
                  // (never toggles; its menu is the reduced projection one) on activate.
                  draggable={!projection}
                  onDragStart={
                    projection
                      ? undefined
                      : (dev) => {
                          setTaskDrag(
                            dev.dataTransfer,
                            task,
                            tasks.filter((c) => c.parent_id === task.id),
                          );
                          dragOriginRef.current = {
                            x: dev.clientX,
                            y: dev.clientY,
                          };
                        }
                  }
                  onDragEnd={
                    projection
                      ? undefined
                      : () => {
                          dragOriginRef.current = null;
                        }
                  }
                  onClick={() => moveFocus(i)}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    openTaskDialog(seriesTaskOf(task));
                  }}
                  onContextMenu={(ev) => {
                    ev.preventDefault();
                    ev.stopPropagation();
                    moveFocus(i);
                    void openAnyTaskMenu(task);
                  }}
                >
                  {/* GRID mode: time is read off the hour-ruler, so the option
                      is title-only (a short option's one visible line is the
                      title, not clipped). LIST mode gates the ruler off, so
                      restore a small visible time-of-day. aria-hidden — the full
                      time already lives in the aria-label above. */}
                  {listMode && timeStr && (
                    <span className="day-list__time" aria-hidden="true">
                      {timeStr}
                    </span>
                  )}
                  <span className="day-list__title">
                    <span
                      className={
                        'day-task__marker' +
                        (projection ? '' : ' day-task__marker--clickable')
                      }
                      aria-hidden="true"
                      // Mouse: clicking the marker toggles the task
                      // without selecting the row, so users don't
                      // have to round-trip through the dialog just
                      // to check something off. A read-only projection shows a
                      // recurrence glyph instead (its completion lives on the
                      // current instance).
                      onClick={
                        projection
                          ? undefined
                          : (ev) => {
                              ev.stopPropagation();
                              void toggleTaskStatus(task);
                            }
                      }
                    >
                      {projection ? '↻' : statusMarker(task.status)}{' '}
                    </span>
                    {task.parent_id ? '↳ ' : ''}
                    {task.title}
                    {priorityGlyph && (
                      <span className="day-task__priority" aria-hidden="true">
                        {' '}
                        {priorityGlyph}
                      </span>
                    )}
                  </span>
                </li>
              );
            }
            const ev = item.event;
            const cal = calendarById.get(ev.calendar_id);
            const color = resolveEventColor(ev, calendarById, labelById);
            const span = multiDayInfo(ev, anchor);
            // A TIMED event that crosses midnight (`span` non-null) must show the
            // THIS-day clamped portion, not the absolute instants: the next-day
            // tail should read "00:00 – 01:00", not the confusing absolute
            // "23:00 – 01:00", and the start day "23:00 – 24:00". A single-day
            // timed event keeps the absolute start/end. (All-day events ignore
            // these — their visible row reads "all day".)
            const { startStr, endStr } =
              span && !ev.all_day
                ? eventDayTimes(fmt, ev, anchor)
                : {
                    startStr: fmt.format(new Date(ev.start), 'p'),
                    endStr: fmt.format(new Date(ev.end), 'p'),
                  };
            const ariaBase = t('views.day.eventLabel', {
              title: ev.title,
              start: startStr,
              end: endStr,
              calendar: cal?.name ?? '—',
            });
            // What this row stands for, if it stands for more than itself.
            // The count comes from the group, so a copy in a switched-off
            // calendar is still counted — that is what makes it match the
            // user's own memory of how many copies they keep.
            const groupRow = groupRowOf.get(eventInstanceKey(ev));
            const groupSuffix = groupRow?.group
              ? groupRow.diverged
                ? t('views.eventGroupDivergedSuffix', {
                    count: groupRow.otherMembers,
                  })
                : t('views.eventGroupSuffix', {
                    count: groupRow.otherMembers,
                    calendars: groupRow.calendarIds
                      .map((id) => calendarById.get(id)?.name ?? id)
                      .join(', '),
                  })
              : '';
            const badge = groupRow ? groupBadge(groupRow) : null;
            const aria =
              (span
                ? ariaBase +
                  t('views.multiDaySuffix', {
                    day: span.dayIndex,
                    total: span.totalDays,
                  })
                : ariaBase) +
              groupSuffix +
              (ev.cancelled ? t('views.eventCancelledSuffix') : '');
            // In LIST mode a timed event gets a STRICT duration-scaled height via
            // eventBlockFactor (so the height reads duration; a long title clips
            // rather than inflating a short event); an all-day event renders as a
            // plain row (no clip, no height). In grid mode this stays unused (the
            // slot drives geometry).
            const evSpan =
              listMode && !ev.all_day
                ? eventSpanForDay(new Date(ev.start), new Date(ev.end), anchor)
                : null;
            const listHeight = evSpan
              ? `${
                  eventBlockFactor(evSpan.endMin - evSpan.startMin) *
                  DAY_LIST_BLOCK_BASE_REM
                }rem`
              : undefined;
            return (
              <li
                key={eventInstanceKey(ev)}
                id={itemId(i)}
                role="option"
                aria-selected={focused}
                aria-label={withDayCue(i, aria)}
                // List mode clips the visible title to the duration height — give
                // sighted users the full title on hover (SR users already get it
                // from the aria-label above).
                title={listMode ? ev.title : undefined}
                className={
                  'day-list__item' +
                  (focused ? ' day-list__item--focused' : '') +
                  (ev.cancelled ? ' day-list__item--cancelled' : '') +
                  (span ? ' day-list__item--multiday' : '') +
                  // Timed → absolute slot in the canvas. All-day in GRID mode →
                  // no slot, so clip the <li> (it stays a navigable option; the
                  // sighted view is the .day-grid__allday band above) instead of
                  // letting it flow static and collide with the 00:00 chips. In
                  // LIST mode there's no band, so the all-day option stays a
                  // plain visible row (no clip).
                  (slotIn
                    ? ' day-list__slot'
                    : (slotOut || (ev.all_day && !listMode))
                      ? slotOut
                        ? ' day-list__item--outside'
                        : ' day-list__item--allday'
                      : '')
                }
                style={{
                  ...(slotIn && slot ? slotStyle(slot, slotMinFraction) : {}),
                  // List mode: a STRICT duration-driven height (not min-height),
                  // so the row both fills the reserved space AND can't be inflated
                  // past its duration by a long title — the title wraps on one flow
                  // and is clipped (full text in the aria-label + the title
                  // tooltip). Grid mode leaves listHeight undefined (the slot drives
                  // height).
                  ...(listHeight ? { height: listHeight } : {}),
                  ...(color.hex
                    ? ({ '--event-color': color.hex } as React.CSSProperties)
                    : {}),
                }}
                draggable
                onDragStart={(dev) => {
                  setEventDrag(dev.dataTransfer, ev);
                }}
                onClick={() => moveFocus(i)}
                onDoubleClick={(dcev) => {
                  // Open the editor, mirroring the task chips (single click
                  // just moves focus; the keyboard path is Enter).
                  dcev.stopPropagation();
                  moveFocus(i);
                  openEventDialog(ev);
                }}
                onContextMenu={(cmev) => {
                  cmev.preventDefault();
                  cmev.stopPropagation();
                  moveFocus(i);
                  void openEventMenu(ev);
                }}
              >
                {/* GRID mode: time is read off the hour-ruler, so the option is
                    title-only. LIST mode gates the ruler off, so restore a small
                    visible start–end range (or "all day"). aria-hidden — the
                    full range already lives in the aria-label above. */}
                {listMode && (
                  <span className="day-list__time" aria-hidden="true">
                    {ev.all_day ? t('views.allDay') : `${startStr} – ${endStr}`}
                  </span>
                )}
                <span className="day-list__title">
                  {ev.title}
                  {span && (
                    <span className="day-list__span">
                      {' '}
                      {t('views.multiDayCompact', {
                        day: span.dayIndex,
                        total: span.totalDays,
                      })}
                    </span>
                  )}
                  {/* Folding was audible and invisible: the label said "an
                      appointment with 2 others", the screen showed an ordinary
                      row. `aria-hidden`, because the label already says it in
                      words. */}
                  {badge && (
                    <span
                      className={
                        'day-list__group' +
                        (groupRow?.diverged ? ' day-list__group--diverged' : '')
                      }
                      aria-hidden="true"
                    >
                      {' '}
                      {badge}
                    </span>
                  )}
                </span>
              </li>
            );
          })
        )}
        </ul>
      </div>

      {/* Events/tasks after the window end — a compact band below the grid
          (mirror of the before-band above). */}
      {!listMode && (
        <OutsideBand
          entries={outsideBands.after}
          edge="after"
          label={t('views.day.outsideAfter', { time: clockAt(dayEndMin) })}
        />
      )}

      {/* §9.4 untimed tasks — always BELOW the grid (per Toni: the task band
          stays under the grid, not above it). GRID mode styles them as a compact
          band (`variant="band"`), LIST mode as the pre-grid full-width section.
          This is the SIGHTED half only: every one of these tasks is also an
          option in the listbox above (appended after the timed items), which is
          where the keyboard and the screen reader meet it — so the section is
          `aria-hidden` and its chips are not tab stops. Tasks with a concrete
          deadline_time were already interleaved with events in the listbox
          (sorted by time), so only scheduled-only tasks and By-window
          intermediate days surface here. Click opens the TaskDialog; status
          toggles via the marker. */}
      {untimedTasks.length > 0 && (
        <DayUntimedTasks
          variant={listMode ? 'section' : 'band'}
          entries={untimedTasks}
          allTasks={tasks}
          fmt={fmt}
          t={t}
          taskListById={taskListById}
          labelById={labelById}
          sectionColorById={sectionColorById}
          visualEffortSizing={visualEffortSizing}
          priorityScale={priorityScale}
          onToggle={toggleTaskStatus}
          onOpen={openTaskDialog}
          onContextMenu={openAnyTaskMenu}
        />
      )}

      <DeleteEventConfirm
        event={confirmTarget}
        onClose={() => setConfirmTarget(null)}
        onDelete={(ev, send) => void performDelete(ev, 'series', send)}
      />
      {taskDeleteDialog}

      {/* Dropping a recurring event on a new time asks the same §7.5 question
          the week planner asks — a drag cannot say whether the user meant this
          one occurrence or every one of them. */}
      <MoveEventScopeDialog
        isOpen={pendingEventDrop !== null}
        onClose={() => setPendingEventDrop(null)}
        title={pendingEventDrop?.event.title ?? ''}
        refused={pendingEventDrop?.refused ?? null}
        onOccurrence={() => {
          if (pendingEventDrop) {
            void performEventTimeDrop(
              pendingEventDrop.event,
              pendingEventDrop.minute,
              'occurrence',
              pendingEventDrop.dayKey,
            );
          }
        }}
        onSeries={() => {
          if (pendingEventDrop) {
            void performEventTimeDrop(
              pendingEventDrop.event,
              pendingEventDrop.minute,
              'series',
              pendingEventDrop.dayKey,
            );
          }
        }}
      />
      {lossDialog}

      <DayLogDialog
        isOpen={dayLogOpen}
        onClose={() => {
          setDayLogOpen(false);
          void refreshDayLog();
        }}
        day={dayKey}
        dayLabel={fmt.format(anchor, 'PPPP')}
      />

      <DeleteEventScopeDialog
        isOpen={scopeTarget !== null}
        onClose={() => setScopeTarget(null)}
        title={scopeTarget?.title ?? ''}
        event={scopeTarget}
        onOccurrence={(send) => {
          if (scopeTarget) void performDelete(scopeTarget, 'occurrence', send);
        }}
        onThisAndFuture={(send) => {
          if (scopeTarget)
            void performDelete(scopeTarget, 'this_and_future', send);
        }}
        onSeries={(send) => {
          if (scopeTarget) void performDelete(scopeTarget, 'series', send);
        }}
      />
    </section>
  );
}

/**
 * §9.4 untimed-task chips for the day surface. Rendered in one of two
 * places depending on `dayViewMode`:
 *
 *  - `variant="band"` (GRID mode): a compact horizontal flex-wrap bar
 *    ABOVE the hour-grid, styled like the all-day band — so a sighted
 *    user finds the untimed work at the top instead of scrolling past
 *    the whole 24h canvas.
 *  - `variant="section"` (LIST mode): the original dedicated section
 *    BELOW the list (unchanged pre-grid placement).
 *
 * The chips themselves are byte-for-byte identical between the two
 * variants — same `<button className="day-task">`, same a11y label
 * (incl. the effort suffix), same keyboard / mouse / drag / context
 * handlers. They are plain Tab-order buttons in BOTH cases (NOT part
 * of the listbox aria-activedescendant nav). Only the wrapping
 * container + its CSS differ. Factored here so the markup isn't
 * duplicated across the two render sites in DayView.
 */
function DayUntimedTasks({
  variant,
  entries,
  allTasks,
  fmt,
  t,
  taskListById,
  labelById,
  sectionColorById,
  visualEffortSizing,
  priorityScale,
  onToggle,
  onOpen,
  onContextMenu,
}: {
  variant: 'band' | 'section';
  entries: DayTaskEntry[];
  allTasks: Task[];
  fmt: ReturnType<typeof useDateFormat>;
  t: ReturnType<typeof useTranslation>['t'];
  taskListById: Map<string, TaskList>;
  labelById: Map<string, ColorLabel>;
  sectionColorById: Map<string, string>;
  visualEffortSizing: boolean;
  priorityScale: PriorityScale;
  onToggle: (task: Task) => void | Promise<void>;
  onOpen: (task: Task) => void;
  onContextMenu: (
    task: Task,
    position?: { x: number; y: number },
  ) => void | Promise<void>;
}) {
  return (
    <section
      className={
        'day-tasks' + (variant === 'band' ? ' day-tasks--band' : '')
      }
      // The SIGHTED view of rows that are also options in the listbox above —
      // the same split the outside-the-window band uses. Every one of these
      // tasks is reachable there with the arrow keys and reads with its state,
      // priority and progress; leaving them here as well would put each of
      // them in the tab order a second time, and answer "what is on today" in
      // two places that a reader has to visit separately.
      aria-hidden="true"
    >
      <h3 className="day-tasks__heading">{t('views.day.tasksHeading')}</h3>
      <ul className="day-tasks__list">
        {entries.map(({ task, deadlineChip }) => {
          // "Due here" when the task is on this day because of its
          // deadline (not its scheduled day) — that chip is the
          // deadline marker ("fällig bis …"). A task scheduled today
          // stays a plain work chip even with a later deadline. The
          // core says which, with the day row.
          const isBy = deadlineChip;
          // The scheduled chip now also announces its deadline (the
          // deadline-day duplicate is suppressed in filterTasksOnDay), so
          // use the "fällig bis …" label whenever the task carries a
          // deadline — not only on a pure deadline marker.
          const hasDeadline = task.deadline_date != null;
          const labelKey = hasDeadline
            ? 'views.week.taskChipBy'
            : 'views.week.taskChip';
          // Visible deadline badge on the SCHEDULED chip (a deadline-only
          // marker, `isBy`, already sits on its own day so it needs none).
          const deadlineBadge =
            !isBy && task.deadline_date
              ? fmt.format(new Date(`${task.deadline_date}T00:00:00`), 'P')
              : '';
          const color = resolveTaskColor(
            task,
            taskListById,
            labelById,
            sectionColorById,
          );
          const state = t(statusI18nKey(task.status));
          const priorityGlyph = priorityMarker(task.priority, priorityScale);
          const effortMod = visualEffortSizing
            ? effortSizeModifier(task.effort)
            : '';
          // A read-only future occurrence of a recurring task — a preview only:
          // no drag/complete (menu = the reduced projection one), and it opens its underlying series (resolved
          // from allTasks) on activate. recurringSeriesTaskId strips the
          // occurrence suffix; the base task is always in allTasks.
          const projection = isRecurringProjection(task);
          const seriesTask = projection
            ? allTasks.find((x) => x.id === recurringSeriesTaskId(task.id)) ?? task
            : task;
          return (
            <li key={task.id} className="day-tasks__item">
              <button
                type="button"
                // Not a tab stop: the listbox option above is where the
                // keyboard and the screen reader meet this task.
                tabIndex={-1}
                className={
                  'day-task' +
                  (projection ? ' day-task--projection' : '') +
                  ` day-task--${task.status.replace('_', '-')}` +
                  (isBy ? ' day-task--by' : '') +
                  (effortMod ? ` day-task--effort-${effortMod}` : '')
                }
                // Default <button> would fire onClick on both
                // Space and Enter. We need different actions:
                // Space toggles done (matches the visual ☐/☑),
                // Enter opens the editor. Intercept here.
                onKeyDown={(ev) => {
                  if (ev.key === ' ' || ev.key === 'Spacebar') {
                    ev.preventDefault();
                    // A projection has no completion of its own — no-op.
                    if (!projection) void onToggle(task);
                  } else if (ev.key === 'Enter') {
                    ev.preventDefault();
                    onOpen(seriesTask);
                  } else if (
                    ev.key === 'ContextMenu' ||
                    (ev.shiftKey && ev.key === 'F10')
                  ) {
                    ev.preventDefault();
                    // A projection gets its own reduced menu — the handler
                    // dispatches on the task's kind.
                    const rect = (
                      ev.currentTarget as HTMLElement
                    ).getBoundingClientRect();
                    void onContextMenu(task, {
                      x: rect.left,
                      y: rect.bottom,
                    });
                  }
                }}
                onDoubleClick={(e) => {
                  e.stopPropagation();
                  onOpen(seriesTask);
                }}
                onContextMenu={(ev) => {
                  ev.preventDefault();
                  ev.stopPropagation();
                  void onContextMenu(task);
                }}
                // Drag-to-reschedule is a band-only affordance: the
                // pre-grid LIST section never carried it, so keep that
                // surface byte-for-byte (no drag) and only the compact
                // grid-mode band gets the draggable chip, matching how
                // the grid's other task chips drag. A projection is never
                // draggable (read-only).
                draggable={variant === 'band' && !projection}
                onDragStart={
                  variant === 'band' && !projection
                    ? (dev) => {
                        setTaskDrag(
                          dev.dataTransfer,
                          task,
                          allTasks.filter((c) => c.parent_id === task.id),
                        );
                      }
                    : undefined
                }
                style={
                  color.hex
                    ? ({
                        '--event-color': color.hex,
                      } as React.CSSProperties)
                    : undefined
                }
                aria-label={
                  t(labelKey, {
                    title: task.title,
                    deadline: task.deadline_date
                      ? fmt.format(
                          new Date(`${task.deadline_date}T00:00:00`),
                          'PPP',
                        )
                      : '',
                    state,
                    priority: prioritySuffix(t, task.priority, priorityScale),
                    progress: subtaskProgressSuffix(t, task.id, allTasks),
                    assignee: assigneeSuffix(t, task.assignees),
                  }) +
                  subtaskParentSuffix(t, task, allTasks) +
                  effortSuffix(t, task.effort) +
                  (task.recurrence ? t('views.tasks.recurringOccurrence') : '')
                }
              >
                <span
                  className={
                    'day-task__marker' +
                    (projection ? '' : ' day-task__marker--clickable')
                  }
                  aria-hidden="true"
                  onClick={
                    projection
                      ? undefined
                      : (ev) => {
                          ev.stopPropagation();
                          void onToggle(task);
                        }
                  }
                >
                  {projection ? '↻' : statusMarker(task.status)}
                </span>
                <span className="day-task__title">
                  {task.parent_id ? '↳ ' : ''}
                  {task.title}
                </span>
                {priorityGlyph && (
                  <span className="day-task__priority" aria-hidden="true">
                    {priorityGlyph}
                  </span>
                )}
                {deadlineBadge && (
                  <span className="day-task__deadline" aria-hidden="true">
                    {t('views.week.taskChipDeadlineBadge', {
                      deadline: deadlineBadge,
                    })}
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
