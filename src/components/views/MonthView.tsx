import { Fragment, useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  addDays,
  endOfMonth,
  endOfWeek,
  isSameDay,
  isSameMonth,
  startOfMonth,
  startOfWeek,
} from 'date-fns';

import { useAnnouncer } from '../../a11y/announcerContext';
import { useAutoFocus } from '../../hooks/useAutoFocus';
import { useDayStepCue } from '../../hooks/useDayStepCue';
import { usePageTurnAnnouncement } from '../../hooks/usePageTurnAnnouncement';
import { useDeferredLoading } from '../../hooks/useDeferredLoading';
import { useEventTabNavigation } from '../../hooks/useEventTabNavigation';
import {
  assigneeSuffix,
  calendarWeekName,
  calendarWeeks,
  type CollapsedRow,
  collapseEventGroups,
  daysCoveredKeys,
  deletionsNotRestoredSentence,
  effortSizeModifier,
  effortSuffix,
  eventInstanceKey,
  eventWriteErrorMessage,
  exceptionsLossOf,
  goesBy,
  groupBadge,
  invitationLocked,
  isSeriesOccurrence,
  localDateKey,
  multiDayInfo,
  occurrenceIsoOf,
  originalKeptSentence,
  pendingSuffix,
  priorityMarker,
  prioritySuffix,
  seriesIdOf,
  lastingKey,
  statusI18nKey,
  statusMarker,
  subtaskParentSuffix,
  subtaskProgressSuffix,
  writeErrorMessage,
  SeriesNotLoadedError,
} from '@aperio/shared';
import { useDateFormat } from '../../intl/dateFormat';
import {
  labelsLookup,
  resolveEventColor,
  resolveTaskColor,
} from '../../intl/eventColor';
import { buildAllDayBars, eventDayTimes } from '../../intl/multiDay';
import {
  expandScheduledRecurringTasks,
  groupTasksByDay,
  isRecurringProjection,
  recurringSeriesTaskId,
} from '../../intl/taskDay';
import { useCurrentUserByList } from '../../state/currentUser';
import { useTaskCascadeEnabled } from '../../state/taskCascadeContext';
import { DayCheckInButton } from '../DayCheckInButton';
import { useDayLogSummaries } from '../../state/useDayLogSummaries';
import { useCalendarStore } from '../../state/calendarStoreContext';
import { useChipContextMenu } from '../../state/useChipContextMenu';
import { useDialogState } from '../../state/dialogStateContext';
import { useEvents } from '../../state/useEvents';
import { useEventGroups } from '../../state/useEventGroups';
import { useTaskDeleteRequest } from '../../state/useTaskDeleteRequest';
import { useTasks } from '../../state/useTasks';
import {
  deletedOrWaiting,
  followingDeletedOrWaiting,
  withWaiting,
} from '../../state/waitingWords';
import { useTaskListShowCompleted } from '../../state/useTaskListShowCompleted';
import { useTaskStatusToggle } from '../../state/useTaskStatusToggle';
import { useViewState } from '../../state/viewStateContext';
import { visibleRange, type WeekStart } from '../../state/viewMath';
import type { CalendarEvent, Task } from '../../api/types';
import { BacklogRail } from '../BacklogRail';
import { dayDropSentence, withLandedAfter } from './dayDropSentence';
import { DeleteEventConfirm } from '../DeleteEventConfirm';
import { DeleteEventScopeDialog } from '../DeleteEventScopeDialog';
import { PendingGlyph } from '../PendingGlyph';
import {
  deleteEventByUser,
  skipOccurrenceByUser,
} from '../../state/invitationSendOffers';
import { deleteThisAndFuture } from '../../state/deleteSeriesFromOccurrence';
import {
  EVENT_DND_TYPE,
  CalendarReadOnlyError,
  InvitationLockedError,
  moveEventToDay,
  readEventDrag,
  readTaskDrag,
  scheduleTaskOnDay,
  setEventDrag,
  setTaskDrag,
  TASK_DND_TYPE,
  type MoveCopyScope,
  OriginalKeptError,
  SeriesShiftRefusedError,
  type ShiftRefusal,
} from '../../state/moveActions';
import { MoveEventScopeDialog } from '../MoveEventScopeDialog';
import { useExceptionsLossQuestion } from '../ExceptionsLossQuestion';

/**
 * Month view — six-week calendar grid (DESIGN.md section 3.3,
 * Monatsansicht).
 *
 * Uses the same `aria-activedescendant` focus model as WeekView:
 * DOM focus stays on the grid container, the active cell is referenced
 * by id, the highlight is a CSS class on that cell. See WeekView for
 * the rationale.
 *
 * Keyboard model: Left/Right shift the anchor by one day, Up/Down by
 * seven days, Home / End jump to the start / end of the current row, and
 * PageUp/PageDown step a whole month. Ctrl-modified arrows are handled
 * by the global shortcut layer.
 */

/** A chip in a month-grid day cell: an event or a task scheduled/due that
 *  day. The discriminated union lets the render loop, the focus index and
 *  the aria-activedescendant keyboard nav agree on which chip is focused —
 *  mirroring WeekView's `DayItem` so Tab walks events *and* tasks. */
type MonthDayItem =
  | { kind: 'event'; id: string; title: string; event: CalendarEvent }
  | { kind: 'task'; id: string; title: string; task: Task; isBy: boolean };

