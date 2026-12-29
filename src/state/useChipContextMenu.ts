import { useCallback, useContext } from 'react';
import { useTranslation } from 'react-i18next';

import {
  calendarWeekName,
  calendarWeekOf,
  colourEvent,
  type EventOffer,
  type EventOffers,
  isImportantPriority,
  isRecurringProjection,
  localDateKey,
  normalPriority,
  parseDefaultDate,
  type TaskOffer,
  taskOffers,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import {
  isCommandError,
  openExternalUrl,
  showContextMenu,
  type ContextMenuItemRequest,
} from '../api/client';
import type { CalendarEvent, Task, TaskPriority, TaskStatus } from '../api/types';
import { useDateFormat } from '../intl/dateFormat';
import { useCalendarStore } from './calendarStoreContext';
import { useDialogState } from './dialogStateContext';
import { useSettings } from './useSettings';
import { useTaskActions, useTellTask } from './useTaskActions';
import { useTaskPriorityAction } from './useTaskPriority';
import { useTaskStatusActions } from './useTaskStatusToggle';
import { ViewStateContext } from './viewStateContext';

const SEPARATOR = { kind: 'separator' } as const;
/** What the ids of the entries in a submenu begin with. */
const COLOUR = 'colour:';
const STATUS = 'status:';
const PRIORITY = 'priority:';
const STATUSES: readonly TaskStatus[] = ['open', 'in_progress', 'completed', 'cancelled'];
const PRIORITIES: readonly TaskPriority[] = ['low', 'medium', 'high'];

const EVENT_WORDS: Record<Exclude<EventOffer, 'colour'>, string> = {
  edit: 'chipMenu.edit',
  view: 'chipMenu.view',
  move: 'chipMenu.moveTo',
  copy: 'chipMenu.copyTo',
  duplicate: 'chipMenu.duplicate',
  group: 'chipMenu.groupWith',
  manage_group: 'chipMenu.manageGroup',
  send_invitation: 'dialogs.sendInvitation.menu',
  delete: 'chipMenu.delete',
  cancel_notify: 'chipMenu.cancelNotify',
  cancel_silent: 'chipMenu.cancelSilent',
};
const TASK_WORDS: Record<
  Exclude<TaskOffer, 'toggle' | 'status' | 'priority' | 'go_to_current'>,
  string
> = {
  edit: 'chipMenu.edit',
  plan: 'chipMenu.plan',
  duplicate: 'chipMenu.duplicate',
  bring_back: 'chipMenu.bringToBacklog',
  move: 'chipMenu.moveTo',
  copy: 'chipMenu.copyTo',
  delete: 'chipMenu.delete',
};

/**
 * The native context menu of an event or a task, on every view that shows them. What it
 * offers comes from the core (`cal_core::row_offers`); here each has its words, and what it
 * opens or does.
 *
 * `position` is where a menu opened from the keyboard appears, beside the focused row; a
 * right click leaves it out, and the system puts the menu at the pointer.
 */

export interface ChipContextMenuActions {
  /** Open the menu for an event. */
  openForEvent: (
    event: CalendarEvent,
    offers: EventOffers,
    position?: { x: number; y: number },
  ) => Promise<void>;
  /** Open the menu for a task. */
  openForTask: (
    task: Task,
    position?: { x: number; y: number },
    onAfter?: () => void,
  ) => Promise<void>;
  /**
   * Open the menu for a recurring-task PROJECTION (a read-only future
   * occurrence in a calendar view). The full task menu would promise verbs a
   * projection cannot honour, so this one offers exactly what it can: edit
   * the underlying series, and jump the view to the day the CURRENT (real)
   * row sits on. `goToDay` is the caller's jump, since every view owns its
   * own: it moves the view to the day AND puts the view's selection on the
   * current row there (DayView's pending row, Week/Month `selectOnDay`), so
   * Delete, Enter and Space act on it at once. The jump says the day, with
   * the calendar week when it lands in another one and week numbers are on.
   */
  openForTaskProjection: (
    seriesTask: Task,
    goToDay: (day: Date) => void,
    position?: { x: number; y: number },
    onAfter?: () => void,
  ) => Promise<void>;
}

export function useChipContextMenu(
  options?: {
    /** The view's own way to delete an event, which asks first. `tellsGuests` is what
     *  the entry says of them already; undefined for the plain delete. */
    requestDelete?: (event: CalendarEvent, tellsGuests?: boolean) => void;
    /** Its own way to duplicate one, which may ask as well. */
    requestDuplicate?: (event: CalendarEvent) => void;
    /** Its own way to delete a task, which asks as well. */
    requestTaskDelete?: (task: Task) => void;
  },
): ChipContextMenuActions {
  const { requestDelete, requestDuplicate, requestTaskDelete } = options ?? {};
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const dateFormat = useDateFormat();
  // Read without the throwing hook: the task view and the backlog open
  // menus outside a calendar too, and a jump needs the view state only to
  // say the week.
  const viewState = useContext(ViewStateContext);
  const {
    openEventDialog,
    openTaskDialog,
    openMoveCopy,
    openEventGroup,
    openSendInvitation,
    openPlanTask,
    invalidateData,
  } = useDialogState();
  const { set: setTaskStatus } = useTaskStatusActions();
  const setTaskPriority = useTaskPriorityAction();
  const { change, duplicate } = useTaskActions();
  const tell = useTellTask();
  const { priorityScale, weekNumbers, weekStartsOn } = useSettings();
  const { colorLabels, taskLists } = useCalendarStore();

  /** The entry taken; `null` where it was left. */
  const pick = useCallback(
    async (items: ContextMenuItemRequest[], position?: { x: number; y: number }) => {
      try {
        return await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
        return null;
      }
    },
    [],
  );

  const openForEvent = useCallback(
    async (
      event: CalendarEvent,
      { join, can }: EventOffers,
      position?: { x: number; y: number },
    ) => {
      const items: ContextMenuItemRequest[] = [];
      if (join) {
        // The words of the button in the editor: it does the same.
        const provider = t(`conferencing.provider.${join.provider}`);
        items.push({ id: 'join', label: t('conferencing.joinNamed', { provider }) }, SEPARATOR);
      }
      for (const offer of can) {
        if (offer === 'colour') {
          // A colour of its own, without a label, is given in the editor.
          const labels = colorLabels.filter((label) => !label.ad_hoc);
          const colours = [{ id: null, name: t('chipMenu.colorNone') }, ...labels];
          items.push({
            kind: 'submenu',
            label: t('chipMenu.color'),
            items: colours.map(({ id, name }) => ({
              kind: 'check',
              id: `${COLOUR}${id ?? ''}`,
              label: name,
              checked: (event.color_label ?? null) === id,
            })),
          });
          continue;
        }
        if (offer === 'delete' || offer === 'cancel_notify') items.push(SEPARATOR);
        items.push({ id: offer, label: t(EVENT_WORDS[offer]) });
      }
      const taken = await pick(items, position);
      if (taken === null) return;
      if (taken.startsWith(COLOUR)) {
        const label = taken.slice(COLOUR.length) || null;
        const { said } = await colourEvent(event, label, t, i18n.language);
        invalidateData();
        announce(said);
        return;
      }
      switch (taken as 'join' | keyof typeof EVENT_WORDS) {
        case 'join':
          if (join === null) return;
          try {
            await openExternalUrl(join.url);
          } catch (err) {
            const message = isCommandError(err) ? err.message : String(err);
            announce(t('conferencing.openFailed', { message }));
          }
          return;
        case 'edit':
        case 'view':
          return openEventDialog(event);
        case 'move':
          return openMoveCopy({ kind: 'event', event, defaultMode: 'move' });
        case 'copy':
          return openMoveCopy({ kind: 'event', event, defaultMode: 'copy' });
        case 'duplicate':
          return requestDuplicate?.(event);
        case 'group':
        case 'manage_group':
          return openEventGroup(event);
        case 'send_invitation':
          return openSendInvitation({ event, offer: 'menu' });
        case 'delete':
          return requestDelete?.(event);
        case 'cancel_notify':
          return requestDelete?.(event, true);
        case 'cancel_silent':
          return requestDelete?.(event, false);
      }
    },
    [
      t,
      i18n,
      announce,
      pick,
      openEventDialog,
      openMoveCopy,
      openEventGroup,
      openSendInvitation,
      invalidateData,
      colorLabels,
      requestDelete,
      requestDuplicate,
    ],
  );

  const openForTask = useCallback(
    async (task: Task, position?: { x: number; y: number }, onAfter?: () => void) => {
      const isOnlyToRead = taskLists.some((list) => list.id === task.list_id && list.read_only);
      const items: ContextMenuItemRequest[] = [];
      for (const offer of taskOffers(task, isOnlyToRead)) {
        switch (offer) {
          case 'status':
            items.push({
              kind: 'submenu',
              label: t('chipMenu.status'),
              items: STATUSES.map((status) => ({
                kind: 'check',
                id: `${STATUS}${status}`,
                label: t(`chipMenu.statusValue.${status}`),
                checked: task.status === status,
              })),
            });
            break;
          case 'priority':
            // Of two levels, one entry: three would offer a scale that is switched off.
            items.push(
              priorityScale === 'two'
                ? {
                    kind: 'check',
                    id: `${PRIORITY}${isImportantPriority(task.priority) ? normalPriority() : 'high'}`,
                    label: t('chipMenu.important'),
                    checked: isImportantPriority(task.priority),
                  }
                : {
                    kind: 'submenu',
                    label: t('chipMenu.priority'),
                    items: PRIORITIES.map((priority) => ({
                      kind: 'check',
                      id: `${PRIORITY}${priority}`,
                      label: t(`dialogs.task.priority.${priority}`),
                      checked: task.priority === priority,
                    })),
                  },
            );
            break;
          // Its check box is the row's own, and its status stands right here.
          case 'toggle':
          // Of a turn still to come alone, which has a menu of its own.
          // eslint-disable-next-line no-fallthrough
          case 'go_to_current':
            break;
          case 'delete':
            items.push(SEPARATOR, { id: offer, label: t(TASK_WORDS[offer]) });
            break;
          default:
            items.push({ id: offer, label: t(TASK_WORDS[offer]) });
        }
      }
      const taken = await pick(items, position);
      if (taken?.startsWith(STATUS)) {
        await setTaskStatus(task, taken.slice(STATUS.length) as TaskStatus);
      } else if (taken?.startsWith(PRIORITY)) {
        await setTaskPriority(task, taken.slice(PRIORITY.length) as TaskPriority);
      } else {
        switch (taken as keyof typeof TASK_WORDS | null) {
          case 'edit':
            openTaskDialog(task);
            break;
          case 'plan':
            openPlanTask(task);
            break;
          case 'duplicate':
            await tell(duplicate(task));
            break;
          case 'bring_back':
            await tell(change(task, { change: 'bring_back' }));
            break;
          case 'move':
            openMoveCopy({ kind: 'task', task, defaultMode: 'move' });
            break;
          case 'copy':
            openMoveCopy({ kind: 'task', task, defaultMode: 'copy' });
            break;
          case 'delete':
            requestTaskDelete?.(task);
        }
      }
      onAfter?.();
    },
    [
      t,
      pick,
      openTaskDialog,
      openMoveCopy,
      openPlanTask,
      requestTaskDelete,
      change,
      duplicate,
      tell,
      setTaskStatus,
      setTaskPriority,
      priorityScale,
      taskLists,
    ],
  );

  const openForTaskProjection = useCallback(
    async (
      seriesTask: Task,
      goToDay: (day: Date) => void,
      position?: { x: number; y: number },
      onAfter?: () => void,
    ) => {
      // The view resolves projection → series before calling. When that lookup
      // failed (the base row sits outside the loaded window) the caller may
      // still hand us the projection itself, which carries no real day to jump
      // to — then only Edit is offered.
      const currentDay =
        !isRecurringProjection(seriesTask) && seriesTask.scheduled_date != null
          ? parseDefaultDate(seriesTask.scheduled_date)
          : null;
      const items: ContextMenuItemRequest[] = [
        { id: 'edit', label: t('chipMenu.edit') },
        ...(currentDay != null
          ? ([
              { id: 'goToCurrent', label: t('chipMenu.goToCurrentTask') },
            ] as ContextMenuItemRequest[])
          : []),
      ];
      const selected = await pick(items, position);
      if (selected === 'edit') {
        openTaskDialog(seriesTask);
      } else if (selected === 'goToCurrent' && currentDay != null) {
        // The week, read before the jump moves the view: the selection now
        // sits on the task, whose name says no week, where the day cell the
        // jump used to land on said it.
        const targetWeek = weekNumbers
          ? calendarWeekOf(localDateKey(currentDay), weekStartsOn)
          : null;
        const otherWeek =
          viewState != null &&
          targetWeek != null &&
          calendarWeekOf(localDateKey(viewState.anchor), weekStartsOn).firstDay !==
            targetWeek.firstDay;
        goToDay(currentDay);
        const date = dateFormat.format(currentDay, 'PPPP');
        announce(
          otherWeek && targetWeek
            ? t('views.tasks.jumpedToCurrentWeek', {
                date,
                week: calendarWeekName(t, targetWeek),
              })
            : t('views.tasks.jumpedToCurrent', { date }),
        );
      }
      onAfter?.();
    },
    [t, announce, pick, openTaskDialog, dateFormat, viewState, weekNumbers, weekStartsOn],
  );

  return { openForEvent, openForTask, openForTaskProjection };
}
