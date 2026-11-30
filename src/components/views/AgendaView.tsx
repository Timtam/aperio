import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import type { CalendarEvent } from '../../api/types';
import { useAnnouncer } from '../../a11y/announcerContext';
import { useAutoFocus } from '../../hooks/useAutoFocus';
import { useDayStepCue } from '../../hooks/useDayStepCue';
import { usePageTurnAnnouncement } from '../../hooks/usePageTurnAnnouncement';
import { useDeferredLoading } from '../../hooks/useDeferredLoading';
import { localDateKey } from '../../intl/dateKey';
import { useDateFormat } from '../../intl/dateFormat';
import { labelsLookup, resolveEventColor } from '../../intl/eventColor';
import {
  isSeriesOccurrence,
  occurrenceIsoOf,
  seriesIdOf,
  thisAndFutureDeletedKey,
} from '../../intl/recurrence';
import {
  collapseEventGroups,
  groupBadge,
  eventInstanceKey,
  type CollapsedRow,
  eventWriteErrorMessage,
  shownInNotice,
  withDeletionsNotRestored,
  calendarWeekLabel,
  calendarWeekName,
  calendarWeeks,
  weekOpenings,
  type CalendarWeek,
} from '@aperio/shared';
import {
  expandToDayOccurrences,
  type DayOccurrence,
} from '../../intl/multiDay';
import { useCalendarStore } from '../../state/calendarStoreContext';
import { useChipContextMenu } from '../../state/useChipContextMenu';
import { useDialogState } from '../../state/dialogStateContext';
import { useEvents } from '../../state/useEvents';
import { useEventGroups } from '../../state/useEventGroups';
import { useViewState } from '../../state/viewStateContext';
import { visibleRange } from '../../state/viewMath';
import { DayCheckInButton } from '../DayCheckInButton';
import {
  duplicateEvent,
  duplicatedSentence,
  duplicateFailedSentence,
} from '../duplicateActions';
import { DeleteEventConfirm } from '../DeleteEventConfirm';
import { DeleteEventScopeDialog } from '../DeleteEventScopeDialog';
import {
  deleteEventByUser,
  skipOccurrenceByUser,
} from '../../state/invitationSendOffers';
import { deleteThisAndFuture } from '../../state/deleteSeriesFromOccurrence';

/**
 * Agenda — flat, chronologically ordered listbox of events with visual
 * day separators.
 *
 * DESIGN.md section 3.3 calls for a `role="list"` with nested
 * `role="listitem"` for day groups, but a content list isn't navigable
 * by arrow keys and tabIndex=-1 on the surrounding section made NVDA
 * drop out of focus mode. Listbox + `aria-activedescendant` matches the
 * keyboard model the spec asks for (Arrow Up/Down between events) and
 * keeps the screen reader in focus mode end-to-end.
 *
 * Date context isn't lost: the day label is folded into the option's
 * `aria-label`, so jumping into the middle of a group still announces
 * the date. The visual day separators between options are
 * `aria-hidden` — purely sighted-user affordance.
 */
