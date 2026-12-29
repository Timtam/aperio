import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from 'react-native';

import {
  type Became,
  type ColorLabel,
  containerOffers,
  type DefaultReminder,
  defaultsQuestion,
  isBirthdayCalendarId,
  readErrorMessage,
} from '@aperio/shared';

import { ADAPTER_KIND_DEVICE_CALENDAR, listAccounts, type Account } from '../api/accounts';
import { Calendar, listCalendars } from '../api/calendar';
import { listColorLabels } from '../api/colorLabels';
import { CalendarReplyToField } from '../components/CalendarReplyToField';
import { ColorLabelSelect } from '../components/ColorLabelSelect';
import { FormScrollView } from '../components/FormScrollView';
import { RemindersEditor } from '../components/RemindersEditor';
import { afterModalClosed, askNative } from '../components/askNative';
import { SoundSelect } from '../components/SoundSelect';
import type { RootStackScreenProps } from '../navigation/types';
import { SelectFieldButton } from '../components/SelectFieldButton';
import {
  useCalendarSettings,
  useSetForCalendar,
  useSignatures,
  useSound,
} from '../state/useCalendarSettings';
import { useActing } from '../state/useContainerActions';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';

// Manage a single calendar: its name, its colour, what appointments in it start with, and
// deleting it. The core says what this calendar offers of it (`containerOffers`), asks,
// writes, and says what became of it. Mirrors ListEditorModal.

