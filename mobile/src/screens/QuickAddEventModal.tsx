import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { rankEventSuggestions, writeErrorMessage } from '@aperio/shared';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  StyleSheet,
  Text,
  View,
  type TextInputInstance,
} from 'react-native';

import {
  dateInput,
  defaultNewEventTimes,
  eventWriteErrorMessage,
  eventWriteLeftover,
  findOffer,
  gapMessage,
  offerOptions,
  offerUsable,
  pickedOverOffer,
  selectableEventCalendars,
  timeInput,
} from '@aperio/shared';

import { createEvent, listCalendars, type Calendar } from '../api/calendar';
import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { FormScrollView } from '../components/FormScrollView';
import { QuickDateButton } from '../components/QuickDateButton';
import { TitleField } from '../components/TitleField';
import { TitleSuggestions } from '../components/TitleSuggestions';
import { useTitleSuggestions } from '../state/useTitleSuggestions';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { useCancelHeader } from '../components/useCancelHeader';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { useShowHiddenCalendarTargets } from '../settings/hiddenTargets';
import { useCalendarVisibility } from '../state/calendarVisibility';
import {
  readLastUsedCalendar,
  writeLastUsedCalendar,
} from '../state/lastUsedCalendar';
import { quickAddTimes } from '../state/quickAddZones';
import { withWaiting } from '../state/waitingWords';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';

// One-tap EVENT capture — the RN twin of the desktop QuickAddDialog. Minimal
// form (title + date + time + calendar); the event runs one hour from the
// chosen start. "More details …" hands the in-progress title/day/calendar to
// the full EventEditor. Mobile had no event quick-add before (events always
// went straight to the full editor); this brings event parity with the task
// quick-add and the day-activation create flow.