export function MonthView() {
  const { t, i18n } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { ask: askLoss, dialog: lossDialog } = useExceptionsLossQuestion();
  const { anchor, setAnchor, goPrev, goNext, weekStartsOn, weekNumbers } =
    useViewState();
  const { openEventDialog, openTaskDialog, openCreateChooser, invalidateData } =
    useDialogState();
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

  const cells = useMemo(
    () => buildMonthGrid(anchor, weekStartsOn),
    [anchor, weekStartsOn],
  );
  // Each row's calendar week, from the core (`cal_core::calendar_week`): one
  // question for the whole grid. A row begins on the week start, so its first
  // day is the week's.
  const rowWeeks = useMemo(
    () =>
      calendarWeeks(
        cells.filter((_, i) => i % 7 === 0).map(localDateKey),
        weekStartsOn,
      ).map((answer) => answer.week),
    [cells, weekStartsOn],
  );
  // The same week start as the grid: the range has to hold every day it draws.
  const range = useMemo(
    () => visibleRange('month', anchor, weekStartsOn),
    [anchor, weekStartsOn],
  );
  const { events: allEvents, calendarById, loading } = useEvents(range);
  const { tasks, taskListById } = useTasks();
  const { visualEffortSizing, priorityScale } = useTaskCascadeEnabled();
  const currentUserByList = useCurrentUserByList(tasks);
  // Hide tasks assigned to a concrete OTHER user from MY calendar (mine +
  // unassigned stay) — the day-start review's ownership filter (DESIGN §9.7).
  const meFor = useCallback(
    (listId: string) => currentUserByList[listId] ?? null,
    [currentUserByList],
  );
  const toggleTaskStatus = useTaskStatusToggle();
  const { shouldShow: shouldShowCompletedForList } = useTaskListShowCompleted();
  const { calendars, colorLabels, sectionColorById, needSections } = useCalendarStore();
  const labelById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);

  // What each day in the window was marked with. ONE range read for the whole
  // window, hung on the cells' own accessible names — the overview costs no
  // extra focus stop, which is the entire point of putting it there.
  const dayMarkerKeys = useMemo(() => cells.map((c) => keyOf(c)), [cells]);
  const { symbolsFor, spokenFor } = useDayLogSummaries(
    dayMarkerKeys,
    t('dialogs.dayLog.summaryLead'),
  );


  // Load sections for the lists with tasks so a colored section cascades to
  // its tasks here too (cached + cheap; empty for section-less backends).
  // Mirrors WeekView / TaskView.
  const listIdsWithTasks = useMemo(
    () => Array.from(new Set(tasks.map((task) => task.list_id))),
    [tasks],
  );
  useEffect(() => needSections(listIdsWithTasks), [listIdsWithTasks, needSections]);

  // The range as well as the events: with both in hand the hook can also
  // repair members whose provider id changed, and group a videoconference
  // meeting with the appointment it belongs to (DESIGN-event-groups.md). It
  // hands back the rows to show — without the meetings whose appointment is
  // in view and not grouped with them.
  const { groups, events } = useEventGroups(allEvents, range);
  /**
   * The month's events per day, with each group folded into ONE chip.
   *
   * Folded here rather than at render time, so a folded-away copy stops
   * consuming a line in a cell that only shows the first few — the month is
   * where four copies of one appointment most often push a real second
   * appointment behind a "+3 more".
   *
   * Per day, as `collapseEventGroups` documents.
   */
  const { eventsByDay, groupRows } = useMemo(() => {
    const raw = groupEventsByDay(events);
    const folded = new Map<string, CalendarEvent[]>();
    const rows = new Map<string, CollapsedRow<CalendarEvent>>();
    for (const [dayKey, dayEvents] of raw) {
      const collapsed = collapseEventGroups(dayEvents, groups, seriesIdOf);
      folded.set(
        dayKey,
        collapsed.map((row) => row.event),
      );
      for (const row of collapsed) {
        if (row.group) rows.set(`${eventInstanceKey(row.event)}@${dayKey}`, row);
      }
    }
    return { eventsByDay: folded, groupRows: rows };
  }, [events, groups]);

  /**
   * The events the all-day LANE may draw.
   *
   * The lane is where an all-day event actually appears — its chip inside the
   * cell is clipped to a 1x1 rect — so drawing it from the unfolded list left
   * one bar per copy above a listbox that had folded them into one row: the
   * screen contradicted what it announced, and each bar was separately
   * draggable, so moving the second one silently pulled the group apart.
   *
   * Filtered by what survived folding on ANY day rather than rebuilt per day,
   * so a multi-day bar stays one bar instead of fragmenting where different
   * days picked different representatives.
   */
  const laneEvents = useMemo(() => {
    const kept = new Set<string>();
    for (const dayEvents of eventsByDay.values()) {
      for (const ev of dayEvents) kept.add(eventInstanceKey(ev));
    }
    return events.filter((ev) => kept.has(eventInstanceKey(ev)));
  }, [events, eventsByDay]);

  // Expand recurring SCHEDULED tasks into one occurrence per planned day across
  // the visible month grid — so a task recurring every day/week shows on EVERY
  // due day (like a recurring event), not only its single current
  // scheduled_date. The occurrence on the task's own date is the real,
  // interactive task; the others are read-only projections (isRecurringProjection)
  // that route to the series, offer no complete/reschedule/delete, and carry
  // the reduced projection menu (edit + go to the current task) (the current
  // instance advances the series on completion). Non-recurring / from-completion /
  // backlog tasks pass through untouched. Keyed by the grid's covered range so a
  // series recurring into an adjacent-month padding cell still shows there.
  const expandedTasks = useMemo(() => {
    if (cells.length === 0) return tasks;
    let fromKey = keyOf(cells[0]);
    let toKey = fromKey;
    for (const c of cells) {
      const k = keyOf(c);
      if (k < fromKey) fromKey = k;
      if (k > toKey) toKey = k;
    }
    return expandScheduledRecurringTasks(tasks, fromKey, toKey);
  }, [tasks, cells]);

  // Resolve a (possibly projected) task back to its real, interactive series
  // task so opening/activating a projection opens the underlying task, never a
  // non-existent occurrence id. A no-op for a real task.
  const seriesTaskOf = useCallback(
    (task: Task): Task => {
      if (!isRecurringProjection(task)) return task;
      const id = recurringSeriesTaskId(task.id);
      return tasks.find((x) => x.id === id) ?? task;
    },
    [tasks],
  );

  // Per-day items for the cells + keyboard nav: the day's events followed by
  // the tasks scheduled or due that day (a "due" task carries `isBy` for the
  // deadline ring). A discriminated union so the render loop, focus index and
  // aria-activedescendant all agree on which chip is which — mirroring
  // WeekView's `DayItem` so Tab walks events *and* tasks in the month grid.
  const itemsByDay = useMemo(() => {
    const map = new Map<string, MonthDayItem[]>();
    // The whole grid in one crossing into the core, not one per cell: the
    // day rule is `cal_core::task_day` now, and 42 asks that each serialise
    // every task are 41 too many.
    const tasksByDay = groupTasksByDay(
      expandedTasks,
      cells.map(keyOf),
      shouldShowCompletedForList,
      meFor,
      priorityScale,
    );
    for (const cell of cells) {
      const key = keyOf(cell);
      const dayEvents = eventsByDay.get(key) ?? [];
      const toEventItem = (event: CalendarEvent): MonthDayItem => ({
        kind: 'event',
        id: event.id,
        title: event.title,
        event,
      });
      const taskItems: MonthDayItem[] = (tasksByDay.get(key) ?? []).map(
        ({ task, deadlineChip }) => ({
          kind: 'task',
          id: `task-${lastingKey(task)}`,
          title: task.title,
          task,
          // Whether this chip is the "due here" marker is the core's answer
          // on the day row.
          isBy: deadlineChip,
        }),
      );
      // Order: timed events, then tasks, then all-day events. All-day events
      // render hidden inside the cell (they live in the lane above the row)
      // but stay in the DOM for keyboard nav — keeping them last leaves the
      // cell's visible slots for the timed events and tasks the user actually
      // sees there, so a task is never starved by a hidden all-day chip.
      map.set(key, [
        ...dayEvents.filter((event) => !event.all_day).map(toEventItem),
        ...taskItems,
        ...dayEvents.filter((event) => event.all_day).map(toEventItem),
      ]);
    }
    return map;
  }, [
    cells,
    eventsByDay,
    expandedTasks,
    shouldShowCompletedForList,
    meFor,
    priorityScale,
  ]);

  const focusIndex = useMemo(() => {
    const i = cells.findIndex((c) => isSameDay(c, anchor));
    return i >= 0 ? i : 0;
  }, [cells, anchor]);

  const idPrefix = useId();
  const cellId = (i: number) => `${idPrefix}-cell-${i}`;
  const eventOptionId = useCallback(
    (cellIdx: number, evIdx: number) =>
      `${idPrefix}-cell-${cellIdx}-ev-${evIdx}`,
    [idPrefix],
  );

  // Two-level focus mirrors WeekView; the tab hook below handles
  // chronological cycling across cells.
  const buckets = useMemo(
    () => cells.map((d) => ({ items: itemsByDay.get(keyOf(d)) ?? [] })),
    [cells, itemsByDay],
  );
  const focusedDayItems = useMemo(
    () => buckets[focusIndex]?.items ?? [],
    [buckets, focusIndex],
  );

  const dayChangeAnnouncer = useCallback(
    (newDayIdx: number, item: MonthDayItem) => {
      // Tab crosses weeks in a month: the entry it lands on is what NVDA
      // reads, not the cell, so this announcement names the new week.
      const newWeek = rowWeeks[Math.floor(newDayIdx / 7)];
      const crossed =
        weekNumbers &&
        newWeek != null &&
        newWeek.firstDay !== rowWeeks[Math.floor(focusIndex / 7)]?.firstDay;
      announce(
        crossed
          ? t('views.month.tabAnnounceWeek', {
              day: fmt.format(cells[newDayIdx], 'PPPP'),
              week: calendarWeekName(t, newWeek),
              title: item.title,
            })
          : t('views.month.tabAnnounce', {
              day: fmt.format(cells[newDayIdx], 'PPPP'),
              title: item.title,
            }),
      );
    },
    [announce, cells, fmt, t, rowWeeks, weekNumbers, focusIndex],
  );

  const {
    eventIndex,
    clear: clearEventIndex,
    handleTab,
    selectOnDay,
  } = useEventTabNavigation<MonthDayItem>({
    buckets,
    dayIndex: focusIndex,
    setDayIndex: (next) => setAnchor(cells[next]),
    onDayChange: dayChangeAnnouncer,
    // A month on can land on the same cell index: the day key resets the item.
    dayKey: keyOf(cells[focusIndex] ?? anchor),
  });

  // One dispatcher for every task context-menu site: a real task gets the full
  // menu, a projection gets the two things it can honour — edit the series,
  // and jump this view to the day the current (real) row sits on, with that
  // row selected, so Delete, Enter and Space act on it at once. Below the
  // navigation hook, whose `selectOnDay` it needs.
  const openAnyTaskMenu = useCallback(
    (task: Task, position?: { x: number; y: number }, onAfter?: () => void) => {
      if (!isRecurringProjection(task)) return openTaskMenu(task, position, onAfter);
      const seriesTask = seriesTaskOf(task);
      return openTaskProjectionMenu(
        seriesTask,
        (day) => {
          selectOnDay(
            keyOf(day),
            (item) => item.kind === 'task' && goesBy(item.task, seriesTask.id),
          );
          setAnchor(day);
        },
        position,
        onAfter,
      );
    },
    [openTaskMenu, openTaskProjectionMenu, seriesTaskOf, selectOnDay, setAnchor],
  );

  // Same lane model as WeekView, but applied per week-row of the
  // month — the bar can't run across a Sunday/Monday break, so we
  // call buildAllDayBars once per 7-day slice. See WeekView for the
  // SR/visual split.
  const focusedEvId =
    eventIndex !== null
      ? (buckets[focusIndex]?.items[eventIndex]?.id ?? null)
      : null;

  const [confirmTarget, setConfirmTarget] = useState<CalendarEvent | null>(
    null,
  );
  const [scopeTarget, setScopeTarget] = useState<CalendarEvent | null>(null);
  // Source task being dragged (to reschedule onto another day, or back to the
  // backlog rail which unschedules it). Drives the dimming class on the chip.
  const [draggingTaskId, setDraggingTaskId] = useState<string | null>(null);

  const performDelete = useCallback(
    async (
      ev: CalendarEvent,
      scope: 'occurrence' | 'this_and_future' | 'series',
      sendCancellations = false,
    ) => {
      try {
        const occIso = occurrenceIsoOf(ev);
        if (scope === 'occurrence' && occIso) {
          const kept = await skipOccurrenceByUser(
            seriesIdOf(ev),
            occIso,
            ev.calendar_id,
            sendCancellations,
            ev,
            { mayWait: true },
          );
          const said = t(
            sendCancellations
              ? 'dialogs.event.occurrenceCancelled'
              : 'dialogs.event.occurrenceDeleted',
            { title: ev.title },
          );
          announce(await deletedOrWaiting(said, kept, t));
        } else if (scope === 'this_and_future' && occIso) {
          const done = await deleteThisAndFuture(ev, occIso, sendCancellations);
          announce(
            await followingDeletedOrWaiting(done, ev.title, sendCancellations, t, i18n.language),
          );
        } else {
          const kept = await deleteEventByUser(
            seriesIdOf(ev),
            ev.calendar_id,
            sendCancellations,
            { mayWait: true },
          );
          const said = t(
            sendCancellations ? 'dialogs.event.meetingCancelled' : 'dialogs.event.deleted',
            { title: ev.title },
          );
          announce(await deletedOrWaiting(said, kept, t));
        }
        // Local view-state dialogs don't go through DialogState.close(),
        // so the dataVersion bump has to be explicit here.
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
    // Only an expanded occurrence has a single instance to delete; a bare
    // recurring master row (unexpandable RRULE) has none, so it takes the plain
    // confirm (series delete) instead of a scope choice that would otherwise fall
    // through to deleting the whole series.
    if (isSeriesOccurrence(ev)) {
      setScopeTarget(ev);
    } else {
      setConfirmTarget(ev);
    }
  }, [calendarById, announce, t]);
  // The menu's hand-off points at this view's flow.
  requestDeleteRef.current = requestDelete;

  // Event chip dropped on a day cell → move it there (time + duration
  // stay). Recurring events first ask for the §7.5 scope ("only this
  // occurrence / whole series") via the pending state + dialog below.
  const [pendingEventDrop, setPendingEventDrop] = useState<{
    event: CalendarEvent;
    dayKey: string;
    /** Why moving the whole series was refused, when it was. */
    refused?: ShiftRefusal;
  } | null>(null);
  const performEventDrop = useCallback(
    async (
      ev: CalendarEvent,
      dayKey: string,
      scope: MoveCopyScope,
      /** The yes to the question a refused move asked (decision 250). */
      acceptsLoss = false,
    ) => {
      // Where the dragged row's start landed, for the sentences below (K1).
      let landed: string | undefined;
      try {
        let saved: CalendarEvent | undefined;
        const moved = await moveEventToDay(
          ev,
          dayKey,
          scope,
          calendarById.get(ev.calendar_id),
          {
            onSaved: (event) => {
              saved = event;
            },
            onLanded: (start) => {
              landed = start;
            },
            acceptsLoss,
            calendar: calendarById.get(ev.calendar_id),
          },
        );
        if (!moved) return; // same-day drop — nothing to announce
        // Deleted occurrences of the series that came back and could not be
        // deleted again (decision 253) are said in place of the plain move;
        // a time of day that moved on this device is named either way (K1,
        // K6).
        const back = saved?.deletions_not_restored;
        const back253 = deletionsNotRestoredSentence(back, ev.title, i18n.language, t);
        const said =
          back253 === null
            ? dayDropSentence(ev, dayKey, landed, fmt, t)
            : withLandedAfter(back253, ev, dayKey, landed, fmt, t);
        announce(await withWaiting(said, [saved], t));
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
            setPendingEventDrop({ event: ev, dayKey, refused: err.reason });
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
          const kept =
            originalKeptSentence(
              [
                {
                  title: err.title,
                  original_left_in: { container: err.calendarId, deletion: 'busy' },
                },
              ],
              (id) => calendars.find((c) => c.id === id)?.name,
              t,
            ) ?? eventWriteErrorMessage(err, t);
          // A drop on a day also says where the copy starts now (K1).
          announce(withLandedAfter(kept, ev, dayKey, landed, fmt, t));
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
            void performEventDrop(ev, dayKey, scope, true);
          })
        ) {
          return;
        }
        // A move that failed may have landed in part — a carved-out copy
        // stands — so the grid reads again (decision 277).
        invalidateData();
        // In words, a provider's refusal included (decisions 243-253: a move
        // that would drop occurrences of the series says what and how many);
        // where a later step failed after the row landed, also where it
        // starts now (K1).
        announce(withLandedAfter(eventWriteErrorMessage(err, t), ev, dayKey, landed, fmt, t));
      }
    },
    [announce, t, i18n.language, fmt, invalidateData, calendarById, calendars, askLoss],
  );

  // Drag-and-drop: a task dropped on a day cell is scheduled on that day
  // (e.g. dragged out of the backlog rail); an event dropped on a day
  // cell moves there. Mouse affordance only — the keyboard/SR paths are
  // the task plan dialog and the event editor.
  const scheduleByDrop = useCallback(
    async (day: Date, e: React.DragEvent) => {
      e.preventDefault();
      const dayKey = localDateKey(day);
      const payload = readTaskDrag(e.dataTransfer);
      if (!payload) {
        const dropped = readEventDrag(e.dataTransfer);
        if (!dropped) return;
        if (refuseLockedDrag(dropped)) return;
        if (isSeriesOccurrence(dropped) || dropped.recurrence?.rrule) {
          setPendingEventDrop({ event: dropped, dayKey });
          return;
        }
        await performEventDrop(dropped, dayKey, 'series');
        return;
      }
      if (payload.task.scheduled_date === dayKey) return;
      try {
        const saved = await scheduleTaskOnDay(payload.task, dayKey);
        invalidateData();
        const said = t('views.backlog.scheduled', {
          title: payload.task.title,
          date: fmt.format(day, 'PPP'),
        });
        announce(await withWaiting(said, [saved], t));
      } catch (err) {
        // A failed save may have landed in part: the rows read again, as the
        // week and day drops do (decision 277).
        invalidateData();
        announce(writeErrorMessage(err, t));
      }
    },
    [invalidateData, announce, t, fmt, performEventDrop, refuseLockedDrag],
  );

  // Deferred indicator — see DayView for the rationale.
  // Restarted on every new range (see WeekView).
  const showLoading = useDeferredLoading(loading, 200, range.start.getTime());
  useEffect(() => {
    if (showLoading) announce(t('views.loading'));
  }, [showLoading, announce, t]);

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        const consumed = handleTab(e.shiftKey);
        if (consumed) e.preventDefault();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) {
        return;
      }
      if (eventIndex !== null) {
        const item = focusedDayItems[eventIndex];
        if (e.key === 'Escape') {
          e.preventDefault();
          clearEventIndex();
          return;
        }
        if (e.key === 'Enter' || e.key === ' ' || e.key === 'Spacebar') {
          e.preventDefault();
          if (item?.kind === 'event') {
            openEventDialog(item.event);
          } else if (item?.kind === 'task') {
            // Match TaskView / WeekView: Enter opens the task, Space ticks
            // it off (the visible ○/● marker). A read-only recurring projection
            // opens its series on Enter and ignores Space (its completion lives
            // on the current instance).
            if (e.key === 'Enter') openTaskDialog(seriesTaskOf(item.task));
            else if (!isRecurringProjection(item.task)) void toggleTaskStatus(item.task);
          }
          return;
        }
        if (e.key === 'Delete' || e.key === 'Backspace') {
          e.preventDefault();
          // A task asks and is deleted, as in the tasks view (Toni,
          // 2026-12-16).
          if (item?.kind === 'event') requestDelete(item.event);
          else if (item?.kind === 'task') requestTaskDelete(item.task);
          return;
        }
        if (
          e.key === 'ContextMenu' ||
          (e.shiftKey && e.key === 'F10')
        ) {
          e.preventDefault();
          if (item) {
            const target = e.currentTarget as HTMLElement;
            const id = eventOptionId(focusIndex, eventIndex);
            const node = target.ownerDocument?.getElementById(id);
            const rect = node?.getBoundingClientRect();
            const pos = rect
              ? { x: rect.left, y: rect.bottom }
              : undefined;
            if (item.kind === 'event') void openEventMenu(item.event, pos);
            else void openAnyTaskMenu(item.task, pos);
          }
          return;
        }
      }
      switch (e.key) {
        case 'ArrowLeft':
          e.preventDefault();
          setAnchor(addDays(anchor, -1));
          return;
        case 'ArrowRight':
          e.preventDefault();
          setAnchor(addDays(anchor, 1));
          return;
        case 'ArrowUp':
          e.preventDefault();
          setAnchor(addDays(anchor, -7));
          return;
        case 'ArrowDown':
          e.preventDefault();
          setAnchor(addDays(anchor, 7));
          return;
        case 'Home': {
          e.preventDefault();
          setAnchor(startOfWeek(anchor, { weekStartsOn }));
          return;
        }
        case 'End': {
          e.preventDefault();
          setAnchor(endOfWeek(anchor, { weekStartsOn }));
          return;
        }
        case 'PageUp':
          e.preventDefault();
          goPrev();
          return;
        case 'PageDown':
          e.preventDefault();
          goNext();
          return;
        case 'Enter':
        case ' ':
        case 'Spacebar': {
          e.preventDefault();
          const focusedDay = cells[focusIndex];
          const items = itemsByDay.get(keyOf(focusedDay)) ?? [];
          const first = items[0];
          if (first?.kind === 'event') {
            openEventDialog(first.event);
          } else if (first?.kind === 'task') {
            openTaskDialog(seriesTaskOf(first.task));
          } else {
            // Empty day → the "Termin oder Aufgabe?" chooser, anchored here.
            openCreateChooser(keyOf(focusedDay));
          }
          return;
        }
        default:
          return;
      }
    },
    [
      anchor,
      setAnchor,
      goPrev,
      goNext,
      weekStartsOn,
      cells,
      focusIndex,
      eventIndex,
      focusedDayItems,
      itemsByDay,
      openEventDialog,
      openTaskDialog,
      openCreateChooser,
      toggleTaskStatus,
      seriesTaskOf,
      handleTab,
      clearEventIndex,
      requestDelete,
      requestTaskDelete,
      openEventMenu,
      openAnyTaskMenu,
      eventOptionId,
    ],
  );

  const today = useMemo(() => new Date(), []);
  const rowCount = cells.length / 7;
  // Size every week-row to the BUSIEST day so all cells stay a uniform calendar
  // grid AND no events clip; the grid scrolls when that exceeds the window. The
  // count drives a rem-based row min-height in CSS, so it tracks the UI
  // font-size without a DOM measurement.
  // Effort-sized task chips are TALLER than the 1.4rem/item budget assumes
  // (`.month-task--effort-medium` 1.9em / `--effort-large` 2.6em plus their
  // padding at the cell font), so they count as more than one unit — without
  // the weight, a day dense with large-effort tasks would outgrow its row's
  // min-height and break the uniform month grid the budget exists for.
  const itemUnits = useCallback(
    (item: MonthDayItem): number => {
      if (!visualEffortSizing || item.kind !== 'task') return 1;
      if (item.task.effort === 'medium') return 1.6;
      if (item.task.effort === 'large') return 2.2;
      return 1;
    },
    [visualEffortSizing],
  );
  const maxItems = useMemo(
    () =>
      buckets.reduce(
        (m, b) => Math.max(m, b.items.reduce((n, it) => n + itemUnits(it), 0)),
        0,
      ),
    [buckets, itemUnits],
  );
  // Uniform row height — overhead + the busiest day's item units, in rem so it
  // scales with the UI font-size. Set INLINE on every row so they're all
  // identical (and so it can't be lost to var inheritance / calc resolution).
  const rowMinHeight = `${(2 + maxItems * 1.4).toFixed(2)}rem`;
  const gridRef = useAutoFocus<HTMLDivElement>(!loading);
  // Paged from outside the grid: say the month. In the grid the new cell
  // names its date, and with it the month; so does the check-in button.
  usePageTurnAnnouncement(fmt.format(anchor, 'MMMM yyyy'), gridRef, {
    focusNameSays: true,
  });
  // The cell a step lands on names its week when the step crossed into
  // another one (calendar-week TODO, step 4): ↓ always does, ← and → at a row's
  // edge, and a page turn with the focus in the grid. NVDA reads neither the
  // row headers nor the column headers here, only the cell (see the week view).
  const activeRow = Math.floor(focusIndex / 7);
  const activeWeek = rowWeeks[activeRow];
  const [dayStep, dropDayStep] = useDayStepCue(
    keyOf(cells[focusIndex] ?? anchor),
    activeWeek?.firstDay ?? '',
    gridRef.current?.contains(document.activeElement) ?? false,
  );
  const weekCue =
    weekNumbers && dayStep.inWidget && dayStep.crossedWeek && activeWeek != null;
  // On an entry the cell is not read, and Tab said the week; coming back to
  // the cell with Escape need not say it again.
  useEffect(() => {
    if (eventIndex !== null) dropDayStep();
  }, [eventIndex, dropDayStep]);

  // The month grid scrolls (see `.month-grid` in styles.css): each week row
  // grows to fit its busiest day, so EVERY event is shown rather than capped to
  // a measured cell height (the old px-based budget didn't track the UI
  // font-size and clipped events with no way to scroll to them). No per-cell
  // limit — the render's "+N more" path stays but never triggers.
  const visiblePerCell = Number.POSITIVE_INFINITY;

  return (
    <section className="view view--month" aria-label={t('views.month.title')}>
      <header className="view__header">
        <h2>{fmt.format(anchor, 'MMMM yyyy')}</h2>
        {/* The focused cell, so one button serves all thirty-one days. */}
        <DayCheckInButton day={keyOf(cells[focusIndex] ?? anchor)} />
      </header>

      {showLoading && (
        <p className="view__loading" aria-hidden="true">
          {t('views.loading')}
        </p>
      )}

      <div className="view__body">
        <BacklogRail />
        <div
          ref={gridRef}
          role="grid"
          data-region-target
          aria-label={t('views.month.gridLabel')}
          tabIndex={0}
          aria-activedescendant={
            eventIndex !== null
              ? eventOptionId(focusIndex, eventIndex)
              : cellId(focusIndex)
          }
          onKeyDown={handleKeyDown}
          onBlur={(e) => {
            // Back in the grid, the cell need not say the week again.
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
              dropDayStep();
            }
          }}
          className={
            'month-grid' + (weekNumbers ? '' : ' month-grid--no-weeks')
          }
        >
          {/* For the eye only: NVDA in the grid reads the cell, whose name
              holds the weekday, the date and, on a week change, the week. */}
          <div role="row" className="month-grid__head" aria-hidden="true">
            {weekNumbers && (
              <div role="columnheader" className="month-grid__kw">
                {t('views.month.kwShort')}
              </div>
            )}
            {cells.slice(0, 7).map((d) => (
              <div
                key={d.toISOString()}
                role="columnheader"
                className="month-grid__col-head"
              >
                {fmt.format(d, 'EEE')}
              </div>
            ))}
          </div>

          {Array.from({ length: rowCount }, (_, row) => {
            const rowStart = cells[row * 7];
            const rowCells = cells.slice(row * 7, row * 7 + 7);
            const rowBars = buildAllDayBars(laneEvents, rowCells);
            const laneRows = rowBars.reduce(
              (m, b) => Math.max(m, b.lane + 1),
              0,
            );
            return (
              <Fragment key={rowStart.toISOString()}>
                {rowBars.length > 0 && (
                  <div
                    className="month-grid__lane"
                    aria-hidden="true"
                    style={
                      { '--lane-rows': laneRows } as React.CSSProperties
                    }
                    // Sighted-only affordance: the all-day lane is a drop target
                    // so a bar can be dragged sideways to another day (its natural
                    // gesture — the day cells below only catch drops in their own
                    // body). A drop over another bar bubbles here; the target day
                    // is read from the cursor X against this row's cells. SR users
                    // move all-day events via the Move/Copy dialog instead.
                    onDragOver={(e) => {
                      const types = e.dataTransfer.types;
                      if (
                        !types.includes(TASK_DND_TYPE) &&
                        !types.includes(EVENT_DND_TYPE)
                      ) {
                        return;
                      }
                      e.preventDefault();
                      e.dataTransfer.dropEffect = 'move';
                    }}
                    onDrop={(e) => {
                      for (let col = 0; col < rowCells.length; col += 1) {
                        const cellEl = document.getElementById(
                          cellId(row * 7 + col),
                        );
                        if (!cellEl) continue;
                        const r = cellEl.getBoundingClientRect();
                        if (e.clientX >= r.left && e.clientX < r.right) {
                          void scheduleByDrop(rowCells[col], e);
                          return;
                        }
                      }
                    }}
                  >
                    {rowBars.map((bar) => {
                      const color = resolveEventColor(
                        bar.event,
                        calendarById,
                        labelById,
                      );
                      const isBarFocused =
                        focusedEvId === bar.event.id;
                      // The lane shares the row's layout: 40 px KW + 7
                      // day columns, so day columns start at grid index
                      // 2, or the 7 day columns alone with weeks off.
                      const weekCols = weekNumbers ? 1 : 0;
                      const style: React.CSSProperties &
                        Record<string, string> = {
                        gridColumn: `${bar.startCol + weekCols} / ${bar.endCol + 1 + weekCols}`,
                        gridRow: String(bar.lane + 1),
                      };
                      if (color.hex)
                        style['--event-color'] = color.hex;
                      return (
                        <div
                          key={eventInstanceKey(bar.event)}
                          className={
                            'month-allday-bar' +
                            (isBarFocused
                              ? ' month-allday-bar--focused'
                              : '') +
                            (bar.event.cancelled
                              ? ' month-allday-bar--cancelled'
                              : '') +
                            (bar.continuesBefore
                              ? ' month-allday-bar--continues-before'
                              : '') +
                            (bar.continuesAfter
                              ? ' month-allday-bar--continues-after'
                              : '')
                          }
                          style={style}
                          // The bar is the all-day event's only VISIBLE
                          // representation (the in-cell chips are clipped
                          // a11y anchors) — so it must be the drag source
                          // for day-/calendar-moves too. Mouse-only; SR
                          // paths go through the chip + dialogs.
                          draggable
                          onDragStart={(dev) => {
                            setEventDrag(dev.dataTransfer, bar.event);
                          }}
                          onDoubleClick={(e) => {
                            e.stopPropagation();
                            openEventDialog(bar.event);
                          }}
                          title={bar.event.title}
                        >
                          {bar.continuesBefore && (
                            <span
                              className="month-allday-bar__chevron"
                              aria-hidden="true"
                            >
                              ‹
                            </span>
                          )}
                          <span className="month-allday-bar__title">
                            {bar.event.title}
                          </span>
                          <PendingGlyph item={bar.event} />
                          {bar.continuesAfter && (
                            <span
                              className="month-allday-bar__chevron"
                              aria-hidden="true"
                            >
                              ›
                            </span>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
                <div
                  role="row"
                  className="month-grid__row"
                  style={{ minHeight: rowMinHeight }}
                >
                {weekNumbers && (
                  <div
                    role="rowheader"
                    className="month-grid__kw"
                    aria-hidden="true"
                  >
                    {rowWeeks[row]?.week}
                  </div>
                )}
                {cells.slice(row * 7, row * 7 + 7).map((day, col) => {
                  const flatIndex = row * 7 + col;
                  const dayItems = itemsByDay.get(keyOf(day)) ?? [];
                  const daySymbols = symbolsFor(keyOf(day));
                  const focused = flatIndex === focusIndex;
                  const outside = !isSameMonth(day, anchor);
                  // When there are more chips (events + tasks) than fit,
                  // reserve the last visible slot for the "+N more" hint so the
                  // cell never overflows its row.
                  const visibleLimit =
                    dayItems.length > visiblePerCell
                      ? Math.max(0, visiblePerCell - 1)
                      : visiblePerCell;
                  const moreCount = dayItems.length - visibleLimit;
                  return (
                    <div
                      key={day.toISOString()}
                      id={cellId(flatIndex)}
                      role="gridcell"
                      aria-selected={focused}
                      aria-current={isSameDay(day, today) ? 'date' : undefined}
                      aria-label={[
                        t(
                          focused && weekCue
                            ? 'views.month.dayAnnounceWeek'
                            : 'views.month.dayAnnounce',
                          {
                            day: fmt.format(day, 'PPPP'),
                            week: activeWeek ? calendarWeekName(t, activeWeek) : '',
                            count: dayItems.length,
                          },
                        ),
                        spokenFor(keyOf(day)),
                      ]
                        .filter(Boolean)
                        .join('. ')}
                      className={
                        'month-grid__cell' +
                        (focused ? ' month-grid__cell--focused' : '') +
                        (outside ? ' month-grid__cell--outside' : '') +
                        (isSameDay(day, today) ? ' month-grid__cell--today' : '')
                      }
                      onClick={() => setAnchor(day)}
                      onDoubleClick={(e) => {
                        // Double-click on an empty part of the day opens the
                        // "Termin oder Aufgabe?" chooser, anchored to it. Skip
                        // clicks that land on a chip (events/tasks are draggable
                        // and have their own double-click → editor). Keyboard
                        // equivalent: Enter on the focused day (handleKeyDown).
                        if (
                          (e.target as HTMLElement).closest('[draggable="true"]')
                        ) {
                          return;
                        }
                        openCreateChooser(keyOf(day));
                      }}
                      onDragOver={(e) => {
                        const types = e.dataTransfer.types;
                        if (
                          !types.includes(TASK_DND_TYPE) &&
                          !types.includes(EVENT_DND_TYPE)
                        ) {
                          return;
                        }
                        e.preventDefault();
                        e.dataTransfer.dropEffect = 'move';
                      }}
                      onDrop={(e) => void scheduleByDrop(day, e)}
                    >
                      <span className="month-grid__date">
                        {fmt.format(day, 'd')}
                      </span>
                      {/* Decoration only — the cell's own accessible name
                          already carries the marker NAMES, and a screen
                          reader announcing an emoji's own name in their
                          place would be worse than silence. */}
                      {daySymbols && (
                        <span className="month-grid__markers" aria-hidden="true">
                          {daySymbols}
                        </span>
                      )}
                      {/*
                         Render *every* event, not just the first three.
                         The visible cell shows the first three plus a
                         "+N more" hint; events past that are still in
                         the DOM but visually clipped via the .sr-only
                         pattern, so the tab navigation hook's
                         aria-activedescendant lookup always finds a
                         real element to point at. Without this an
                         overflow event would have no DOM target and
                         NVDA would fall back to reading "section"
                         instead of the event title.
                       */}
                      {dayItems.map((item, idx) => {
                        const isFocusedItem = focused && eventIndex === idx;
                        const hidden = idx >= visibleLimit;
                        if (item.kind === 'task') {
                          const task = item.task;
                          // A read-only future occurrence of a recurring task —
                          // rendered as a preview: no drag/complete (menu =
                          // the reduced projection one); it
                          // opens its series on activate.
                          const projection = isRecurringProjection(task);
                          const color = resolveTaskColor(
                            task,
                            taskListById,
                            labelById,
                            sectionColorById,
                          );
                          const priorityGlyph = priorityMarker(task.priority, priorityScale);
                          const effortMod = visualEffortSizing
                            ? effortSizeModifier(task.effort)
                            : '';
                          // Visible deadline badge on the SCHEDULED chip (a
                          // deadline-only marker, `isBy`, already sits on its
                          // own day).
                          const deadlineBadge =
                            !item.isBy && task.deadline_date
                              ? fmt.format(
                                  new Date(`${task.deadline_date}T00:00:00`),
                                  'P',
                                )
                              : '';
                          // The scheduled chip now announces its deadline too
                          // (the deadline-day duplicate is suppressed), so use
                          // the "fällig bis …" label whenever there's a deadline.
                          const aria =
                            t(
                              task.deadline_date
                                ? 'views.week.taskChipBy'
                                : 'views.week.taskChip',
                              {
                                title: task.title,
                                deadline: task.deadline_date
                                  ? fmt.format(
                                      new Date(`${task.deadline_date}T00:00:00`),
                                      'PPP',
                                    )
                                  : '',
                                state: t(statusI18nKey(task.status)),
                                priority: prioritySuffix(t, task.priority, priorityScale),
                                progress: subtaskProgressSuffix(
                                  t,
                                  task.id,
                                  tasks,
                                ),
                                assignee: assigneeSuffix(t, task.assignees),
                              },
                            ) +
                            subtaskParentSuffix(t, task, tasks) +
                            effortSuffix(t, task.effort) +
                            (task.recurrence
                              ? t('views.tasks.recurringOccurrence')
                              : '') +
                            pendingSuffix(t, task);
                          return (
                            <span
                              key={item.id}
                              id={eventOptionId(flatIndex, idx)}
                              className={
                                'month-event month-task' +
                                (isFocusedItem
                                  ? ' month-event--focused'
                                  : '') +
                                (hidden ? ' month-event--overflow' : '') +
                                (item.isBy ? ' month-task--by' : '') +
                                (projection
                                  ? ' month-task--projection'
                                  : '') +
                                (draggingTaskId === task.id
                                  ? ' month-task--dragging'
                                  : '') +
                                ` month-task--${task.status.replace('_', '-')}` +
                                (effortMod
                                  ? ` month-task--effort-${effortMod}`
                                  : '')
                              }
                              aria-label={aria}
                              aria-selected={isFocusedItem}
                              // A projection is read-only: not draggable, and it
                              // opens its series (never toggles; its menu is the reduced projection one) on activate.
                              draggable={!projection}
                              onDragStart={
                                projection
                                  ? undefined
                                  : (dev) => {
                                      setTaskDrag(
                                        dev.dataTransfer,
                                        task,
                                        tasks,
                                        taskListById.values(),
                                      );
                                      setDraggingTaskId(task.id);
                                    }
                              }
                              onDragEnd={
                                projection ? undefined : () => setDraggingTaskId(null)
                              }
                              onDoubleClick={(e) => {
                                e.stopPropagation();
                                openTaskDialog(seriesTaskOf(task));
                              }}
                              onContextMenu={(cmev) => {
                                cmev.preventDefault();
                                cmev.stopPropagation();
                                void openAnyTaskMenu(task);
                              }}
                              style={
                                color.hex
                                  ? ({ '--event-color': color.hex } as React.CSSProperties)
                                  : undefined
                              }
                            >
                              <span
                                className="month-task__check"
                                aria-hidden="true"
                                onClick={
                                  projection
                                    ? undefined
                                    : (cmev) => {
                                        cmev.stopPropagation();
                                        void toggleTaskStatus(task);
                                      }
                                }
                              >
                                {projection ? '↻' : statusMarker(task.status)}
                              </span>
                              <span className="month-task__title">
                                {task.parent_id ? '↳ ' : ''}
                                {task.title}
                              </span>
                              <PendingGlyph item={task} />
                              {priorityGlyph && (
                                <span
                                  className="month-task__priority"
                                  aria-hidden="true"
                                >
                                  {priorityGlyph}
                                </span>
                              )}
                              {deadlineBadge && (
                                <span
                                  className="month-task__deadline"
                                  aria-hidden="true"
                                >
                                  {t('views.week.taskChipDeadlineBadge', {
                                    deadline: deadlineBadge,
                                  })}
                                </span>
                              )}
                            </span>
                          );
                        }
                        const ev = item.event;
                        const color = resolveEventColor(
                          ev,
                          calendarById,
                          labelById,
                        );
                        const cal = calendarById.get(ev.calendar_id);
                        const span = multiDayInfo(ev, day);
                        // MonthView shows only the START time. For a TIMED event
                        // that crosses midnight (`span` non-null) show this day's
                        // CLAMPED start — so the next-day tail cell reads "00:00",
                        // not the misleading absolute "23:00". Single-day timed
                        // events keep the absolute start. All-day → "all day".
                        const time = ev.all_day
                          ? t('views.allDay')
                          : span
                            ? eventDayTimes(fmt, ev, day).startStr
                            : fmt.format(new Date(ev.start), 'p');
                        // The continuation (tail) chip of a TIMED cross-midnight
                        // event must NOT be draggable: `moveEventToDay` derives
                        // the move delta from the absolute START day, so dragging
                        // the day-N+1 chip would reschedule relative to day N —
                        // wrong. The start-day chip (dayIndex 1) keeps a
                        // well-defined anchor and stays draggable. (Blind users
                        // use Move/Copy; this only fixes the mouse affordance.)
                        // All-day multi-day chips keep dragging unchanged.
                        const isTimedTail =
                          !ev.all_day && span != null && span.dayIndex > 1;
                        const ariaBase = t('views.week.eventLabel', {
                          title: ev.title,
                          time,
                          calendar: cal?.name ?? '—',
                        });
                        // What this chip stands for, if it stands for more
                        // than itself. The count comes from the group, so a
                        // copy in a switched-off calendar is counted too.
                        const groupRow = groupRows.get(
                          `${eventInstanceKey(ev)}@${keyOf(day)}`,
                        );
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
                          (ev.cancelled ? t('views.eventCancelledSuffix') : '') +
                          pendingSuffix(t, ev);
                        return (
                          <span
                            key={eventInstanceKey(ev)}
                            id={eventOptionId(flatIndex, idx)}
                            className={
                              'month-event' +
                              (isFocusedItem
                                ? ' month-event--focused'
                                : '') +
                              (ev.cancelled ? ' month-event--cancelled' : '') +
                              (hidden ? ' month-event--overflow' : '') +
                              (span ? ' month-event--multiday' : '') +
                              (ev.all_day ? ' month-event--in-lane' : '')
                            }
                            aria-label={aria}
                            aria-selected={isFocusedItem}
                            draggable={!isTimedTail}
                            onDragStart={
                              isTimedTail
                                ? undefined
                                : (dev) => {
                                    // Drag onto another day cell to move the
                                    // event there, or onto a sidebar calendar
                                    // row to move it to that calendar (mouse
                                    // affordance; keyboard/SR paths are the
                                    // editor + Move/Copy dialog).
                                    setEventDrag(dev.dataTransfer, ev);
                                  }
                            }
                            onDoubleClick={(dcev) => {
                              // Open the editor, mirroring the task chips
                              // (the keyboard path is Enter on the focused
                              // item). Single click stays free for the
                              // cell's day-anchor selection.
                              dcev.stopPropagation();
                              openEventDialog(ev);
                            }}
                            onContextMenu={(cmev) => {
                              cmev.preventDefault();
                              cmev.stopPropagation();
                              void openEventMenu(ev);
                            }}
                            style={
                              color.hex
                                ? ({ '--event-color': color.hex } as React.CSSProperties)
                                : undefined
                            }
                          >
                            {/* Before the title: a long one is cut off, and
                                the mark behind it with it. */}
                            <PendingGlyph item={ev} />
                            {ev.title}
                            {span && (
                              <span className="month-event__span">
                                {' '}
                                {t('views.multiDayCompact', {
                                  day: span.dayIndex,
                                  total: span.totalDays,
                                })}
                              </span>
                            )}
                            {/* Folding was audible and invisible. `aria-hidden`
                                — the option's label says it in words. */}
                            {badge && (
                              <span
                                className={
                                  'month-event__group' +
                                  (groupRow?.diverged
                                    ? ' month-event__group--diverged'
                                    : '')
                                }
                                aria-hidden="true"
                              >
                                {' '}
                                {badge}
                              </span>
                            )}
                          </span>
                        );
                      })}
                      {moreCount > 0 && (
                        <span
                          className="month-event month-event--more"
                          aria-hidden="true"
                        >
                          {t('views.month.moreEvents', {
                            count: moreCount,
                          })}
                        </span>
                      )}
                    </div>
                  );
                })}
                </div>
              </Fragment>
            );
          })}
        </div>
      </div>

      <DeleteEventConfirm
        event={confirmTarget}
        onClose={() => setConfirmTarget(null)}
        onDelete={(ev, send) => void performDelete(ev, 'series', send)}
      />
      {taskDeleteDialog}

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
      <MoveEventScopeDialog
        isOpen={pendingEventDrop !== null}
        onClose={() => setPendingEventDrop(null)}
        title={pendingEventDrop?.event.title ?? ''}
        refused={pendingEventDrop?.refused ?? null}
        onOccurrence={() => {
          if (pendingEventDrop) {
            void performEventDrop(
              pendingEventDrop.event,
              pendingEventDrop.dayKey,
              'occurrence',
            );
          }
        }}
        onSeries={() => {
          if (pendingEventDrop) {
            void performEventDrop(
              pendingEventDrop.event,
              pendingEventDrop.dayKey,
              'series',
            );
          }
        }}
      />
      {lossDialog}
    </section>
  );
}

function buildMonthGrid(anchor: Date, weekStartsOn: WeekStart): Date[] {
  const first = startOfMonth(anchor);
  const last = endOfMonth(anchor);
  const gridStart = startOfWeek(first, { weekStartsOn });
  const gridEnd = endOfWeek(last, { weekStartsOn });
  const out: Date[] = [];
  let cur = gridStart;
  while (cur <= gridEnd) {
    out.push(cur);
    cur = addDays(cur, 1);
  }
  return out;
}

function keyOf(d: Date): string {
  // Local YYYY-MM-DD — see `localDateKey`.
  return localDateKey(d);
}

function groupEventsByDay(events: CalendarEvent[]): Map<string, CalendarEvent[]> {
  const map = new Map<string, CalendarEvent[]>();
  events.forEach((ev) => {
    // Multi-day all-day events AND timed events that cross midnight appear in
    // every cell they cover (via daysCoveredKeys) — a 23:00→01:00 meeting lands
    // on both its start cell and the next. See WeekView.groupEventsByDay for the
    // rationale.
    daysCoveredKeys(ev).forEach((k) => {
      const bucket = map.get(k);
      if (bucket) bucket.push(ev);
      else map.set(k, [ev]);
    });
  });
  return map;
}
