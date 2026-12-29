import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  StyleSheet,
  Text,
  type TextInstance,
} from 'react-native';

import {
  followSavedEventId,
  type Grouping,
  groupingKey,
  groupWith,
  leaveGroup,
  onSavedEventIdChange,
  readErrorMessage,
  readGrouping,
  say,
  seriesIdOf,
  shownOf,
  writeErrorMessage,
} from '@aperio/shared';

import { listCalendars, type CalendarEvent } from '../api/calendar';
import { dissolveEventGroup } from '../api/eventGroups';
import { FormScrollView } from '../components/FormScrollView';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { useCacheReload } from '../state/cacheObserver';
import { useCalendarVisibility } from '../state/calendarVisibility';
import { editEventWithScope } from '../state/eventEditScope';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';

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

  /** `null` until the host has answered: the screen says nothing about the event
   *  before. */
  const [grouping, setGrouping] = useState<Grouping | null>(null);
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
  const headingRef = useRef<TextInstance>(null);
  const reparkFocus = useCallback(() => {
    const tag = findNodeHandle(headingRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
  }, []);

  // Offered once, and only into an empty choice: whoever cleared it, or chose
  // something else, must not have the suggestion pushed back.
  const suggestionOffered = useRef(false);
  const loadTurn = useRef(0);
  const load = useCallback(async () => {
    const turn = ++loadTurn.current;
    try {
      const read = await readGrouping(event, [...hiddenCalendars], i18n.language);
      // A later load answers for the event as it is now.
      if (turn !== loadTurn.current) return;
      setGrouping(read);
      if (read.suggested === null || suggestionOffered.current) return;
      suggestionOffered.current = true;
      const copy = groupingKey(read.candidates[read.suggested]);
      setPicked((current) => (current === '' ? copy : current));
    } catch (err) {
      if (turn === loadTurn.current) showSaid(setError, readErrorMessage(err, t));
    }
  }, [event, hiddenCalendars, i18n.language, t]);
  useEffect(() => {
    void load();
  }, [load, reread]);

  /** Do `write`, read the group again and say what came of it. */
  const change = async (write: () => Promise<string | null>, parks: boolean) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const said = await write();
      if (said === null) return;
      await load();
      AccessibilityInfo.announceForAccessibility(said);
      if (parks) reparkFocus();
    } catch (err) {
      showSaid(setError, writeErrorMessage(err, t));
    } finally {
      setBusy(false);
    }
  };

  const addPicked = () =>
    change(async () => {
      const row = candidates.find((one) => groupingKey(one) === picked);
      const other = row && shownOf(row);
      if (!other) return null;
      const step = await groupWith(event, other);
      // Said on iOS too: the cursor sits on a button that sounds exactly as it
      // had before the tap.
      if (step.step === 'refused') showSaid(setError, say(step.why, t));
      if (step.step !== 'done') return null;
      setPicked('');
      return say(step.said, t);
    }, false);

  // Both buttons unmount with the membership the user was standing on.
  const removeSelf = () => change(async () => say((await leaveGroup(event)).said, t), true);

  const dissolve = () =>
    change(async () => {
      if (!grouping?.group_id) return null;
      await dissolveEventGroup(grouping.group_id);
      return t('dialogs.eventGroup.dissolved');
    }, true);

  const open = async (live: CalendarEvent) => {
    let calendar = null;
    try {
      calendar = (await listCalendars()).find((c) => c.id === live.calendar_id) ?? null;
    } catch (err) {
      showSaid(setError, readErrorMessage(err, t));
      return;
    }
    // A calendar Aperio cannot write to: the series showing this occurrence,
    // as from the calendar (review of the read-only view, 2026-11-29).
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
  };

  const members = grouping?.members ?? [];
  const candidates = grouping?.candidates ?? [];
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
        {grouping ? say(grouping.said, t) : t('dialogs.eventGroup.loading')}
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

      {members.map((row) => {
        const live = shownOf(row);
        const label = say(row.said, t);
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
            key={groupingKey(row)}
            accessibilityRole="button"
            accessibilityLabel={label}
            accessibilityHint={t('dialogs.eventGroup.memberHint')}
            onPress={() => void open(live)}
            style={({ pressed }) => [styles.memberRow, pressed && styles.memberPressed]}
          >
            <Text style={styles.member}>{label}</Text>
          </Pressable>
        ) : (
          <Text
            key={groupingKey(row)}
            style={styles.member}
            accessibilityRole="text"
          >
            {label}
          </Text>
        );
      })}

      {grouping && (candidates.length === 0 || grouping.suggested !== null) && (
        <Text style={styles.hint} accessibilityRole="text">
          {say(grouping.hint, t)}
        </Text>
      )}
      {candidates.length > 0 && (
        <SelectFieldButton<string>
          label={t('dialogs.eventGroup.pickLabel')}
          value={picked}
          options={candidates.map((row) => ({
            value: groupingKey(row),
            label: say(row.said, t, i18n.language),
          }))}
          onChange={setPicked}
        />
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
