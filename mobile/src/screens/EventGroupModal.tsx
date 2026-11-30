import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Platform,
  Pressable,
  StyleSheet,
  Text,
} from 'react-native';

import {
  currentSeriesId,
  groupHolding,
  type EventGroup,
  eventGroupMemberKey,
  expandAll,
  followSavedEventId,
  memberFromEvent,
  onSavedEventIdChange,
  readErrorMessage,
  seriesIdOf,
  suggestGroupMate,
  withoutDuplicateMeetings,
  writeErrorMessage,
} from '@aperio/shared';

import {
  getEventById,
  getEvents,
  listCalendars,
  type Calendar,
  type CalendarEvent,
} from '../api/calendar';
import {
  dissolveEventGroup,
  eventGroupsForEvents,
  groupEvents,
  ungroupEvent,
} from '../api/eventGroups';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { useCacheReload } from '../state/cacheObserver';
import { useCalendarVisibility } from '../state/calendarVisibility';
import { editEventWithScope } from '../state/eventEditScope';
import { useThemedStyles, type ThemeColors } from '../theme';

// "These events mean the same appointment" (DESIGN-event-groups.md) — the RN
// twin of the desktop EventGroupDialog.
//
// ONE event at a time, deliberately: the anchor rode in from the row that was
// long-pressed, and the second one is NAMED from the other events of that day,
// which is where a duplicate of an appointment lives by definition. A
// multi-select across calendars would be a pointing gesture with no rotor
// equivalent worth the name.
//
// Nothing here reaches a provider: grouping two events changes neither of
// them, and ungrouping leaves both exactly as they were.

/** The day the anchor event starts, as a local midnight-to-midnight range. */
function dayRangeOf(event: CalendarEvent): { start: string; end: string } {
  const at = new Date(event.start);
  const from = new Date(at.getFullYear(), at.getMonth(), at.getDate(), 0, 0, 0, 0);
  const to = new Date(from);
  to.setDate(to.getDate() + 1);
  return { start: from.toISOString(), end: to.toISOString() };
}

