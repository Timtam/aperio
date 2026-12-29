import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { askAndRemoveEvent, readErrorMessage, sendsByFile } from '@aperio/shared';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';

import type { AgendaRow, CalendarView, ColorLabel } from '@aperio/shared';
import {
  agendaRows,
  calendarView,
  EMPTY_VIEW,
  groupBadge,
  eventInstanceKey,
  localTimeZone,
  pendingSuffix,
  rowTimes,
  calendarWeekLabel,
  calendarWeekName,
  weekOpenings,
} from '@aperio/shared';

import {
  Calendar,
  CalendarEvent,
  calendarWindow,
  listCalendars,
} from '../api/calendar';
import { listColorLabels } from '../api/colorLabels';
import { ActionsMenu, type MenuAction } from '../components/ActionsMenu';
import { CalendarActions } from '../components/CalendarActions';
import { useNewEventOnDay } from '../components/useNewEventOnDay';
import { useNewTaskOnDay } from '../components/useNewTaskOnDay';
import { CalendarPager } from '../components/CalendarPager';
import { useCalendarPagerOwnsHeading } from '../components/useCalendarPagerOwnsHeading';
import { CalendarViewSwitcher } from '../components/CalendarViewSwitcher';
import { JumpToDateButton } from '../components/JumpToDateButton';
import { PendingGlyph } from '../components/PendingGlyph';
import { CALENDAR_VIEW_ROUTE } from '../components/calendarViews';
import { useDeferredLoading } from '../hooks/useDeferredLoading';
import { joinAction, openConference } from '../intl/conferencing';
import { resolveEventColor } from '../intl/eventColor';
import { useCacheReload } from '../state/cacheObserver';
import { hapticLoadBegin, hapticLoadEnd } from '../state/haptics';
import { useCalendarVisibility } from '../state/calendarVisibility';
import { editEventWithScope } from '../state/eventEditScope';
import { useAfterWrite } from '../state/afterWrite';
import { askAndDeleteEvent } from '../state/eventRemoval';
import { useDuplicateEvent } from '../state/useDuplicateEvent';
import type { RootStackScreenProps } from '../navigation/types';
import { peekWeekNumbers, readWeekNumbers } from '../settings/weekNumbers';
import { peekWeekStart, readWeekStart, type WeekStart } from '../settings/weekStart';
import { MagicTapView } from '../components/MagicTapView';
import { useThemedStyles, type ThemeColors } from '../theme';
import { chrome } from '../theme/uiScale';

// Accessible Agenda view — a flat ~30-day-forward list of events grouped by
// day, the screen-reader-natural sibling of the day view (EventsScreen). The
// core lays out the days (`calendar_window`), `agendaRows` makes the list of them
// (shared with desktop). Each day gets an accessible header row; the full day is also folded into every event row's
// label so a row read in isolation still announces its date.

const AGENDA_DAYS = 30;