export default function CalendarEditorModal({
  route,
  navigation,
}: RootStackScreenProps<'CalendarEditor'>) {
  const { calendarId } = route.params;
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);

  const [calendar, setCalendar] = useState<Calendar | null>(null);
  const [colorLabels, setColorLabels] = useState<ColorLabel[]>([]);
  // What is typed for its name; none while the field shows the one it has.
  const [typedName, setTypedName] = useState<string | null>(null);
  const [accountKind, setAccountKind] = useState<Account['adapter_kind'] | null>(null);
  const [loading, setLoading] = useState(true);
  const { actions, busy, error, act, ask } = useActing();
  const [unread, setUnread] = useState<string | null>(null);
  // This calendar's default reminder sound (§14.4 container level), host-local +
  // inheritable. Offered for every calendar (local + external) since the sound
  // pref applies to any container's reminders.
  const sound = useSound({ of: 'calendar', id: calendarId });
  // Per-calendar default reminders (§ iOS "Default Alert Times" parity): applied
  // at notification time to events in this calendar that carry no own reminder.
  // The Host's reminder computation already reads this pref, so it genuinely
  // fires. Offered for every calendar (the iCloud display-fill is its use case).
  const { value: settings } = useCalendarSettings(calendarId);
  const setForCalendar = useSetForCalendar();
  const { signatures } = useSignatures();
  // One that was deleted counts as none.
  const boundId = signatures.find((sig) => sig.id === settings?.signature)?.id ?? '';

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );

  const reload = useCallback(async () => {
    const [cals, labels, accounts] = await Promise.all([
      listCalendars(),
      listColorLabels().catch(() => [] as ColorLabel[]),
      listAccounts().catch(() => [] as Account[]),
    ]);
    setColorLabels(labels);
    const cal = cals.find((c) => c.id === calendarId) ?? null;
    setCalendar(cal);
    // The owning account's kind decides whether a new appointment here can
    // carry reminders at all (the device calendar never writes them).
    setAccountKind(accounts.find((a) => a.id === cal?.account_id)?.adapter_kind ?? null);
  }, [calendarId]);

  useEffect(() => {
    void (async () => {
      try {
        await reload();
      } catch (err) {
        showSaid(setUnread, readErrorMessage(err, t));
      } finally {
        setLoading(false);
      }
    })();
  }, [reload, t]);

  const isOwn = calendar?.account_id === 'local';
  const offers = calendar ? containerOffers('calendars', calendar) : [];
  // The defaults save as they change: a change that makes an attached default
  // one the calendar does not keep asks first, in a native alert once the
  // picker that made it has closed (Toni, 2026-11-30). Mirrors the desktop.
  const changeDefaults = useCallback(
    (next: DefaultReminder[]) => {
      const save = () => setForCalendar(calendarId, { set: 'default_reminders', to: next });
      const keptAnyway =
        calendar?.read_only === true && accountKind !== ADAPTER_KIND_DEVICE_CALENDAR;
      const question = defaultsQuestion(
        {
          calendar: calendar?.name ?? '',
          prev: settings?.default_reminders ?? [],
          next,
          kept: {
            afterStart: (calendar?.reminder_capabilities?.after_start ?? false) || keptAnyway,
            beforeEnd: (calendar?.reminder_capabilities?.before_end ?? false) || keptAnyway,
            oneBeforeStart: calendar?.reminder_capabilities?.one_before_start ?? false,
          },
        },
        t,
      );
      if (question === null) {
        save();
        return;
      }
      afterModalClosed(() => {
        void askNative(question, t('dialogs.confirm.cancel')).then((yes) => {
          if (yes) save();
        });
      });
    },
    [accountKind, calendar, calendarId, setForCalendar, settings, t],
  );
  // Synthetic birthday calendars have no backing row: rename/colour/delete
  // don't apply, so the editor reduces to just their default reminders (+ the
  // container sound). Those DO fire — the Host's reminder scan reads this
  // calendar's `defaultReminders` and, being all-day, anchors them to the
  // day-carryover time (e.g. "one week before" → 7 days earlier at day-start).
  const isBirthday = isBirthdayCalendarId(calendarId);
  // Whether a default reminder here can be ATTACHED to new appointments, and
  // therefore whether the per-row "Applies" choice is offered: not a read-only
  // calendar (an iCal subscription), not a synthesized birthday calendar, and
  // not the device calendar, whose alarms are the OS's and are never written.
  const placementOffered =
    !isBirthday &&
    calendar != null &&
    !calendar.read_only &&
    accountKind !== ADAPTER_KIND_DEVICE_CALENDAR;

  const at = { kind: 'calendars' as const, id: calendarId, name: calendar?.name ?? '' };
  /** Shows the calendar as it is now and says what became of it. Answers whether it
   *  stands. */
  const finish = async (acting: Promise<Became | null>) => {
    const told = await acting;
    if (told === null) return false;
    // It stands, whatever becomes of the look at it.
    await reload().catch(() => {});
    if (told.said !== '') announce(told.said);
    return true;
  };
  const renameCalendar = async () => {
    if (typedName === null) return;
    if (await finish(act(() => actions.rename(at, typedName)))) setTypedName(null);
  };
  const setColour = (label: string) => finish(act(() => actions.colour(at, label || null)));
  const removeCalendar = async () => {
    const told = await ask((asker) => actions.remove(at, asker));
    if (told === null) return;
    announce(told.said);
    navigation.goBack();
  };

  if (loading) {
    return (
      <View style={styles.screen}>
        <Text style={styles.muted} accessibilityLabel={t('views.loading')}>
          {t('views.loading')}
        </Text>
      </View>
    );
  }

  if (calendar == null) {
    // Deleted from another device while the modal was open.
    return (
      <View style={styles.screen}>
        <Text style={styles.muted} accessibilityRole="text">
          {t('mobile.noCalendars')}
        </Text>
      </View>
    );
  }

  return (
    <FormScrollView style={styles.screen} contentContainerStyle={styles.content}>
      <Text style={styles.title} accessibilityRole="header">
        {calendar.name}
      </Text>

      {(error ?? unread) != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error ?? unread}
        </Text>
      )}

      {/* A birthday calendar is synthesised + read-only: skip rename/colour
          (they'd no-op) and lead with a short hint that this screen just holds
          its default reminders. */}
      {isBirthday && (
        <Text style={styles.hint} accessibilityRole="text">
          {t('mobile.birthdayCalendarRemindersHint')}
        </Text>
      )}

      {/* The name of an account's calendar goes to its provider, or stands on this device
          only; an empty one gives it back the one it has there. */}
      {offers.includes('rename') && (
        <>
          <Text style={styles.heading} accessibilityRole="header">
            {t('mobile.renameCalendarLabel')}
          </Text>
          <View style={styles.addRow}>
            <TextInput
              style={styles.input}
              value={typedName ?? calendar.name}
              onChangeText={setTypedName}
              accessibilityLabel={t('mobile.renameCalendarLabel')}
              accessibilityHint={isOwn ? undefined : t('mobile.emptyNameHint')}
              editable={!busy}
              returnKeyType="done"
              onSubmitEditing={() => void renameCalendar()}
            />
            <Pressable
              accessibilityRole="button"
              accessibilityState={{ disabled: busy }}
              accessibilityLabel={t('mobile.rename')}
              disabled={busy}
              onPress={() => void renameCalendar()}
              style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
            >
              <Text style={styles.addButtonText}>{t('mobile.rename')}</Text>
            </Pressable>
          </View>
          {!isOwn && (
            <Text style={styles.hint} importantForAccessibility="no" accessibilityElementsHidden>
              {t('mobile.emptyNameHint')}
            </Text>
          )}
        </>
      )}
      {offers.includes('colour') && (
        <ColorLabelSelect
          value={calendar.color_label ?? ''}
          labels={colorLabels}
          onChange={(id) => void setColour(id)}
          disabled={busy}
        />
      )}

      {/* Default reminder sound (§14.4 container level) — System / Silent / use
          the global default. Host-local + inheritable. */}
      {!sound.loading && (
        <SoundSelect
          label={t('reminders.sound.label')}
          value={sound.value}
          allowInherit
          onChange={sound.save}
          disabled={busy}
        />
      )}

      {/* Per-calendar default reminders — applied to events without their own
          reminder (the iCloud "Default Alert Times" case). */}
      {/* The signature new appointments in this calendar carry. A binding is a
          default, not a restriction: every signature stays pickable in the
          editors regardless of which calendar the appointment is on. */}
      {signatures.length > 0 && (
        <SelectFieldButton<string>
          label={t('dialogs.signature.calendarLabel')}
          labelAsHeading
          value={boundId}
          options={[
            { value: '', label: t('dialogs.settings.signatures.bindingNone') },
            ...signatures.map((sig) => ({ value: sig.id, label: sig.name })),
          ]}
          onChange={(id) => setForCalendar(calendarId, { set: 'signature', to: id || null })}
        />
      )}

      {/* Where the answers to invitations sent as a file go (E9), where the
          calendar offers that way. Mirrors the desktop. */}
      {calendar?.invites_by_file === true && !calendar.read_only && (
        <CalendarReplyToField calendarId={calendarId} />
      )}

      {settings != null && (
        <View style={styles.field}>
          <Text style={styles.hint} accessibilityRole="text">
            {t('dialogs.settings.calendars.hint')}
          </Text>
          {/* Each entry also says where it lives (only in Aperio, or
              attached to new events) — only where a new appointment can
              carry reminders at all: not a read-only calendar (an iCal
              subscription), not a synthesized birthday calendar, not the
              device calendar (its alarms are the OS's, never written). */}
          <RemindersEditor
            mode="event"
            // A birthday calendar holds nothing but all-day events: its rows
            // are a day and a clock time.
            allDay={isBirthday}
            // A read-only calendar has no placement choice: every default stays
            // in Aperio and rings there. Not a device calendar: the planner
            // rings nothing of it.
            afterStartKept={
              (calendar?.reminder_capabilities?.after_start ?? false) ||
              (calendar?.read_only === true && accountKind !== ADAPTER_KIND_DEVICE_CALENDAR)
            }
            beforeEndKept={
              (calendar?.reminder_capabilities?.before_end ?? false) ||
              (calendar?.read_only === true && accountKind !== ADAPTER_KIND_DEVICE_CALENDAR)
            }
            value={settings.default_reminders}
            onChange={changeDefaults}
            placement={placementOffered}
            // "On next app start" is host-local by construction and could
            // never ring as a calendar default — see the editor's prop.
            allowAppStart={false}
          />
          {/* What the per-row choice means — only where the control exists,
              so it never describes something the screen reader can't find. */}
          {placementOffered && (
            <Text style={styles.hint} accessibilityRole="text">
              {t('dialogs.settings.calendars.hintPlacement')}
            </Text>
          )}
        </View>
      )}

      {offers.includes('delete') && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: busy }}
          accessibilityLabel={t('sidebar.deleteCalendar', { name: calendar.name })}
          disabled={busy}
          onPress={() => void removeCalendar()}
          style={({ pressed }) => [styles.deleteButton, pressed && styles.pressed]}
        >
          <Text style={styles.deleteButtonText}>
            {t('sidebar.deleteCalendar', { name: calendar.name })}
          </Text>
        </Pressable>
      )}
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 16 },
    title: { fontSize: 22, fontWeight: '700', color: c.textPrimary },
    heading: { fontSize: 17, fontWeight: '700', color: c.textLabel },
    field: { gap: 6 },
    hint: { fontSize: 13, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    muted: { fontSize: 15, color: c.textSecondary, padding: 16 },
    addRow: { flexDirection: 'row', gap: 10, alignItems: 'center' },
    input: {
      flex: 1,
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    addButton: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      backgroundColor: c.accent,
    },
    addButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    pressed: { opacity: 0.7 },
    deleteButton: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
      alignItems: 'center',
    },
    deleteButtonText: { fontSize: 16, fontWeight: '700', color: c.danger },
  });