export default function EventGroupModal({
  route,
  navigation,
}: RootStackScreenProps<'EventGroup'>) {
  const { event } = route.params;
  // A save can hand the event back under a new id (Exchange's ChangeKey):
  // the screen follows, so it does not look the old id up and call the
  // event ungrouped. Mirrors the desktop's dialog stack.
  useEffect(
    () =>
      onSavedEventIdChange((change) => {
        const next = followSavedEventId(event, change);
        if (next !== event) navigation.setParams({ event: next });
      }),
    [event, navigation],
  );
  // Read again when the screen is back in front: an editor opened from here
  // may have given a copy a new id, and a row held under the old one opened
  // an editor that could not find it (Toni's manual round, 2026-11-28).
  const [reread, setReread] = useState(0);
  useEffect(() => {
    let first = true;
    return navigation.addListener('focus', () => {
      if (first) {
        first = false;
        return;
      }
      setReread((n) => n + 1);
    });
  }, [navigation]);
  // And when a background refresh lands, as the desktop dialog does: a heal
  // may have moved a member onto the id its event has now.
  const readAgain = useCallback(() => setReread((n) => n + 1), []);
  useCacheReload('calendar', readAgain);
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { hidden: hiddenCalendars } = useCalendarVisibility();
  useCancelHeader(navigation);

  const anchorId = seriesIdOf(event);
  const anchorKey = eventGroupMemberKey(event.calendar_id, anchorId);

  // `undefined` while the lookup is in flight — distinct from `null`, the
  // answer "not grouped". Without the distinction the screen would claim the
  // event is ungrouped for the first frame of every open.
  const [group, setGroup] = useState<EventGroup | null | undefined>(undefined);
  const [rawDayEvents, setRawDayEvents] = useState<CalendarEvent[]>([]);
  /**
   * The day's rows as this screen reads them.
   *
   * `withoutDuplicateMeetings` for the same reason every view runs it: a
   * videoconference account contributes a read-only calendar of its own
   * meetings, and the ones that already have a calendar entry are dropped
   * there. Offering one here would invite the user to group an event with a
   * row that is not shown anywhere.
   *
   * A meeting that is a member of THIS group stays. It is shown — folded into
   * the row it belongs to — and this screen is where its own copy is named and
   * opened (DESIGN-event-groups.md, Stufe 4).
   */
  const dayEvents = useMemo(() => {
    const members = new Set(
      (group?.members ?? []).map((m) =>
        eventGroupMemberKey(m.calendar_id, m.event_id),
      ),
    );
    return withoutDuplicateMeetings(rawDayEvents, (ev) =>
      members.has(eventGroupMemberKey(ev.calendar_id, seriesIdOf(ev))),
    );
  }, [rawDayEvents, group]);
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [picked, setPicked] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  /**
   * Land focus back on the heading after an action removes the control the
   * user is standing on.
   *
   * Taking the last-but-one member out dissolves the group, so "Take this
   * event out" and "Dissolve group" both UNMOUNT the moment they succeed —
   * with VoiceOver's cursor on them. Without a repark the cursor lands
   * wherever the platform decides, which on a screen the user is still in is
   * indistinguishable from having been thrown out of it. The heading is the
   * one node that is always there, and hearing it again says plainly which
   * screen this still is.
   */
  const headingRef = useRef<Text>(null);
  const reparkFocus = useCallback(() => {
    const tag = findNodeHandle(headingRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, []);

  const calendarName = useCallback(
    (id: string) => calendars.find((c) => c.id === id)?.name ?? id,
    [calendars],
  );

  /** The loaded row a member points at, when this day holds it. */
  const liveMember = useCallback(
    (m: { calendar_id: string; event_id: string }) => {
      const key = eventGroupMemberKey(m.calendar_id, m.event_id);
      return dayEvents.find(
        (ev) => eventGroupMemberKey(ev.calendar_id, seriesIdOf(ev)) === key,
      );
    },
    [dayEvents],
  );

  /**
   * What to call a member.
   *
   * The stored `title` is the SIGNATURE — what the event was called when it
   * joined, kept so a member whose provider id changed can be found again. It
   * is explicitly not for display: after a rename it is simply wrong. So the
   * day's loaded events answer first, and the signature is the fallback for a
   * member outside that range, where a stale name still beats no name.
   */
  const memberTitle = useCallback(
    (m: { calendar_id: string; event_id: string; title: string }) => {
      const key = eventGroupMemberKey(m.calendar_id, m.event_id);
      const live = dayEvents.find(
        (ev) => eventGroupMemberKey(ev.calendar_id, seriesIdOf(ev)) === key,
      );
      return live?.title ?? m.title;
    },
    [dayEvents],
  );

  // Every id the anchor had while this screen is open: see `loadGroup`.
  // Mirrors the desktop.
  const heldIds = useRef<string[]>([anchorId]);
  const loadTurn = useRef(0);
  const anchorKeys = useCallback(
    (current: string) =>
      [current, ...[...heldIds.current].reverse()]
        .filter((one, at, all) => all.indexOf(one) === at)
        .map((event_id) => ({ calendar_id: event.calendar_id, event_id })),
    [event.calendar_id],
  );
  // The id the group holds the anchor by NOW, asked at the moment of an
  // action: a heal may have moved the member since the last load (the day
  // read heals), and a snapshot then named an id that no longer exists —
  // "take this event out" did nothing and said it had (review of the A9
  // gaps, 2026-11-28). `null` when no group holds it under any id it had.
  const memberIdNow = useCallback(async () => {
    const keys = anchorKeys(anchorId);
    return groupHolding(await eventGroupsForEvents(keys), keys)?.anchor.event_id ?? null;
  }, [anchorKeys, anchorId]);

  const loadGroup = useCallback(async () => {
    try {
      // Under the id the event has now: a provider may have re-minted it
      // (Exchange's ChangeKey) since this screen opened, and the group member
      // followed. A newer id is reported, so the route follows too. Mirrors
      // the desktop.
      const turn = ++loadTurn.current;
      if (!heldIds.current.includes(anchorId)) heldIds.current.push(anchorId);
      const id = await currentSeriesId(
        { id: anchorId, calendar_id: event.calendar_id },
        (held, calendarId) => getEventById(held, calendarId),
      );
      // Under every id the event had while this screen was open, the newest
      // first: the member follows its event only once the healing has seen
      // the calendar under the new id, and following the new id here (the
      // route does) must not lose the group found under an older one.
      // Mirrors the desktop.
      const keys = anchorKeys(id);
      const held = groupHolding(await eventGroupsForEvents(keys), keys);
      // A later load answers for the anchor as it is now.
      if (turn !== loadTurn.current) return;
      setGroup(held?.group ?? null);
    } catch {
      // A failed lookup reads as "not grouped" rather than as a blank screen:
      // the picker below still works, and grouping is idempotent.
      setGroup(null);
    }
  }, [event.calendar_id, anchorId, anchorKeys]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      await loadGroup();
      try {
        const range = dayRangeOf(event);
        const cals = await listCalendars();
        if (cancelled) return;
        setCalendars(cals);
        // EVERY calendar, switched off ones included — the same reach as the
        // desktop dialog. A calendar is switched off because its rows are
        // noise on the day, and the colleague's calendar, which is exactly the
        // one people keep off, is exactly where the third copy of the meeting
        // sits. Refusing to offer it left the gap this feature exists to close
        // open in the one case that hurts most; candidates from a hidden
        // calendar say so in their label instead.
        const perCalendar = await Promise.all(
          cals.map((c) =>
            getEvents({ calendar_id: c.id, ...range }).catch(() => [] as CalendarEvent[]),
          ),
        );
        // Expanded, like every other calendar surface: the adapters hand back
        // a recurring SERIES as its master row, so an unexpanded list offers
        // series that have no occurrence on this day and hides the ones whose
        // master lies outside it. `expandAll` is the same helper the day list
        // itself uses, so the picker offers exactly what the view showed.
        if (!cancelled) {
          setRawDayEvents(
            expandAll(perCalendar.flat(), {
              start: new Date(range.start),
              end: new Date(range.end),
            }),
          );
        }
      } catch (err) {
        if (!cancelled) setError(readErrorMessage(err, t));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [event, loadGroup, t, reread]);

  /**
   * The events that can be named as "the same appointment".
   *
   * By SERIES, not by occurrence: a recurring event shows up once per day in
   * the range, and offering the same series three times would be three ways to
   * say one thing. Members of the anchor's own group drop out — they already
   * say it.
   */
  const candidates = useMemo(() => {
    const seen = new Set<string>([anchorKey]);
    for (const m of group?.members ?? []) {
      seen.add(eventGroupMemberKey(m.calendar_id, m.event_id));
    }
    const out: CalendarEvent[] = [];
    for (const ev of dayEvents) {
      const key = eventGroupMemberKey(ev.calendar_id, seriesIdOf(ev));
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(ev);
    }
    return out;
  }, [dayEvents, group, anchorKey]);

  /**
   * The candidate that looks like a copy of this event — same name, same
   * start, another calendar (`suggestGroupMate`).
   *
   * Offered, never applied: it arrives preselected with a line saying why, so
   * confirming is one tap and disagreeing is just choosing something else.
   */
  const suggested = useMemo(
    () => suggestGroupMate({ ...event, id: anchorId }, candidates),
    [event, anchorId, candidates],
  );
  // Applied ONCE. A ref rather than reading `picked` in the effect: the point
  // is "did we already offer this", which is not the same question as "is
  // something chosen right now" — a user who deliberately clears the choice
  // must not have the suggestion pushed back at them.
  const suggestionOffered = useRef(false);
  useEffect(() => {
    if (suggestionOffered.current || suggested == null) return;
    suggestionOffered.current = true;
    // Only into an empty choice: the day is read again after a change, so a
    // suggestion can arrive after the user has chosen. Mirrors the desktop.
    const key = eventGroupMemberKey(suggested.calendar_id, seriesIdOf(suggested));
    setPicked((current) => (current === '' ? key : current));
  }, [suggested]);

  const options = useMemo(
    () =>
      candidates.map((ev) => ({
        value: eventGroupMemberKey(ev.calendar_id, seriesIdOf(ev)),
        label: t('dialogs.eventGroup.candidate', {
          title: ev.title,
          // `i18n.language`, not the device locale: Aperio's language is a
          // setting of its own, and a German app that reads out 8:00 AM in an
          // otherwise German sentence is jarring — the rest of the app already
          // formats this way.
          time: ev.all_day
            ? t('dialogs.eventGroup.allDay')
            : new Date(ev.start).toLocaleTimeString(i18n.language, {
                hour: '2-digit',
                minute: '2-digit',
              }),
          calendar: calendarName(ev.calendar_id),
        }) +
          // Said, not hidden: the picker reaches into calendars the day itself
          // does not show, and a candidate the user cannot see anywhere else
          // would otherwise look like an event out of nowhere.
          (hiddenCalendars.has(ev.calendar_id)
            ? t('dialogs.eventGroup.candidateHiddenSuffix')
            : ''),
      })),
    [candidates, calendarName, hiddenCalendars, t, i18n.language],
  );

  const fail = useCallback(
    (err: unknown) => {
      // The one refusal a user can actually meet: both events are already
      // grouped, with different partners. Only they can decide what that
      // should become, so it is said plainly.
      //
      // Recognised by the CODE the native module attaches, not by words in the
      // message — the message is the Rust `Display` text, in English, and a
      // string match on it would silently stop working the day that sentence
      // is reworded (it never matched to begin with).
      const message =
        (err as { code?: string })?.code === 'event_group_conflict'
          ? t('dialogs.eventGroup.conflict')
          : writeErrorMessage(err, t);
      setError(message);
      // The live region below is ANDROID ONLY — `accessibilityLiveRegion` maps
      // to the Android platform attribute and does nothing on iOS. Removing
      // this announce to avoid a double utterance therefore left VoiceOver
      // with no channel at all: the one refusal a user has to act on ("take
      // one of them out first") was set into a Text near the top of the screen
      // and never spoken, while the cursor sat on a button that sounded
      // exactly as it had before the tap. So: announce where nothing else
      // will, stay quiet where the live region already does.
      if (Platform.OS === 'ios') AccessibilityInfo.announceForAccessibility(message);
    },
    [t],
  );

  const addPicked = useCallback(async () => {
    if (busy || picked === '') return;
    const other = candidates.find(
      (ev) => eventGroupMemberKey(ev.calendar_id, seriesIdOf(ev)) === picked,
    );
    if (!other) return;
    setBusy(true);
    setError(null);
    try {
      // Joined under the id its group holds it by: under the new one, the
      // group would be a second one, and the old membership could never heal.
      // Mirrors the desktop.
      const anchorNow = (await memberIdNow()) ?? anchorId;
      const next = await groupEvents([
        memberFromEvent({ ...event, id: anchorNow }),
        memberFromEvent({ ...other, id: seriesIdOf(other) }),
      ]);
      setGroup(next);
      setPicked('');
      AccessibilityInfo.announceForAccessibility(
        t('dialogs.eventGroup.grouped', { title: event.title, other: other.title }),
      );
    } catch (err) {
      fail(err);
    } finally {
      setBusy(false);
    }
  }, [busy, picked, candidates, event, anchorId, memberIdNow, t, fail]);

  const removeSelf = useCallback(async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      // Under the id the group holds it by, which may still be an older one.
      await ungroupEvent(event.calendar_id, (await memberIdNow()) ?? anchorId);
      // `null`, not the group that came back: the call returns what is LEFT of
      // the group, which — with three or more members — still exists without
      // this event in it. Storing that made the dialog go on claiming this
      // event was grouped, and go on offering to dissolve a group it had just
      // left. What this screen states is always about THIS event.
      setGroup(null);
      AccessibilityInfo.announceForAccessibility(
        t('dialogs.eventGroup.ungrouped', { title: event.title }),
      );
      // Both buttons unmount with the membership the user was standing on.
      reparkFocus();
    } catch (err) {
      fail(err);
    } finally {
      setBusy(false);
    }
  }, [busy, event, anchorId, memberIdNow, t, fail, reparkFocus]);

  const dissolve = useCallback(async () => {
    if (busy || !group) return;
    setBusy(true);
    setError(null);
    try {
      await dissolveEventGroup(group.id);
      setGroup(null);
      AccessibilityInfo.announceForAccessibility(t('dialogs.eventGroup.dissolved'));
      reparkFocus();
    } catch (err) {
      fail(err);
    } finally {
      setBusy(false);
    }
  }, [busy, group, t, fail, reparkFocus]);

  const members = group?.members ?? [];
  const addBlocked = busy || picked === '';

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      {/* No heading of its own: the stack header already carries this exact
          title, so a second copy said it twice to a screen reader and printed
          it twice on screen. This status line is the first thing worth
          hearing, so it takes over as the focus-repark target — as a plain
          line, not a header: it is a sentence about state, and heading
          navigation should not stop on it. */}
      <Text ref={headingRef} style={styles.intro} accessibilityRole="text">
        {group === undefined
          ? t('dialogs.eventGroup.loading')
          : members.length > 0
            ? t('dialogs.eventGroup.inGroup', {
                title: event.title,
                count: members.length - 1,
              })
            : t('dialogs.eventGroup.notGrouped', { title: event.title })}
      </Text>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {/* The desktop dialog labels this list (`membersLabel`); this screen did
          not, so the group's members and the candidate options below it ran
          together as one undifferentiated run of buttons, with nothing saying
          which list a button came from. The candidates already have their own
          legend; this gives the members one, and makes both reachable by
          heading navigation. */}
      {members.length > 0 && (
        <Text style={styles.sectionLabel} accessibilityRole="header">
          {t('dialogs.eventGroup.membersLabel')}
        </Text>
      )}

      {members.map((m) => {
        const live = liveMember(m);
        const label = t('dialogs.eventGroup.member', {
          title: memberTitle(m),
          calendar: calendarName(m.calendar_id),
        });
        // Openable: from here you can reach any copy's own editor and come
        // back. Reading the members was possible before; reaching them was
        // not, so "which of the four carries the reminder" meant leaving,
        // finding the row again and starting over.
        //
        // A member with no row in this day is named and NOT offered: its id
        // was re-minted or the copy was deleted elsewhere, and a button that
        // opens nothing is worse than a line that says what it knows.
        return live ? (
          <Pressable
            key={eventGroupMemberKey(m.calendar_id, m.event_id)}
            accessibilityRole="button"
            accessibilityLabel={label}
            accessibilityHint={t('dialogs.eventGroup.memberHint')}
            onPress={() => {
              const calendar = calendars.find((c) => c.id === live.calendar_id) ?? null;
              // A calendar Aperio cannot write to: the series showing this
              // occurrence, as from the calendar (review of the read-only
              // view, 2026-11-29).
              if (calendar?.read_only === true) {
                editEventWithScope(live, t, (params) => navigation.navigate('EventEditor', params), {
                  calendar,
                });
                return;
              }
              navigation.navigate('EventEditor', {
                eventId: seriesIdOf(live),
                calendarId: live.calendar_id,
              });
            }}
            style={({ pressed }) => [styles.memberRow, pressed && styles.memberPressed]}
          >
            <Text style={styles.member}>{label}</Text>
          </Pressable>
        ) : (
          <Text
            key={eventGroupMemberKey(m.calendar_id, m.event_id)}
            style={styles.member}
            accessibilityRole="text"
          >
            {label}
          </Text>
        );
      })}

      {options.length > 0 ? (
        <>
          {suggested != null && (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.eventGroup.suggestHint', { title: suggested.title })}
            </Text>
          )}
          <SelectFieldButton<string>
            label={t('dialogs.eventGroup.pickLabel')}
            value={picked}
            options={options}
            onChange={setPicked}
          />
        </>
      ) : (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.eventGroup.noCandidates')}
        </Text>
      )}

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.eventGroup.add')}
        // `accessibilityState.disabled` rather than skipping the control: a
        // button that vanishes when unusable never tells anyone it exists.
        // The dimmed text says the same thing to everyone else — without it a
        // sighted user just taps a button that does nothing.
        accessibilityState={{ disabled: addBlocked }}
        onPress={() => void addPicked()}
        style={styles.action}
      >
        <Text style={[styles.actionText, addBlocked && styles.disabled]}>
          {t('dialogs.eventGroup.add')}
        </Text>
      </Pressable>

      {members.length > 0 && (
        <>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.eventGroup.removeSelf')}
            accessibilityState={{ disabled: busy }}
            onPress={() => void removeSelf()}
            style={styles.action}
          >
            <Text style={[styles.actionText, busy && styles.disabled]}>
              {t('dialogs.eventGroup.removeSelf')}
            </Text>
          </Pressable>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.eventGroup.dissolve')}
            accessibilityState={{ disabled: busy }}
            onPress={() => void dissolve()}
            style={styles.action}
          >
            <Text style={[styles.actionText, busy ? styles.disabled : styles.destructive]}>
              {t('dialogs.eventGroup.dissolve')}
            </Text>
          </Pressable>
        </>
      )}
    </FormScrollView>
  );
}

function makeStyles(c: ThemeColors) {
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 12 },
    intro: { fontSize: 15, color: c.textPrimary },
    sectionLabel: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    memberRow: {
      minHeight: 44,
      justifyContent: 'center',
      paddingVertical: 6,
    },
    memberPressed: { opacity: 0.7 },
    member: { fontSize: 15, color: c.textSecondary },
    hint: { fontSize: 14, color: c.textSecondary },
    error: { fontSize: 15, color: c.danger },
    action: {
      minHeight: 44,
      justifyContent: 'center',
      paddingHorizontal: 12,
      borderRadius: 8,
      backgroundColor: c.surfaceAlt,
    },
    actionText: { fontSize: 16, color: c.textPrimary },
    destructive: { color: c.danger },
    disabled: { color: c.textSecondary },
  });
}
