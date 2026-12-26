import { useCallback, useContext, useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import {
  calendarWeekName,
  calendarWeekOf,
  detectConference,
  eventWriteErrorMessage,
  invitationLocked,
  isRecurringProjection,
  localDateKey,
  parseDefaultDate,
  writeErrorMessage,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useDateFormat } from '../intl/dateFormat';
import { todayIsoKey } from '../intl/taskDay';
import {
  deleteTask,
  eventGroupsForEvents,
  getEventById,
  isCommandError,
  openExternalUrl,
  setEventColor,
  showContextMenu,
  updateEvent as apiUpdateEvent,
  type ContextMenuItemRequest,
} from '../api/client';
import { deleteEventByUser } from './invitationSendOffers';
import type {
  CalendarEvent,
  Task,
  TaskPriority,
  TaskStatus,
} from '../api/types';
import {
  cancellationNotice,
  isImportantPriority,
  isProviderOverride,
  normalPriority,
  sendsByFile,
  seriesIdOf,
} from '@aperio/shared';
import { duplicateTaskAndSay } from '../components/duplicateActions';
import { useCalendarStore } from './calendarStoreContext';
import { useDialogState } from './dialogStateContext';
import { meetingToo } from './meetingToo';
import { surfaceTaskNow } from './moveActions';
import { useTaskCascadeEnabled } from './taskCascadeContext';
import { useTaskPriorityAction } from './useTaskPriority';
import { useTaskStatusActions } from './useTaskStatusToggle';
import { ViewStateContext } from './viewStateContext';
import { deletedOrWaiting, taskDeleted, withWaiting } from './waitingWords';

/**
 * Native context menu for event chips and task rows. Mirrors the
 * sidebar's per-row menu (Phase 6f follow-up) but spans every
 * calendar surface — WeekView, DayView, MonthView, AgendaView, plus
 * the dedicated TaskView.
 *
 * Entries:
 *
 *   Events:
 *     - Beitreten         (only when the event carries a meeting link —
 *                          leads the menu, because that is what a meeting
 *                          is wanted for; see shared/conferencing.ts)
 *     - Bearbeiten        (open EventDialog)
 *     - Verschieben nach… (open MoveCopyDialog, defaultMode='move')
 *     - Kopieren nach…    (open MoveCopyDialog, defaultMode='copy')
 *     - ──
 *     - Löschen           (confirm + delete; recurring → series only,
 *                          callers needing per-occurrence still wire
 *                          their own DeleteEventScopeDialog branch)
 *
 *   Tasks:
 *     - Bearbeiten
 *     - Status >
 *         · Offen
 *         · In Arbeit
 *         · Erledigt
 *         · Abgebrochen
 *       (each entry is a check item; the one matching the task's
 *        current status carries a check-mark glyph, drawn by the OS)
 *     - Priorität >
 *         · Niedrig
 *         · Mittel
 *         · Hoch
 *       (same check-row shape as Status — a one-click priority change
 *        without opening the editor; in the two-level priority system
 *        this collapses to a single "Wichtig" check row)
 *     - Verschieben nach…
 *     - Kopieren nach…
 *     - ──
 *     - Löschen
 *
 * `position` is optional: omit for right-click triggers so the OS
 * anchors at the cursor; pass `{x, y}` for Shift+F10 / Menu-key
 * triggers so the menu appears near the focused row, not at a
 * stale cursor coordinate the user has long since moved.
 *
 * Why share a hook: the same menu shape, the same dispatch table,
 * and the same i18n strings repeat across five views. Centralising
 * keeps the labels in sync and the dispatch consistent — particularly
 * the recurring-event delete branch, which we want to surface the
 * same way everywhere.
 */

export interface ChipContextMenuActions {
  /** Open the menu for an event. */
  openForEvent: (
    event: CalendarEvent,
    position?: { x: number; y: number },
    onAfter?: () => void,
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
    /** The view's own delete flow, which asks first. Deleting someone else's
     *  meeting tells the organizer (83b), so the menu hands off to it instead
     *  of doing it on one keystroke. `tellGuests`: what the entry already says of
     *  the guests; undefined for the plain delete. */
    requestDelete?: (event: CalendarEvent, tellGuests?: boolean) => void;
  },
): ChipContextMenuActions {
  const requestDelete = options?.requestDelete;
  const { t } = useTranslation();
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
  const { priorityScale } = useTaskCascadeEnabled();
  const { colorLabels, calendars } = useCalendarStore();
  const calById = useMemo(
    () => new Map(calendars.map((c) => [c.id, c])),
    [calendars],
  );

  const openForEvent = useCallback(
    async (
      event: CalendarEvent,
      position?: { x: number; y: number },
      onAfter?: () => void,
    ) => {
      // Color submenu — a check row per (non-ad-hoc) label plus "none".
      // For external events this routes to a host-local override (no
      // provider write, so iCloud & co. never reject it); local events
      // keep their color on the row via update_event. Custom one-off
      // colors stay in the event dialog's picker.
      const colorSubmenu: ContextMenuItemRequest = {
        kind: 'submenu',
        label: t('chipMenu.color'),
        items: [
          {
            kind: 'check',
            id: 'color:none',
            label: t('chipMenu.colorNone'),
            checked: !event.color_label,
          },
          ...colorLabels
            .filter((l) => !l.ad_hoc)
            .map((l) => ({
              kind: 'check' as const,
              id: `color:${l.id}`,
              label: l.name,
              checked: event.color_label === l.id,
            })),
        ],
      };
      // A meeting the connected account ORGANIZES (with attendees, on a
      // scheduling-capable provider) is CANCELLED rather than deleted: with a
      // choice between notifying and a silent remove where the provider can
      // delete silently, and as the one "cancel & notify" entry where it
      // cannot (decision 80a). The shared rule the dialogs use too.
      const cancellation = cancellationNotice(calById.get(event.calendar_id), event);
      const readOnly = calById.get(event.calendar_id)?.read_only === true;
      // A meeting link, if this event carries one. Joining is what someone
      // wants from a meeting five minutes before it starts, so it leads the
      // menu — and it puts joining one keystroke from the calendar, without
      // opening the editor and hunting for the button. Detection is the shared
      // one: provider-independent and language-independent, so an invitation
      // that arrived from Outlook or eM Client offers this too.
      // Is this event already in a group? The entry has to say which of the
      // two things it does: "belongs together with…" reads like nothing has
      // been grouped yet, and on an event that IS grouped it hid the fact that
      // this is also where the group is read, added to and taken apart.
      //
      // A local read: one query against Aperio's own table, no provider, so
      // the menu can wait for it.
      let grouped = false;
      try {
        const found = await eventGroupsForEvents([
          { calendar_id: event.calendar_id, event_id: seriesIdOf(event) },
        ]);
        grouped = found.length > 0;
      } catch {
        // Unknown: the neutral wording is the one that is never wrong.
      }
      const conference = detectConference({
        location: event.location,
        description: event.description,
      });
      const items: ContextMenuItemRequest[] = [
        ...(conference
          ? [
              {
                id: 'join',
                // Same string as the button in the editor, deliberately: the
                // menu entry and the button do the same thing, and hearing the
                // same words in both places is what makes that obvious.
                label: t('conferencing.joinNamed', {
                  provider: t(`conferencing.provider.${conference.provider}`),
                }),
              },
              { kind: 'separator' as const },
            ]
          : []),
        { id: 'edit', label: t('chipMenu.edit') },
        // A calendar Aperio cannot write to: no Move and no Delete, as in the
        // editor; the calendar would refuse both (review round 2).
        ...(readOnly ? [] : [{ id: 'move', label: t('chipMenu.moveTo') }]),
        { id: 'copy', label: t('chipMenu.copyTo') },
        // "Belongs together with…" — the entry point to event groups. It sits
        // with edit/move/copy rather than near delete because it is a
        // statement about the event, not something done TO it: no provider
        // hears of it, and taking it back leaves nothing changed.
        {
          id: 'group',
          label: t(grouped ? 'chipMenu.manageGroup' : 'chipMenu.groupWith'),
        },
        // A meeting whose invitations the user sends as a file: the same
        // entry as the editor's button (DESIGN-invitation-file.md, E11).
        ...(sendsByFile(event, calById.get(event.calendar_id))
          ? [{ id: 'send-invitation', label: t('dialogs.sendInvitation.menu') }]
          : []),
        colorSubmenu,
        ...(readOnly
          ? []
          : [
              { kind: 'separator' as const },
              ...(cancellation === 'offer'
                ? [
                    { id: 'cancel-notify', label: t('chipMenu.cancelNotify') },
                    { id: 'cancel-silent', label: t('chipMenu.cancelSilent') },
                  ]
                : cancellation === 'always'
                  ? [{ id: 'cancel-notify', label: t('chipMenu.cancelNotify') }]
                  : [{ id: 'delete', label: t('chipMenu.delete') }]),
            ]),
      ];
      let selected: string | null = null;
      try {
        selected = await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
      }
      if (selected === 'join' && conference) {
        try {
          await openExternalUrl(conference.joinUrl);
        } catch (err) {
          const message = isCommandError(err) ? err.message : String(err);
          announce(t('conferencing.openFailed', { message }));
        }
      } else if (selected === 'edit') {
        openEventDialog(event);
      } else if (selected === 'group') {
        openEventGroup(event);
      } else if (selected === 'send-invitation') {
        openSendInvitation({ event, offer: 'menu' });
      } else if (selected === 'move') {
        openMoveCopy({ kind: 'event', event, defaultMode: 'move' });
      } else if (selected === 'copy') {
        openMoveCopy({ kind: 'event', event, defaultMode: 'copy' });
      } else if (
        selected === 'delete' ||
        selected === 'cancel-notify' ||
        selected === 'cancel-silent'
      ) {
        // Someone else's meeting: removing the account's copy is an answer
        // to the organizer, so the view's own dialog asks first. So does it
        // where the event has a meeting that could go too.
        const readCalendar = calendars.find((c) => c.id === event.calendar_id);
        if (
          requestDelete &&
          (invitationLocked(readCalendar, event) || (await meetingToo(event)) != null)
        ) {
          requestDelete(event, selected === 'delete' ? undefined : selected === 'cancel-notify');
          return;
        }
        // Recurring events: deleting via the chip context menu maps
        // to "delete the whole series". The per-occurrence variant
        // (DeleteEventScopeDialog) lives behind the per-view
        // keyboard handlers; keeping the menu simple is intentional.
        const id = seriesIdOf(event);
        // `cancel-notify`/`cancel-silent` only appear for a meeting we organize;
        // plain `delete` keeps the prior rule (notify iff attendees — the
        // adapters tolerate that from a non-organizer, falling back to a plain
        // delete).
        // A meeting invited by file is cancelled by Aperio's own file,
        // offered after the delete; never by its provider (review round 6).
        const send =
          selected === 'cancel-notify'
            ? true
            : selected === 'cancel-silent'
              ? false
              : event.invites_by_file !== true && event.attendees.length > 0;
        try {
          const kept = await deleteEventByUser(id, event.calendar_id, send, {
            mayWait: true,
          });
          const said =
            selected === 'cancel-notify'
              ? t('dialogs.event.meetingCancelled', { title: event.title })
              : t('dialogs.event.deleted', { title: event.title });
          announce(await deletedOrWaiting(said, kept, t));
          invalidateData();
        } catch (err) {
          // A delete that failed may have landed in part — a calendar walk
          // that lost an answer, a meeting cancelled before its DELETE
          // failed — so the view reads again, as its Delete key does (277).
          invalidateData();
          announce(eventWriteErrorMessage(err, t));
        }
      } else if (selected?.startsWith('color:')) {
        const raw = selected.slice('color:'.length);
        const next = raw === 'none' ? null : raw;
        const seriesId = seriesIdOf(event);
        const cal = calById.get(event.calendar_id);
        // Color rides update_event when the provider can store it natively:
        // local always, plus color-capable CalDAV (RFC 7986 COLOR). Otherwise
        // it goes to a host-local override (no provider PUT to be rejected).
        const storesColorNatively =
          cal?.account_id === 'local' || cal?.supports_event_color === true;
        // The colour read goes too: where no label is named, the host keeps
        // it, and "none" would take nothing away.
        const color = { color_label: next, color_hex: null };
        const saved: CalendarEvent[] = [];
        try {
          if (storesColorNatively) {
            // The series as stored, with only its colour changed: the row of
            // an occurrence carries that occurrence's start and end, and
            // written under the series' id it moved the whole series there.
            const series =
              event.id === seriesId
                ? event
                : await getEventById(seriesId, event.calendar_id);
            if (!series) {
              throw new Error(
                t('dialogs.event.seriesLoadFailed', { title: event.title }),
              );
            }
            saved.push(
              await apiUpdateEvent({ ...series, ...color }, event.calendar_id, {
                before: series,
                mayWait: true,
              }),
            );
            // A single change of the series keeps a colour of its own, so the
            // chip that was used would not show it: that row too, by its own
            // id and with only its colour changed. A CalDAV server keeps both
            // in one resource, whose ETag the series' write just changed, and
            // a server that rewrites the body answers without the new one
            // (RFC 4791 §5.3.4): so no ETag at all, and the adapter matches
            // against the resource as it reads it now. The series' write has
            // just checked the user's view against that same resource
            // (review rounds 2 and 3).
            if (isProviderOverride(event)) {
              saved.push(
                await apiUpdateEvent({ ...event, ...color, etag: null }, event.calendar_id, {
                  before: event,
                  mayWait: true,
                }),
              );
            }
          } else {
            await setEventColor(seriesId, event.calendar_id, next);
            // Colours are looked up by exact id: a single change of the
            // series wears its own.
            if (isProviderOverride(event)) {
              await setEventColor(event.id, event.calendar_id, next);
            }
          }
          announce(
            await withWaiting(t('chipMenu.colorSet', { title: event.title }), saved, t, {
              many: false,
            }),
          );
          invalidateData();
        } catch (err) {
          invalidateData();
          announce(eventWriteErrorMessage(err, t));
        }
      }
      onAfter?.();
    },
    [
      t,
      announce,
      openEventDialog,
      openMoveCopy,
      openEventGroup,
      openSendInvitation,
      invalidateData,
      colorLabels,
      calById,
      calendars,
      requestDelete,
    ],
  );

  const openForTask = useCallback(
    async (
      task: Task,
      position?: { x: number; y: number },
      onAfter?: () => void,
    ) => {
      // Status submenu — every status is a check row so the OS draws
      // its native check-mark next to the row that matches the task's
      // current state. Sighted users glance, SR users hear "checked"
      // from the platform itself.
      const statusSubmenu: ContextMenuItemRequest = {
        kind: 'submenu',
        label: t('chipMenu.status'),
        items: (
          ['open', 'in_progress', 'completed', 'cancelled'] as TaskStatus[]
        ).map((s) => ({
          kind: 'check' as const,
          id: `status:${s}`,
          label: t(`chipMenu.statusValue.${s}`),
          checked: task.status === s,
        })),
      };
      // Priority submenu — Low / Medium / High as check rows, in the
      // same order as the editor's priority picker. The row matching the
      // task's current priority carries the OS check-mark, just like the
      // status submenu. Reuses the dialog's priority labels so the wording
      // lives in one place; medium is the neutral default. A one-click
      // priority change without opening the editor.
      // Two levels: one check row. A submenu of three would offer a scale
      // the user has switched off, and two of its rows would mean the same
      // thing.
      const prioritySubmenu: ContextMenuItemRequest =
        priorityScale === 'two'
          ? {
              kind: 'check',
              id: 'important',
              label: t('chipMenu.important'),
              checked: isImportantPriority(task.priority),
            }
          : {
              kind: 'submenu',
              label: t('chipMenu.priority'),
              items: (['low', 'medium', 'high'] as TaskPriority[]).map((p) => ({
                kind: 'check' as const,
                id: `priority:${p}`,
                label: t(`dialogs.task.priority.${p}`),
                checked: task.priority === p,
              })),
            };
      // Subtasks can't be moved or copied independently — they're
      // glued to their parent. Hide the Move/Copy entries entirely
      // so the user doesn't see a path that leads nowhere; the
      // parent's row carries the moveable handle for the whole
      // family.
      const isSubtask = task.parent_id !== null;
      // "Ins Backlog holen" — only for a deferred task (a future resurface
      // day waiting in the "Zukünftig" group, DESIGN §9.12). Clearing the
      // resurface date pulls it back into the active backlog now.
      const isDeferred = task.resurface_date !== null;
      const items: ContextMenuItemRequest[] = [
        { id: 'edit', label: t('chipMenu.edit') },
        // Planning had a keystroke (Shift+D) and nothing else — no entry
        // anywhere in the UI, so on a touchpad, or for anyone who had not
        // memorised it, deciding WHEN a task happens meant opening the whole
        // editor. It sits right after Edit because for a backlog task it is
        // the most frequent thing anyone wants to do to it.
        { id: 'plan', label: t('chipMenu.plan') },
        { id: 'duplicate', label: t('chipMenu.duplicate') },
        statusSubmenu,
        prioritySubmenu,
        ...(isDeferred
          ? ([
              { id: 'surface', label: t('chipMenu.bringToBacklog') },
            ] as ContextMenuItemRequest[])
          : []),
        ...(isSubtask
          ? []
          : ([
              { id: 'move', label: t('chipMenu.moveTo') },
              { id: 'copy', label: t('chipMenu.copyTo') },
            ] as ContextMenuItemRequest[])),
        { kind: 'separator' },
        { id: 'delete', label: t('chipMenu.delete') },
      ];
      let selected: string | null = null;
      try {
        selected = await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
      }
      if (selected === 'edit') {
        openTaskDialog(task);
      } else if (selected === 'plan') {
        openPlanTask(task);
      } else if (selected === 'duplicate') {
        // Same primitive as the Ctrl+D shortcut and the mobile menu — a flat,
        // in-place copy in the same list (no subtree, parent_id reset).
        await duplicateTaskAndSay(task, { announce, invalidateData, t });
      } else if (selected === 'move') {
        openMoveCopy({ kind: 'task', task, defaultMode: 'move' });
      } else if (selected === 'copy') {
        openMoveCopy({ kind: 'task', task, defaultMode: 'copy' });
      } else if (selected?.startsWith('status:')) {
        const next = selected.slice('status:'.length) as TaskStatus;
        await setTaskStatus(task, next);
      } else if (selected === 'important') {
        // Clearing lands on `medium`, the neutral middle: what the task was
        // before it became important is not recorded anywhere.
        await setTaskPriority(
          task,
          isImportantPriority(task.priority) ? normalPriority() : 'high',
        );
      } else if (selected?.startsWith('priority:')) {
        const next = selected.slice('priority:'.length) as TaskPriority;
        await setTaskPriority(task, next);
      } else if (selected === 'surface') {
        try {
          const saved = await surfaceTaskNow(task);
          const said = t('chipMenu.broughtToBacklog', { title: task.title });
          announce(await withWaiting(said, [saved], t));
          invalidateData();
        } catch (err) {
          invalidateData();
          announce(writeErrorMessage(err, t));
        }
      } else if (selected === 'delete') {
        // A task has no deletion of one turn: it goes with its repeat.
        try {
          const deleted = await deleteTask({ task, today: todayIsoKey() });
          announce(
            await taskDeleted(deleted, t('dialogs.task.deleted', { title: task.title }), t),
          );
          invalidateData();
        } catch (err) {
          // A delete whose answer was lost may have landed: the view reads
          // again.
          invalidateData();
          announce(writeErrorMessage(err, t));
        }
      }
      onAfter?.();
    },
    [
      t,
      announce,
      openTaskDialog,
      openMoveCopy,
      openPlanTask,
      invalidateData,
      setTaskStatus,
      setTaskPriority,
      priorityScale,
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
      let selected: string | null = null;
      try {
        selected = await showContextMenu(items, position);
      } catch (err) {
        console.warn('show_context_menu failed', err);
      }
      if (selected === 'edit') {
        openTaskDialog(seriesTask);
      } else if (selected === 'goToCurrent' && currentDay != null) {
        // The week, read before the jump moves the view: the selection now
        // sits on the task, whose name says no week, where the day cell the
        // jump used to land on said it.
        const targetWeek = viewState?.weekNumbers
          ? calendarWeekOf(localDateKey(currentDay), viewState.weekStartsOn)
          : null;
        const otherWeek =
          viewState != null &&
          targetWeek != null &&
          calendarWeekOf(localDateKey(viewState.anchor), viewState.weekStartsOn).firstDay !==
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
    [t, announce, openTaskDialog, dateFormat, viewState],
  );

  return { openForEvent, openForTask, openForTaskProjection };
}