export default function QuickAddEventModal({
  navigation,
  route,
}: RootStackScreenProps<'QuickAddEvent'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { hidden } = useCalendarVisibility();
  const includeHidden = useShowHiddenCalendarTargets();

  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [title, setTitle] = useState('');
  // Default slot, same policy as the desktop quick-add + the full editor
  // (shared defaultNewEventTimes): a tapped calendar day seeds the start day,
  // and the time is the next :00/:30 slot on today / 09:00 on another day —
  // not the current minute, which put every quick-added event in the past.
  const [initialSlot] = useState(() =>
    defaultNewEventTimes(route.params.anchor, new Date()),
  );
  const [date, setDate] = useState(() => dateInput(initialSlot.start));
  const [time, setTime] = useState(() => timeInput(initialSlot.start));
  const [calId, setCalId] = useState(route.params.calendarId);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  /** What is said in place of the form once something of the event stands that
   *  creating it again would write twice (273). Mirrors the desktop. */
  const { notice, showNotice } = useCloseOnlyNotice();
  const close = useCallback(() => navigation.goBack(), [navigation]);

  /**
   * Earlier appointments with this name.
   *
   * Picking one does NOT fill this form: it opens the full editor already
   * filled from that appointment. A one-line capture screen has nowhere to put
   * a description, a repetition or a reminder, and the point of accepting an
   * offer is that all of it comes along.
   */
  const titleMatches = useTitleSuggestions(title, 'events', true);
  const titleOptions = useMemo(
    () =>
      offerOptions(
        rankEventSuggestions(titleMatches, title, offerUsable(calendars)),
        (e) => e.calendar_id,
        calendars,
        (name) => t('suggestions.hintReadOnly', { name }),
      ),
    [titleMatches, title, calendars, t],
  );
  const acceptSuggestion = useCallback(
    (key: string) => {
      // By calendar AND id: the same id can sit in two calendars, and the
      // offer named one of them.
      const source = findOffer(titleMatches, key, (e) => e.calendar_id);
      if (!source) return;
      // `replace`, not push: the quick-add must not linger behind the editor.
      navigation.replace('EventEditor', {
        eventId: null,
        calendarId: calId,
        anchor: date.trim() || undefined,
        initialTitle: source.title,
        initialTime: time.trim() || undefined,
        prefillFrom: source,
        // A calendar the user moved this picker to, and left on something
        // other than the default it showed, outranks the one the earlier
        // appointment lived on (decision 160). Picking the shown one again
        // is no choice.
        targetPinned: pickedOverOffer(
          calIdTouchedRef.current,
          calId,
          shownDefaultRef.current,
        ),
      });
    },
    [titleMatches, navigation, calId, date, time],
  );

  const titleRef = useRef<TextInputInstance | null>(null);
  // Live mirrors for the mount-only default-calendar resolution below — refs so
  // the effect reads the CURRENT visibility rules without re-running (which
  // would re-adopt the stored calendar over a pick the user already made).
  const hiddenRef = useRef(hidden);
  hiddenRef.current = hidden;
  const includeHiddenRef = useRef(includeHidden);
  includeHiddenRef.current = includeHidden;
  const calIdTouchedRef = useRef(false);
  /** The calendar the picker showed when the user first touched it. */
  const shownDefaultRef = useRef<string | null>(null);

  // Cancel button in the header (first element) so the user can back out fast.
  // Left while it runs, the create would go on unseen, and what it left would
  // never be said.
  useCancelHeader(navigation, 'mobile.cancel', {
    close: notice != null ? close : undefined,
    writing: submitting,
  });

  // Load the calendars for the picker (best-effort; the route already passed a
  // sensible default calId so the form works before this resolves). Once the
  // list is in, prefer the calendar the user last created on — the surfaces
  // seed us with the FIRST writable one, which lands every event in the same
  // calendar for anyone with more than two. Desktop does this in the event
  // form's default chain; here it's the one create entry point, so it lives
  // here. Only while the picker is still untouched (the read is async).
  useEffect(() => {
    void (async () => {
      const [cals, lastUsed] = await Promise.all([
        listCalendars().catch(() => [] as Calendar[]),
        readLastUsedCalendar(),
      ]);
      setCalendars(cals);
      // Only while the picker is still untouched — the read is async, so the
      // user may already have chosen by the time it lands.
      if (calIdTouchedRef.current || lastUsed == null) return;
      const usable = cals.find(
        (c) =>
          c.id === lastUsed &&
          !c.read_only &&
          (includeHiddenRef.current || !hiddenRef.current.has(c.id)),
      );
      if (usable) setCalId(usable.id);
    })();
  }, []);

  // Drive SR focus + the keyboard into the title field on open, so a new event
  // is ready to type immediately (a modal must drive focus or VoiceOver lingers
  // on the trigger row).
  useEffect(() => {
    const tag = findNodeHandle(titleRef.current);
    if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    titleRef.current?.focus();
  }, []);

  // Offer only writable, non-hidden calendars (plus the pre-selected one so it
  // always shows). Mirrors the full editor's calendar picker.
  const calendarOptions = useMemo(
    () =>
      selectableEventCalendars(calendars, {
        selectedIds: new Set(
          calendars.filter((c) => !hidden.has(c.id)).map((c) => c.id),
        ),
        currentId: calId,
        includeHidden,
      }).map((c) => ({ value: c.id, label: c.name })),
    [calendars, hidden, calId, includeHidden],
  );

  const fail = useCallback((message: string) => {
    setError(message);
    AccessibilityInfo.announceForAccessibility(message);
  }, []);

  const onCreate = useCallback(async () => {
    const trimmed = title.trim();
    if (!trimmed) {
      fail(t('dialogs.event.titleRequired'));
      return;
    }
    if (!calId) {
      fail(t('dialogs.event.calendarRequired'));
      return;
    }
    setError(null);
    setSubmitting(true);
    try {
      // The device's zone as the core gives it for this calendar, at both
      // edges, or none (E1, T10), and the typed time read on that zone's
      // clock: a time it skips is refused with the editor's words (H5).
      const times = await quickAddTimes(
        calId,
        calendars,
        listCalendars,
        date,
        time,
      );
      if (times.kind === 'refuse') {
        fail(
          times.typed.kind === 'gap'
            ? gapMessage(times.typed, i18n.language, t)
            : t('mobile.invalidDateTime'),
        );
        return;
      }
      const created = await createEvent({
        calendar_id: calId,
        title: trimmed,
        description: null,
        location: null,
        start: times.start,
        end: times.end,
        all_day: false,
        recurrence: null,
        ...times.zones,
        color_label: null,
        reminders: [],
        sound: null,
        attendees: [],
        send_invitations: false,
        // No reminder field here, so the calendar's default-reminder mode
        // decides whether the new appointment carries the defaults.
        use_calendar_defaults: true,
        may_wait: true,
      });
      // Remember the calendar for the next new-event open (see the editor).
      void writeLastUsedCalendar(calId);
      const said = t('dialogs.event.created', { title: trimmed });
      AccessibilityInfo.announceForAccessibility(
        await withWaiting(said, [created], t),
      );
      navigation.goBack();
    } catch (err) {
      if (eventWriteLeftover(err)) {
        showNotice(eventWriteErrorMessage(err, t));
        return;
      }
      fail(writeErrorMessage(err, t));
    } finally {
      setSubmitting(false);
    }
  }, [calId, calendars, date, fail, i18n, navigation, showNotice, t, time, title]);

  // Stable, so the memoised title field is not re-rendered by everything that
  // happens around it — the suggestion list arriving, above all (see
  // `TitleField`).
  const submitFromKeyboard = useCallback(() => {
    void onCreate();
  }, [onCreate]);

  // Hand off to the full editor, carrying the title/day/TIME/calendar. Replace
  // (not push) so the quick-add doesn't linger behind the editor. The picked
  // time rides along so the editor keeps it instead of re-deriving its own
  // default slot (the desktop QuickAddDialog does the same via defaultTime).
  const openFullEditor = useCallback(() => {
    navigation.replace('EventEditor', {
      eventId: null,
      calendarId: calId,
      anchor: date.trim() || undefined,
      initialTitle: title.trim() || undefined,
      initialTime: time.trim() || undefined,
    });
  }, [calId, date, navigation, time, title]);

  if (notice != null) {
    return (
      <CloseOnlyNotice
        title={t('dialogs.quickAdd.title')}
        sentence={notice}
        onClose={close}
      />
    );
  }

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      {error != null && (
        <Text
          style={styles.error}
          accessibilityRole="text"
          accessibilityLiveRegion="assertive"
        >
          {error}
        </Text>
      )}

      <View style={styles.field}>
        <Text style={styles.legend} aria-hidden>{t('dialogs.event.fields.title')}</Text>
        <TitleField
          ref={titleRef}
          style={styles.input}
          value={title}
          onChangeText={setTitle}
          placeholder={t('dialogs.event.fields.title')}
          accessibilityLabel={t('dialogs.event.fields.title')}
          returnKeyType="done"
          onSubmitEditing={submitFromKeyboard}
        />
        <TitleSuggestions
          options={titleOptions}
          onAccept={acceptSuggestion}
          editable={!submitting}
        />
      </View>

      {/* Date/time as accessible field buttons (value in the label, picker in
          a dialog) — the inline compact picker never joined the VoiceOver
          swipe order; the visible label is SR-hidden (folded into the button). */}
      <View style={styles.field}>
        <Text
          style={styles.legend}
          accessibilityElementsHidden
          importantForAccessibility="no"
        >
          {t('dialogs.event.fields.startDate')}
        </Text>
        <DateTimeFieldButton
          label={t('dialogs.event.fields.startDate')}
          mode="date"
          value={date}
          onChange={setDate}
        />
        <QuickDateButton onPick={setDate} />
      </View>

      <View style={styles.field}>
        <Text
          style={styles.legend}
          accessibilityElementsHidden
          importantForAccessibility="no"
        >
          {t('dialogs.event.fields.startTime')}
        </Text>
        <DateTimeFieldButton
          label={t('dialogs.event.fields.startTime')}
          mode="time"
          value={time}
          onChange={setTime}
        />
      </View>

      {calendarOptions.length > 0 ? (
        <SelectFieldButton<string>
          label={t('dialogs.event.fields.calendar')}
          value={calId}
          options={calendarOptions}
          onChange={(next) => {
            // Their pick wins over a late-landing last-used adoption.
            if (!calIdTouchedRef.current) shownDefaultRef.current = calId;
            calIdTouchedRef.current = true;
            setCalId(next);
          }}
        />
      ) : (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.event.pickCalendar')}
        </Text>
      )}

      <View style={styles.buttons}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.create')}
          accessibilityState={{ disabled: submitting }}
          disabled={submitting}
          onPress={() => void onCreate()}
          style={({ pressed }) => [
            styles.button,
            pressed && styles.buttonPressed,
            submitting && styles.buttonDisabled,
          ]}
        >
          <Text style={styles.buttonText}>{t('dialogs.create')}</Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.quickAdd.moreDetails')}
          accessibilityState={{ disabled: submitting }}
          disabled={submitting}
          onPress={openFullEditor}
          style={({ pressed }) => [
            styles.ghostButton,
            pressed && styles.ghostPressed,
          ]}
        >
          <Text style={styles.ghostButtonText}>
            {t('dialogs.quickAdd.moreDetails')}
          </Text>
        </Pressable>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.cancel')}
          accessibilityState={{ disabled: submitting }}
          disabled={submitting}
          onPress={() => navigation.goBack()}
          style={({ pressed }) => [
            styles.ghostButton,
            pressed && styles.ghostPressed,
          ]}
        >
          <Text style={styles.ghostButtonText}>{t('dialogs.cancel')}</Text>
        </Pressable>
      </View>
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 20, gap: 18 },
    field: { gap: 6 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    buttons: { flexDirection: 'row', flexWrap: 'wrap', gap: 10, marginTop: 8 },
    button: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonDisabled: { opacity: 0.5 },
    buttonText: { fontSize: 17, fontWeight: '700', color: c.textOnAccent },
    ghostButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostPressed: { backgroundColor: c.surfacePressed },
    ghostButtonText: { fontSize: 17, fontWeight: '600', color: c.link },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