/** Local-midnight clone of `date`. */
function localMidnight(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

function addDays(date: Date, days: number): Date {
  const next = new Date(date);
  next.setDate(next.getDate() + days);
  return next;
}

function addMonths(date: Date, months: number): Date {
  const next = new Date(date);
  next.setMonth(next.getMonth() + months);
  return next;
}


export default function AgendaScreen({
  route,
  navigation,
}: RootStackScreenProps<'Agenda'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { hidden } = useCalendarVisibility();

  // Window anchor (local midnight); seeded from the switcher's `anchor` param so
  // switching Day⇄Agenda keeps the selected date, else today.
  const [anchor, setAnchor] = useState(() => {
    const seed = route.params?.anchor ? new Date(route.params.anchor) : new Date();
    return localMidnight(Number.isNaN(seed.getTime()) ? new Date() : seed);
  });
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  const [view, setView] = useState<CalendarView>(EMPTY_VIEW);
  const [loading, setLoading] = useState(true);
  // "Loading …" only when the wait is long enough to notice (desktop parity).
  const showLoading = useDeferredLoading(loading);
  const [error, setError] = useState<string | null>(null);
  // A failed write's line, apart from a load's: a load clears only its own,
  // so a refresh after the write leaves it. It goes with the next write that
  // succeeds, another window, or the screen's return from elsewhere (the
  // editor), where the person acted again. Mirrors CalendarDayList.
  const [writeError, setWriteError] = useState<string | null>(null);
  // First load blanks; later reloads (focus return, delete/edit, cache refresh)
  // keep the current list on screen and refresh in place — the view stays open
  // instead of flashing the loading screen.
  const hasLoadedRef = useRef(false);
  // Long-press action menu — the sighted twin of the rows'/headers' SR custom
  // actions (one shared action list feeds both).
  const [menu, setMenu] = useState<{
    title: string;
    actions: MenuAction[];
    onAction: (name: string) => void;
  } | null>(null);
  // Request epoch — focus, a cache-refresh push and an anchor change can each
  // fire load() while another is in flight; a slower OLDER load must not
  // overwrite a newer window's results (mirrors CalendarDayList). With
  // keep-view-open there's no loading flash to mask such a lost update, so the
  // guard matters more.
  const reqToken = useRef(0);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  const calendarsById = useMemo(
    () => new Map(calendars.map((c) => [c.id, c])),
    [calendars],
  );
  const labelsById = useMemo(
    () => new Map(colorLabels.map((l) => [l.id, l])),
    [colorLabels],
  );

  // The visible window: anchor 00:00 → end of (anchor + 30 days).
  const range = useMemo(() => {
    const start = localMidnight(anchor);
    const end = addDays(start, AGENDA_DAYS);
    end.setHours(23, 59, 59, 999);
    return { start, end };
  }, [anchor]);
  useEffect(() => {
    setWriteError(null);
  }, [range]);

  const fmtFullDate = useCallback(
    (d: Date) =>
      d.toLocaleDateString(i18n.language, {
        weekday: 'long',
        year: 'numeric',
        month: 'long',
        day: 'numeric',
      }),
    [i18n.language],
  );
  const fmtShortDate = useCallback(
    (d: Date) =>
      d.toLocaleDateString(i18n.language, { year: 'numeric', month: 'long', day: 'numeric' }),
    [i18n.language],
  );
  const timeLabel = useCallback(
    ({ dayKey, row }: AgendaRow): string => {
      if (row.event.all_day) return t('views.allDay');
      const { start, end } = rowTimes(row, dayKey, (at) =>
        at.toLocaleTimeString(i18n.language, { hour: '2-digit', minute: '2-digit' }),
      );
      return `${start}–${end}`;
    },
    [i18n.language, t],
  );

  const load = useCallback(async () => {
    const token = (reqToken.current += 1);
    if (!hasLoadedRef.current) setLoading(true);
    setError(null);
    hapticLoadBegin();
    try {
      const [cals, labels] = await Promise.all([
        listCalendars(),
        listColorLabels().catch(() => [] as ColorLabel[]),
      ]);
      const shown = await calendarWindow({
        calendar_ids: cals.filter((c) => !hidden.has(c.id)).map((c) => c.id),
        start: range.start.toISOString(),
        end: range.end.toISOString(),
        device: localTimeZone(),
      });
      // A newer load superseded this one — drop these stale results so a slow
      // older window can't overwrite the fresh one.
      if (reqToken.current !== token) return;
      setCalendars(cals);
      setColorLabels(labels);
      setView(calendarView(shown));
      hasLoadedRef.current = true;
    } catch (err) {
      if (reqToken.current !== token) return;
      // A load: a busy provider says so, never that nothing was changed.
      const message = readErrorMessage(err, t);
      setError(message);
      announce(t('mobile.error', { message }));
    } finally {
      if (reqToken.current === token) setLoading(false);
      // Balances hapticLoadBegin above — always, even for a superseded load.
      hapticLoadEnd();
    }
  }, [announce, range, t, hidden]);

  // Reload when the window changes or the screen regains focus (after the editor).
  useEffect(() => {
    const unsubscribe = navigation.addListener('focus', () => {
      setWriteError(null);
      void load();
    });
    void load();
    return unsubscribe;
  }, [navigation, load]);

  // Live-update while focused when an external calendar-cache refresh lands (the
  // root observer already announced it politely; this just re-reads the window).
  useCacheReload('calendar', load);

  const entries = useMemo(() => agendaRows(view), [view]);

  // Per-day event counts for the accessible day-header labels.
  const dayCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const { dayKey } of entries) counts.set(dayKey, (counts.get(dayKey) ?? 0) + 1);
    return counts;
  }, [entries]);

  // The synced week prefs, from the values the app read at launch, re-read
  // whenever the screen regains focus (Settings, another device).
  const [weekStart, setWeekStart] = useState<WeekStart>(peekWeekStart);
  const [weekNumbers, setWeekNumbers] = useState<boolean>(peekWeekNumbers);
  useEffect(() => {
    const read = () => {
      void readWeekStart().then(setWeekStart);
      void readWeekNumbers().then(setWeekNumbers);
    };
    const unsubscribe = navigation.addListener('focus', read);
    read();
    return unsubscribe;
  }, [navigation]);
  // The first day each week reaches in the list names that week in its
  // header (calendar-week TODO, step 5): a fixed place, as in the month list.
  const headerWeeks = useMemo(() => {
    if (!weekNumbers) return new Map<string, { name: string; label: string }>();
    return new Map(
      weekOpenings([...dayCounts.keys()], weekStart).map((answer) => [
        answer.day,
        { name: calendarWeekName(t, answer.week), label: calendarWeekLabel(t, answer.week) },
      ]),
    );
  }, [dayCounts, t, weekNumbers, weekStart]);

  const readOnlyIds = useMemo(
    () => new Set(calendars.filter((c) => c.read_only).map((c) => c.id)),
    [calendars],
  );

  // First writable calendar — the seed target for the per-day "+ new event"
  // affordance (the day-anchored create, mirroring the desktop calendar views).
  const firstWritableCalendarId = useMemo(
    () =>
      calendars.find((c) => !c.read_only && !hidden.has(c.id))?.id ??
      calendars.find((c) => !c.read_only)?.id ??
      null,
    [calendars, hidden],
  );
  const addEventOnDay = useCallback(
    (dayKey: string) => {
      if (firstWritableCalendarId == null) return;
      // → the event quick-add (expands to the full editor via "More details …").
      navigation.navigate('QuickAddEvent', {
        calendarId: firstWritableCalendarId,
        anchor: dayKey,
      });
    },
    [firstWritableCalendarId, navigation],
  );
  // The task twin, so the agenda's day headers offer BOTH creates like the
  // Week/Month headers do — the agenda shows no tasks, but a day someone is
  // looking at is still a day they may want to plan one on.
  const { addTaskOnDay, enabled: taskCreateEnabled } = useNewTaskOnDay(
    navigation,
    anchor,
  );

  const goToday = useCallback(() => setAnchor(localMidnight(new Date())), []);

  const stepMonths = useCallback(
    (delta: number) => setAnchor((a) => localMidnight(addMonths(a, delta))),
    [],
  );

  // VoiceOver MAGIC TAP (two-finger double-tap) creates a new event on the
  // window's anchor day — the same flow as the toolbar's New Event.
  const { addEvent: magicTapCreate } = useNewEventOnDay(navigation, anchor);

  const rangeLabel = useMemo(
    () =>
      `${fmtShortDate(range.start)} – ${fmtShortDate(localMidnight(addDays(anchor, AGENDA_DAYS)))}`,
    [anchor, fmtShortDate, range.start],
  );

  // Announce the period on navigation (the three-finger swipe / prev-next shift
  // the window silently otherwise). Skip the first render — nothing changed yet.
  // Mirrors MonthScreen.
  const pagerOwnsHeading = useCalendarPagerOwnsHeading();
  const firstRender = useRef(true);
  useEffect(() => {
    if (firstRender.current) {
      firstRender.current = false;
      return;
    }
    if (pagerOwnsHeading) return;
    announce(rangeLabel);
  }, [rangeLabel, announce, pagerOwnsHeading]);

  const editEvent = useCallback(
    (ev: CalendarEvent) =>
      // A recurring occurrence pops the "this occurrence vs whole series" prompt
      // first, then opens the editor locked to the choice (shared helper).
      editEventWithScope(
        ev,
        t,
        (params) => navigation.navigate('EventEditor', params),
        // Someone else's meeting opens read-only, with no scope to choose.
        { calendar: calendars.find((c) => c.id === ev.calendar_id) },
      ),
    [navigation, t, calendars],
  );

  // Move / copy to another calendar — pass the full (possibly expanded) row so
  // the modal can offer the occurrence-vs-series scope.
  const moveCopyEvent = useCallback(
    (ev: CalendarEvent) => navigation.navigate('MoveCopy', { kind: 'event', event: ev }),
    [navigation],
  );

  const groupEvent = useCallback(
    (ev: CalendarEvent) => navigation.navigate('EventGroup', { event: ev }),
    [navigation],
  );

  const sendInvitationFor = useCallback(
    (ev: CalendarEvent) => navigation.navigate('SendInvitation', { event: ev, offer: 'menu' }),
    [navigation],
  );

  // What a write out of this list says, once it has landed or failed. The
  // failure's line is a write's: neither the re-read nor a refresh it starts
  // clears it.
  const written = useCallback(
    (message: string) => {
      setWriteError(null);
      announce(message);
    },
    [announce],
  );
  const failed = useCallback(
    (message: string) => {
      setWriteError(message);
      announce(t('mobile.error', { message }));
    },
    [announce, t],
  );
  const after = useAfterWrite({ reload: load, written, failed });

  // What is asked before, and what is said after, comes from the core.
  const removeEvent = useCallback(
    async (ev: CalendarEvent) => {
      const removal = await askAndDeleteEvent(ev, t, i18n.language);
      if (removal == null) return;
      (removal.removed ? after.written : after.failed)(removal.said);
      // One that failed may have landed in part — a series cut short — so the
      // list reads again either way, as the desktop grid does (277).
      after.reload();
    },
    [after, t, i18n],
  );

  const duplicateEvent = useDuplicateEvent(calendars, after);

  const rowLabel = useCallback(
    (entry: AgendaRow): string => {
      const { day, row } = entry;
      const { event: ev, dayOfEvent } = row;
      let label = t('views.agenda.eventLabel', {
        day: fmtFullDate(day),
        title: ev.title,
        time: timeLabel(entry),
        calendar: calendarsById.get(ev.calendar_id)?.name ?? '—',
      });
      if (dayOfEvent) {
        label += t('views.multiDaySuffix', { day: dayOfEvent.day, total: dayOfEvent.of });
      }
      // What this row stands for, if it stands for more than itself. The count
      // comes from the group, so a copy in a switched-off calendar is counted
      // too — that is what makes it match what the user knows they keep.
      if (row.group) {
        label += row.diverged
          ? t('views.eventGroupDivergedSuffix', { count: row.otherMembers })
          : t('views.eventGroupSuffix', {
              count: row.otherMembers,
              calendars: row.calendarIds
                .map((id) => calendarsById.get(id)?.name ?? id)
                .join(', '),
            });
      }
      if (ev.cancelled) {
        label += t('views.eventCancelledSuffix');
      }
      const colour = resolveEventColor(ev, calendarsById, labelsById);
      if (colour.labelName) {
        label += t('mobile.colorLabelSuffix', { name: colour.labelName });
      }
      return label + pendingSuffix(t, ev);
    },
    [calendarsById, fmtFullDate, labelsById, t, timeLabel],
  );

  return (
    <MagicTapView style={styles.screen} onMagicTap={magicTapCreate}>
      {/* Day ⇄ Week ⇄ Month ⇄ Agenda, carrying the anchor so the date survives
          the switch. replace (not push): sibling views swap in place, keeping
          the stack flat. Pressing the active view is suppressed by the switcher. */}
      <CalendarViewSwitcher
        active="agenda"
        onSelect={(v) =>
          navigation.replace(CALENDAR_VIEW_ROUTE[v], { anchor: anchor.toISOString() })
        }
      />

      <View style={styles.navBar}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('toolbar.prev')}
          onPress={() => stepMonths(-1)}
          hitSlop={8}
          style={({ pressed }) => [styles.navButton, pressed && styles.pressed]}
        >
          <Text style={styles.navButtonText} importantForAccessibility="no">‹</Text>
        </Pressable>
        {!pagerOwnsHeading && (
          <Text style={styles.rangeHeading} accessibilityRole="header">
            {rangeLabel}
          </Text>
        )}
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('toolbar.next')}
          onPress={() => stepMonths(1)}
          hitSlop={8}
          style={({ pressed }) => [styles.navButton, pressed && styles.pressed]}
        >
          <Text style={styles.navButtonText} importantForAccessibility="no">›</Text>
        </Pressable>
      </View>

      <View style={styles.actionBar}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('mobile.today')}
          onPress={goToday}
          hitSlop={8}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
        >
          <Text style={styles.ghostButtonText}>{t('mobile.today')}</Text>
        </Pressable>
        {/* A real button that opens the picker on tap (no always-visible date
            chip duplicating the heading). */}
        <JumpToDateButton
          value={anchor}
          onSelect={(date) => {
            setError(null);
            setAnchor(localMidnight(date));
          }}
        />
        <CalendarActions navigation={navigation} anchorDay={anchor} />
      </View>

      {writeError != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {writeError}
        </Text>
      )}
      {error != null && error !== writeError && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {/* Three-finger swipe (VoiceOver) / horizontal flick pages between the
          monthly agenda windows — the pager wraps the loading/empty states too,
          so paging out of an empty window works. Mirrors MonthScreen. */}
      <CalendarPager
        onPrev={() => stepMonths(-1)}
        onNext={() => stepMonths(1)}
        periodLabel={rangeLabel}
      >
      {loading ? (
        // Deferred (see useDeferredLoading): a fast warm load never flashes
        // the text, and the empty-state must not show while the answer is
        // still unknown — the deferred window renders nothing.
        showLoading ? (
          <Text style={styles.muted} accessibilityLabel={t('views.loading')}>
            {t('views.loading')}
          </Text>
        ) : null
      ) : entries.length === 0 ? (
        <Text style={styles.muted}>{t('views.agenda.empty')}</Text>
      ) : (
        <ScrollView
          accessibilityRole="list"
          accessibilityLabel={t('views.agenda.eventList')}
          // flex:1 so the list fills the pager's fixed-size page and keeps its
          // own vertical scrolling (the CalendarDayList precedent).
          style={styles.scroll}
          contentContainerStyle={styles.list}
          keyboardShouldPersistTaps="handled"
        >
          {(() => {
            let prevKey: string | null = null;
            const rows: ReactNode[] = [];
            for (const entry of entries) {
              const key = entry.dayKey;
              if (key !== prevKey) {
                prevKey = key;
                // Day-anchored create lives on the HEADER (SR custom action +
                // sighted long-press) — the old per-day "+ new event" footer
                // buttons were toolbar duplicates under every day (tester
                // feedback; same treatment as Week/Month).
                const headerActions: MenuAction[] = [
                  ...(firstWritableCalendarId != null
                    ? [{ name: 'newEvent', label: t('toolbar.newEvent') }]
                    : []),
                  ...(taskCreateEnabled
                    ? [{ name: 'newTask', label: t('toolbar.newTask') }]
                    : []),
                ];
                const headerTitle = fmtFullDate(entry.day);
                const runHeaderAction = (name: string) => {
                  if (name === 'newEvent') addEventOnDay(key);
                  if (name === 'newTask') addTaskOnDay(key);
                };
                // Hosted in a Pressable (not a bare Text) — the device-proven
                // accessibilityActions pattern; role="header" keeps the
                // headings rotor. Mirrors CalendarDayList.
                rows.push(
                  <Pressable
                    key={`h-${key}`}
                    accessible
                    accessibilityRole="header"
                    accessibilityLabel={t(
                      headerWeeks.has(key) ? 'views.agenda.dayLabelWeek' : 'views.agenda.dayLabel',
                      {
                        day: headerTitle,
                        week: headerWeeks.get(key)?.name,
                        count: dayCounts.get(key) ?? 0,
                      },
                    )}
                    accessibilityActions={headerActions}
                    onAccessibilityAction={(e) => runHeaderAction(e.nativeEvent.actionName)}
                    onLongPress={
                      headerActions.length > 0
                        ? () =>
                            setMenu({
                              title: headerTitle,
                              actions: headerActions,
                              onAction: runHeaderAction,
                            })
                        : undefined
                    }
                  >
                    <Text style={styles.dayHeader} importantForAccessibility="no">
                      {headerTitle}
                      {headerWeeks.has(key) ? ` · ${headerWeeks.get(key)?.label}` : ''}
                    </Text>
                  </Pressable>,
                );
              }
              rows.push(renderRow(entry));
            }
            return rows;
          })()}
        </ScrollView>
      )}
      </CalendarPager>

      {/* The long-press action menu (one instance for the whole screen). */}
      <ActionsMenu
        visible={menu != null}
        title={menu?.title ?? ''}
        actions={menu?.actions ?? []}
        onAction={menu?.onAction ?? (() => undefined)}
        onClose={() => setMenu(null)}
      />
    </MagicTapView>
  );

  function renderRow(entry: AgendaRow) {
    const { dayKey, row } = entry;
    const { event: ev, dayOfEvent } = row;
    const rowKey = `${eventInstanceKey(ev)}@${dayKey}`;
    const hex = resolveEventColor(ev, calendarsById, labelsById).hex;
    // Sighted colour: tint the whole tile (replaces the colour dot) — matches
    // the CalendarDayList event rows; SR users get the label NAME in rowLabel.
    const tint =
      hex != null ? { backgroundColor: `${hex}2E`, borderColor: `${hex}66` } : null;
    // Cancelled event: dim the tile + strike the title (matches desktop); SR users
    // get ", abgesagt" in rowLabel.
    const cancelledTile = ev.cancelled ? styles.cancelledTile : null;
    const titleStyle = ev.cancelled
      ? [styles.eventTitle, styles.cancelledTitle]
      : styles.eventTitle;
    const badge = dayOfEvent
      ? ` ${t('views.multiDayCompact', { day: dayOfEvent.day, total: dayOfEvent.of })}`
      : '';
    // What this row stands for, for the EYE. The label already says it in
    // words, so the mark below is hidden from the reader — without it, folding
    // was audible and invisible, and a group that had drifted apart looked
    // like two unrelated rows.
    const group = groupBadge(row);
    // A read-only calendar's row opens the appointment to be read (Toni,
    // 2026-11-23: a tap did nothing at all), and keeps the join affordance
    // when the event carries a meeting. Everything else about the row stays
    // read-only: no move, no delete; a copy into one of the user's own
    // calendars is offered, as on the desktop.
    const readOnlyJoin = readOnlyIds.has(ev.calendar_id) ? joinAction(ev, t) : null;
    if (readOnlyIds.has(ev.calendar_id)) {
      const readOnlyActions: MenuAction[] = [
        ...(readOnlyJoin ? [readOnlyJoin.action] : []),
        { name: 'activate', label: t('mobile.viewEvent') },
        { name: 'copy', label: t('chipMenu.copyTo') },
        {
          name: 'group',
          // // "Belongs together with…" reads like nothing has been grouped yet. On an
          // event that IS grouped, that hid the fact that this is also where the
          // group is read, added to and taken apart — so the entry says which of
          // the two it does. The groups are already in hand for the folding, so
          // this costs no lookup.
          label: t(row.group ? 'chipMenu.manageGroup' : 'chipMenu.groupWith'),
        },
      ];
      const runReadOnlyAction = (name: string) => {
        if (name === 'group') groupEvent(ev);
        else if (name === 'copy') moveCopyEvent(ev);
        else if (name === 'join' && readOnlyJoin) void openConference(readOnlyJoin.conference, t);
        else editEvent(ev);
      };
      return (
        <View
          key={rowKey}
          accessible
          accessibilityRole="button"
          accessibilityLabel={rowLabel(entry)}
          accessibilityHint={t('mobile.viewEventHint')}
          accessibilityActions={readOnlyActions}
          onAccessibilityAction={(e) => runReadOnlyAction(e.nativeEvent.actionName)}
          style={[styles.row, tint, cancelledTile]}
        >
          <Pressable
            accessible={false}
            onPress={() => editEvent(ev)}
            onLongPress={() =>
              setMenu({
                title: ev.title,
                actions: readOnlyActions,
                onAction: runReadOnlyAction,
              })
            }
            style={styles.rowText}
          >
            <Text style={titleStyle} importantForAccessibility="no">
              <PendingGlyph item={ev} />
              {ev.title}
              {badge}
              {group != null && (
                <Text
                  style={
                    row.diverged ? styles.groupBadgeDiverged : styles.groupBadge
                  }
                  importantForAccessibility="no"
                >
                  {` ${group}`}
                </Text>
              )}
            </Text>
            <Text style={styles.eventTime} importantForAccessibility="no">
              {timeLabel(entry)}
            </Text>
          </Pressable>
        </View>
      );
    }
    // ONE action list feeds the SR custom actions AND the sighted long-press
    // menu; the per-row delete button is gone (delete lives in the editor, the
    // menu and the SR action). Mirrors CalendarDayList.
    // A meeting link, if the event carries one, leads the list: a row with a
    // meeting on it is far more often opened to JOIN than to edit, and this
    // way joining costs one rotor step from the calendar instead of opening
    // the editor. Provider- and language-independent, so an invitation from
    // Outlook or eM Client offers it just the same.
    const join = joinAction(ev, t);
    const actions: MenuAction[] = [
      ...(join ? [join.action] : []),
      { name: 'activate', label: t('dialogs.event.editTitle') },
      { name: 'moveCopy', label: t('mobile.moveCopy') },
      { name: 'duplicate', label: t('mobile.duplicate') },
      // The agenda is the screen where the same appointment showing up four
      // times is most obvious, so leaving the entry point out of it would be
      // leaving it out of the view that needs it most. Named by state — see
      // the read-only list above.
      {
        name: 'group',
        label: t(row.group ? 'chipMenu.manageGroup' : 'chipMenu.groupWith'),
      },
      // A meeting invited by file is sent from here as from the desktop's
      // context menu (E11, stage 5).
      ...(sendsByFile(ev, calendars.find((c) => c.id === ev.calendar_id))
        ? [{ name: 'sendInvitation', label: t('dialogs.sendInvitation.menu') }]
        : []),
      { name: 'delete', label: t('dialogs.event.delete'), destructive: true },
    ];
    const runAction = (name: string) => {
      if (name === 'join' && join) void openConference(join.conference, t);
      else if (name === 'delete') void removeEvent(ev);
      else if (name === 'moveCopy') moveCopyEvent(ev);
      else if (name === 'duplicate') duplicateEvent(ev);
      else if (name === 'group') groupEvent(ev);
      else if (name === 'sendInvitation') sendInvitationFor(ev);
      else editEvent(ev);
    };
    return (
      <View
        key={rowKey}
        accessible
        accessibilityRole="button"
        accessibilityLabel={rowLabel(entry)}
        accessibilityHint={t('mobile.eventHint')}
        accessibilityActions={actions}
        onAccessibilityAction={(e) => runAction(e.nativeEvent.actionName)}
        style={[styles.row, tint]}
      >
        <Pressable
          accessible={false}
          onPress={() => editEvent(ev)}
          onLongPress={() => setMenu({ title: ev.title, actions, onAction: runAction })}
          style={styles.rowText}
        >
          <Text style={titleStyle} importantForAccessibility="no">
            <PendingGlyph item={ev} />
            {ev.title}
            {badge}
            {group != null && (
              <Text
                style={
                  row.diverged ? styles.groupBadgeDiverged : styles.groupBadge
                }
                importantForAccessibility="no"
              >
                {` ${group}`}
              </Text>
            )}
          </Text>
          <Text style={styles.eventTime} importantForAccessibility="no">
            {timeLabel(entry)}
          </Text>
        </Pressable>
      </View>
    );
  }
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    // The mark on a row standing for several copies of one appointment ("3×").
    // Hidden from the reader — the row's label says it in words.
    groupBadge: { fontSize: 13, color: c.textSecondary },
    // Copies that no longer agree about the time. Coloured, because that is a
    // state to act on rather than a fact about the row.
    groupBadgeDiverged: { fontSize: 13, color: c.warning, fontWeight: '600' as const },
    navBar: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingHorizontal: 12,
      paddingTop: 12,
    },
    rangeHeading: {
      flex: 1,
      fontSize: 15,
      fontWeight: '700',
      color: c.textPrimary,
      textAlign: 'center',
    },
    // Hug the chevron instead of a fixed 44×44 box (which left a big empty
    // square around a narrow glyph, independent of font size). The 44pt tap
    // target is preserved by `hitSlop` on the Pressable.
    navButton: {
      paddingVertical: chrome(4),
      paddingHorizontal: chrome(12),
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      alignItems: 'center',
      justifyContent: 'center',
      backgroundColor: c.surfaceAlt,
    },
    navButtonText: { fontSize: 24, color: c.textPrimary, lineHeight: 26 },
    actionBar: { flexDirection: 'row', flexWrap: 'wrap', gap: 10, padding: 12, alignItems: 'center' },
    ghostButton: {
      paddingVertical: chrome(6),
      paddingHorizontal: chrome(12),
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    ghostButtonText: { fontSize: 15, fontWeight: '600', color: c.link },
    scroll: { flex: 1 },
    list: { gap: chrome(8), padding: chrome(12) },
    dayHeader: {
      fontSize: 15,
      fontWeight: '700',
      color: c.textLabel,
      marginTop: 8,
      marginBottom: 2,
    },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: chrome(10),
      padding: chrome(12),
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowText: { flex: 1, gap: 2 },
    eventTitle: { fontSize: 18, fontWeight: '600', color: c.textPrimary },
    // Cancelled event: dim the tile + strike the title (matches desktop).
    cancelledTile: { opacity: 0.6 },
    cancelledTitle: { textDecorationLine: 'line-through' as const },
    eventTime: { fontSize: 14, color: c.textSecondary },
    pressed: { opacity: 0.7 },
    muted: { fontSize: 15, color: c.textSecondary, padding: 16 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger, paddingHorizontal: 16 },
  });