export function AgendaView() {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { anchor, weekStartsOn, weekNumbers } = useViewState();
  const fmt = useDateFormat();
  const { openEventDialog, openMoveCopy, invalidateData, stepWriteWait } = useDialogState();
  // A Ctrl+D on its way (see the handler).
  const duplicating = useRef(false);

  const range = useMemo(() => visibleRange('agenda', anchor), [anchor]);
  const { events: allEvents, calendarById, loading } = useEvents(range);
  // The chip menu hands a locked invitation's delete to this view's own
  // flow, which asks first (83b). The view defines it further down, so the
  // menu gets a stable wrapper.
  const requestDeleteRef = useRef<(event: CalendarEvent) => void>(() => {});
  const requestDeleteFromMenu = useCallback(
    (event: CalendarEvent) => requestDeleteRef.current(event),
    [],
  );
  const { openForEvent: openEventMenu } = useChipContextMenu({
    requestDelete: requestDeleteFromMenu,
  });
  const { colorLabels, calendars } = useCalendarStore();
  const labelById = useMemo(() => labelsLookup(colorLabels), [colorLabels]);

  // The range as well as the events: with both in hand the hook can also
  // repair members whose provider id changed, and group a videoconference
  // meeting with the appointment it belongs to (DESIGN-event-groups.md). It
  // hands back the rows to show — without the meetings whose appointment is
  // in view and not grouped with them.
  const { groups, events } = useEventGroups(allEvents, range);

  // Expand multi-day all-day events into one renderable row per
  // covered day. A 14-day vacation becomes 14 rows, each carrying
  // "Tag 3 von 14" position info; keyboard focus / Enter / Delete
  // operate on the underlying event via `occurrences[activeIndex].ev`.
  const allOccurrences = useMemo(
    () => expandToDayOccurrences(events, range),
    [events, range],
  );
  /**
   * One row per appointment instead of one per copy — folded PER DAY, which
   * is the contract `collapseEventGroups` documents: a recurring appointment
   * renders a row per day, so judged across the whole agenda its own days
   * would look exactly like copies that disagree.
   */
  const { occurrences, groupRows } = useMemo(() => {
    const byDay = new Map<string, DayOccurrence[]>();
    for (const occ of allOccurrences) {
      const key = localDateKey(occ.day);
      byDay.set(key, [...(byDay.get(key) ?? []), occ]);
    }
    const kept: DayOccurrence[] = [];
    const rows = new Map<string, CollapsedRow<CalendarEvent>>();
    for (const [dayKey, dayOccurrences] of byDay) {
      const folded = collapseEventGroups(
        dayOccurrences.map((o) => o.ev),
        groups,
        seriesIdOf,
      );
      const survivors = new Set(folded.map((row) => eventInstanceKey(row.event)));
      for (const row of folded) {
        rows.set(`${eventInstanceKey(row.event)}@${dayKey}`, row);
      }
      for (const occ of dayOccurrences) {
        if (survivors.has(eventInstanceKey(occ.ev))) kept.push(occ);
      }
    }
    return { occurrences: kept, groupRows: rows };
  }, [allOccurrences, groups]);

  const [focusIndex, setFocusIndex] = useState(0);

  useEffect(() => {
    if (focusIndex >= occurrences.length) {
      setFocusIndex(Math.max(0, occurrences.length - 1));
    }
  }, [occurrences.length, focusIndex]);
  // The entry the list stands on in this render, the shrink already applied:
  // what the screen reader is pointed at and what the week cue compares.
  const activeIndex = Math.min(focusIndex, Math.max(0, occurrences.length - 1));

  // Deferred indicator — see DayView for the full rationale.
  // Restarted on every new range (see WeekView).
  const showLoading = useDeferredLoading(loading, 200, range.start.getTime());
  useEffect(() => {
    if (showLoading) announce(t('views.loading'));
  }, [showLoading, announce, t]);

  const idPrefix = useId();
  const itemId = useCallback(
    (i: number) => `${idPrefix}-item-${i}`,
    [idPrefix],
  );
  const listRef = useAutoFocus<HTMLUListElement>(!loading);

  // The calendar week of each entry, from the core, and the days that open a
  // week in the list: their separator shows it for the eye (TODO B15 step 5).
  const occurrenceWeeks = useMemo(
    () =>
      calendarWeeks(
        occurrences.map((occ) => localDateKey(occ.day)),
        weekStartsOn,
      ).map((answer) => answer.week),
    [occurrences, weekStartsOn],
  );
  const weekLabelOnDay = useMemo(() => {
    if (!weekNumbers) return new Map<string, string>();
    const dayKeys = [...new Set(occurrences.map((occ) => localDateKey(occ.day)))];
    return new Map(
      weekOpenings(dayKeys, weekStartsOn).map((answer) => [
        answer.day,
        calendarWeekLabel(t, answer.week),
      ]),
    );
  }, [occurrences, weekNumbers, weekStartsOn, t]);
  // The entry a step lands on names its week when the step crossed into
  // another one, forward or back: the step here is an entry, not a day, so
  // the next meeting on the same day says no week again. Read from the index
  // clamped here, in render: the effect above corrects the state a frame
  // later, and that frame stood on no entry and pointed at none.
  const focusedOccurrence = occurrences[activeIndex];
  const [entryStep, dropEntryStep] = useDayStepCue(
    focusedOccurrence
      ? `${eventInstanceKey(focusedOccurrence.ev)}@${localDateKey(focusedOccurrence.day)}`
      : '',
    occurrenceWeeks[activeIndex]?.firstDay ?? '',
    listRef.current?.contains(document.activeElement) ?? false,
  );
  const weekCue = weekNumbers && entryStep.inWidget && entryStep.crossedWeek;
  // Paged from outside the list, onto a stretch with nothing in it, or with
  // the same entry first: say where the agenda now starts. Where the focused
  // entry or the check-in button renamed itself, it names the day.
  usePageTurnAnnouncement(
    t('views.agenda.pageFrom', { day: fmt.format(range.start, 'PPPP') }),
    listRef,
    { focusNameSays: true },
  );

  const [confirmTarget, setConfirmTarget] = useState<CalendarEvent | null>(
    null,
  );
  const [scopeTarget, setScopeTarget] = useState<CalendarEvent | null>(null);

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
        // Local view-state dialogs don't go through DialogState.close(),
        // so the dataVersion bump has to be explicit here.
        invalidateData();
      } catch (err) {
        // A delete that failed may have landed in part — a series cut short —
        // so the list reads again, as the grids do (decision 277).
        invalidateData();
        // In words, as the editors say it: a provider's refusal included, such
        // as a cut on a clock Aperio cannot read (decision 256).
        announce(eventWriteErrorMessage(err, t));
      }
    },
    [announce, t, i18n.language, invalidateData],
  );

  const requestDelete = useCallback((ev: CalendarEvent) => {
    // A calendar Aperio cannot write to: said, and nothing asked (the Delete
    // key; editor and menu offer no Delete there).
    if (calendarById.get(ev.calendar_id)?.read_only === true) {
      announce(t('views.readOnlyCalendar.deleteRefused', { title: ev.title }));
      return;
    }
    // Recurring-aware delete prompt: ask "this occurrence vs whole
    // Only a synthetic EXPANDED occurrence has a single instance to delete, so
    // only it gets the occurrence-vs-series choice. A bare recurring master row
    // (an unexpandable RRULE) has no single occurrence — offering "this
    // occurrence" there would fall through to a full-series delete — so it takes
    // the plain confirm (which deletes the series).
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
      const ev = occurrences[activeIndex]?.ev;
      if (e.ctrlKey || e.metaKey) {
        if (e.key.toLowerCase() === 'd' && !e.shiftKey && !e.altKey) {
          e.preventDefault();
          if (ev) {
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
        if (ev) openMoveCopy({ kind: 'event', event: ev });
        return;
      }
      if (occurrences.length === 0) return;
      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault();
          setFocusIndex((i) => Math.min(i + 1, occurrences.length - 1));
          return;
        case 'ArrowUp':
          e.preventDefault();
          setFocusIndex((i) => Math.max(i - 1, 0));
          return;
        case 'Home':
          e.preventDefault();
          setFocusIndex(0);
          return;
        case 'End':
          e.preventDefault();
          setFocusIndex(occurrences.length - 1);
          return;
        case 'Enter':
        case ' ':
        case 'Spacebar': {
          e.preventDefault();
          if (ev) openEventDialog(ev);
          return;
        }
        case 'Delete':
        case 'Backspace': {
          e.preventDefault();
          if (ev) requestDelete(ev);
          return;
        }
        case 'ContextMenu':
        case 'F10': {
          if (e.key === 'F10' && !e.shiftKey) return;
          e.preventDefault();
          if (ev) {
            const target = e.currentTarget as HTMLElement;
            const id = itemId(activeIndex);
            const node = target.ownerDocument?.getElementById(id);
            const rect = node?.getBoundingClientRect();
            const pos = rect
              ? { x: rect.left, y: rect.bottom }
              : undefined;
            void openEventMenu(ev, pos);
          }
          return;
        }
        default:
          return;
      }
    },
    [
      occurrences,
      activeIndex,
      invalidateData,
      openEventDialog,
      openMoveCopy,
      announce,
      t,
      requestDelete,
      openEventMenu,
      itemId,
      stepWriteWait,
      calendars,
    ],
  );

  return (
    <section
      aria-label={t('views.agenda.title')}
      className="view view--agenda"
    >
      <header className="view__header">
        <h2>{t('views.agenda.title')}</h2>
        <span className="view__subtitle">
          {fmt.format(range.start, 'PPP')} – {fmt.format(range.end, 'PPP')}
        </span>
        {/* This view has no focused DAY — its rows are events, and its day
            separators are hidden from the accessibility tree by design — so
            the check-in aims at the day the list starts on, which is the day
            the user navigated to. */}
        <DayCheckInButton day={localDateKey(range.start)} />
      </header>

      {showLoading && (
        <p className="view__loading" aria-hidden="true">
          {t('views.loading')}
        </p>
      )}

      <ul
        ref={listRef}
        role="listbox"
        data-region-target
        tabIndex={0}
        aria-label={t('views.agenda.eventList')}
        aria-activedescendant={
          occurrences.length > 0 ? itemId(activeIndex) : undefined
        }
        // The day of the focused entry: the agenda moves its own focus, not
        // the anchor, and the K key says the week of this day.
        data-active-day={
          occurrences[activeIndex]
            ? localDateKey(occurrences[activeIndex].day)
            : undefined
        }
        onKeyDown={handleKeyDown}
        onBlur={(e) => {
          // Back in the list, the entry need not say the week again.
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
            dropEntryStep();
          }
        }}
        className="agenda-list"
      >
        {occurrences.length === 0 ? (
          <li role="presentation" className="agenda-list__empty">
            {t('views.agenda.empty')}
          </li>
        ) : (
          renderOccurrences(occurrences, activeIndex, {
            groupRows,
            calendarById,
            labelById,
            fmt,
            t,
            itemId,
            weekCue,
            weekOf: (i) => occurrenceWeeks[i],
            weekLabelOnDay,
            onSelect: setFocusIndex,
            onOpen: (event) => {
              openEventDialog(event);
            },
            onContextMenu: (event) => {
              void openEventMenu(event);
            },
          })
        )}
      </ul>

      <DeleteEventConfirm
        event={confirmTarget}
        onClose={() => setConfirmTarget(null)}
        onDelete={(ev, send) => void performDelete(ev, 'series', send)}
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

interface RenderContext {
  /** The folded rows, keyed `<eventInstanceKey>@<dayKey>` — what each row
   *  stands for, when it stands for more than itself. */
  groupRows: Map<string, CollapsedRow<CalendarEvent>>;
  calendarById: Parameters<typeof resolveEventColor>[1];
  labelById: Parameters<typeof resolveEventColor>[2];
  fmt: ReturnType<typeof useDateFormat>;
  t: (key: string, vars?: Record<string, unknown>) => string;
  itemId: (i: number) => string;
  /** Whether the focused entry names its week: the step onto it crossed
   *  into another one. */
  weekCue: boolean;
  weekOf: (i: number) => CalendarWeek | undefined;
  /** "KW 45" on the separators of the days that open a week. */
  weekLabelOnDay: ReadonlyMap<string, string>;
  onSelect: (i: number) => void;
  onOpen: (event: CalendarEvent, index: number) => void;
  onContextMenu: (event: CalendarEvent, index: number) => void;
}

function renderOccurrences(
  occurrences: DayOccurrence[],
  focusIndex: number,
  ctx: RenderContext,
): JSX.Element[] {
  const out: JSX.Element[] = [];
  let lastDayKey: string | null = null;

  occurrences.forEach((occ, i) => {
    const { ev, day, span } = occ;
    const dayKey = localDateKey(day);

    // Visual-only day separator. aria-hidden so the screen reader
    // never reads it; the date is encoded into each option's aria-label.
    if (dayKey !== lastDayKey) {
      lastDayKey = dayKey;
      out.push(
        <li
          key={`sep-${dayKey}`}
          role="presentation"
          aria-hidden="true"
          className="agenda-list__day"
        >
          {ctx.fmt.format(day, 'PPPP')}
          {ctx.weekLabelOnDay.has(dayKey) && ` · ${ctx.weekLabelOnDay.get(dayKey)}`}
        </li>,
      );
    }

    const cal = ctx.calendarById.get(ev.calendar_id);
    const color = resolveEventColor(ev, ctx.calendarById, ctx.labelById);
    const timeLabel = ev.all_day
      ? ctx.t('views.allDay')
      : `${ctx.fmt.format(new Date(ev.start), 'p')} – ${ctx.fmt.format(new Date(ev.end), 'p')}`;
    const week = i === focusIndex && ctx.weekCue ? ctx.weekOf(i) : undefined;
    const ariaBase = ctx.t(week ? 'views.agenda.eventLabelWeek' : 'views.agenda.eventLabel', {
      day: ctx.fmt.format(day, 'PPPP'),
      week: week ? calendarWeekName(ctx.t, week) : undefined,
      title: ev.title,
      time: timeLabel,
      calendar: cal?.name ?? '—',
    });
    // What this row stands for, if it stands for more than itself. The count
    // comes from the group, so a copy in a switched-off calendar is counted
    // too — that is what makes it match what the user knows they keep.
    const groupRow = ctx.groupRows.get(`${eventInstanceKey(ev)}@${dayKey}`);
    const groupSuffix = groupRow?.group
      ? groupRow.diverged
        ? ctx.t('views.eventGroupDivergedSuffix', {
            count: groupRow.otherMembers,
          })
        : ctx.t('views.eventGroupSuffix', {
            count: groupRow.otherMembers,
            calendars: groupRow.calendarIds
              .map((id) => ctx.calendarById.get(id)?.name ?? id)
              .join(', '),
          })
      : '';
    const badge = groupRow ? groupBadge(groupRow) : null;
    const aria =
      (span
        ? ariaBase +
          ctx.t('views.multiDaySuffix', {
            day: span.dayIndex,
            total: span.totalDays,
          })
        : ariaBase) +
      groupSuffix +
      (ev.cancelled ? ctx.t('views.eventCancelledSuffix') : '');
    const focused = i === focusIndex;

    out.push(
      <li
        key={`${eventInstanceKey(ev)}@${dayKey}`}
        id={ctx.itemId(i)}
        role="option"
        aria-selected={focused}
        aria-label={aria}
        className={
          'agenda-list__item' +
          (focused ? ' agenda-list__item--focused' : '') +
          (ev.cancelled ? ' agenda-list__item--cancelled' : '') +
          (span ? ' agenda-list__item--multiday' : '')
        }
        style={
          color.hex
            ? ({ '--event-color': color.hex } as React.CSSProperties)
            : undefined
        }
        onClick={() => ctx.onSelect(i)}
        onDoubleClick={(e) => {
          // Open the editor, mirroring the task chips (single click just
          // moves focus; the keyboard path is Enter).
          e.stopPropagation();
          ctx.onSelect(i);
          ctx.onOpen(ev, i);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          ctx.onSelect(i);
          ctx.onContextMenu(ev, i);
        }}
      >
        <span className="agenda-list__time">{timeLabel}</span>
        <span className="agenda-list__title">
          {ev.title}
          {span && (
            <span className="agenda-list__span">
              {' '}
              {ctx.t('views.multiDayCompact', {
                day: span.dayIndex,
                total: span.totalDays,
              })}
            </span>
          )}
          {/* Folding was audible and invisible. `aria-hidden` — the option's
              label says it in words. */}
          {badge && (
            <span
              className={
                'agenda-list__group' +
                (groupRow?.diverged ? ' agenda-list__group--diverged' : '')
              }
              aria-hidden="true"
            >
              {' '}
              {badge}
            </span>
          )}
        </span>
        {cal && <span className="agenda-list__cal">{cal.name}</span>}
      </li>,
    );
  });

  return out;
}
