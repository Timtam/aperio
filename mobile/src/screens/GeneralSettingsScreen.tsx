import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  clockText,
  DAY_WINDOW_ENDS,
  DAY_WINDOW_STARTS,
  settingChoices,
  type DayViewMode,
  type LanguageChoice,
  type Settings,
} from '@aperio/shared';
import {
  AccessibilityInfo,
  AppState,
  Linking,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';

import { RadioGroup } from '../components/RadioGroup';
import { SelectFieldButton } from '../components/SelectFieldButton';
import { SoundSelect } from '../components/SoundSelect';
import { SwitchRow } from '../components/SwitchRow';
import { useAppBadgePref } from '../state/appBadge';
import { useAppLockPref, whenAppLockReleased, whileOsSheetOpen } from '../state/appLock';
import CalFfi from '../../modules/cal-ffi';
import { ensurePermission, rescheduleReminders } from '../reminders/scheduler';
import { useLiveActivitiesPref } from '../state/liveActivitiesPref';
import {
  useNotificationPermission,
  type NotificationPermission,
} from '../state/notificationPermission';
import { useBackgroundSyncPref } from '../state/backgroundSync';
import { useHapticsPref } from '../state/haptics';
import { useSayWhatWasBrought, useSetSetting, useSettings } from '../state/useSettings';
import { useSoundPref } from '../state/useSoundPref';
import { useThemedStyles, type ThemeColors } from '../theme';
import { useThemeModePref, type ThemeModeChoice } from '../theme/themeMode';

/** How long a sentence waits after an unlock, so the closing prompt and
 *  cover do not cut it off (the same pause as `AccountsScreen`'s). */
const AFTER_UNLOCK_SPEECH_MS = 400;

/** What the notification-permission row says in each state. */
const PERMISSION_STATUS_KEY = {
  granted: 'mobile.notificationPermission.statusGranted',
  askable: 'mobile.notificationPermission.statusAskable',
  blocked: 'mobile.notificationPermission.statusBlocked',
} as const satisfies Record<NotificationPermission, string>;

// General settings — the mobile twin of the desktop Settings "General" tab,
// pushed from the Settings hub so the hub stays a clean list of destinations
// rather than mixing inline controls with links. Language override, week start,
// and the global default reminder sound; each section title is an accessibility
// heading (so screen-reader heading navigation reaches them). The desktop's
// system-tray section is Tauri-only and intentionally absent on mobile.

/** The day window's choices, every half hour, as the desktop offers them. */
const DAY_WINDOW_START_OPTIONS = DAY_WINDOW_STARTS.map((min) => ({
  value: min,
  label: clockText(min),
}));
const DAY_WINDOW_END_OPTIONS = DAY_WINDOW_ENDS.map((min) => ({
  value: min,
  label: clockText(min),
}));

export default function GeneralSettingsScreen() {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const settings = useSettings();
  const set = useSetSetting();
  useSayWhatWasBrought();
  const choices = settingChoices(settings);
  // The global default reminder sound (§14.4 root). System/Silent only on mobile
  // — Custom needs an asset store the host lacks; a custom value synced from
  // desktop still round-trips and is shown read-only by SoundSelect.
  const globalSound = useSoundPref('sound.global');
  // Device-local light/dark/system theme mode (default: follow the OS).
  const [themeMode, setThemeMode] = useThemeModePref();
  // Whether the phone lets Aperio show its reminders (the twin of the
  // desktop's Windows-notifications section). Askable: one tap asks the OS,
  // and a yes schedules the reminders at once. Otherwise only the system
  // settings can change it; the row is read again on the way back.
  const { permission, refresh: refreshPermission } = useNotificationPermission();
  const [permissionBusy, setPermissionBusy] = useState(false);
  // A result is said after the OS is done with the user, and never under the
  // unlock prompt a slow answer can bring back.
  const sayAfterUnlock = useCallback(async (sentence: string) => {
    if (await whenAppLockReleased()) {
      await new Promise((resolve) => setTimeout(resolve, AFTER_UNLOCK_SPEECH_MS));
    }
    AccessibilityInfo.announceForAccessibility(sentence);
  }, []);
  // A trip to the system settings: on the way back the line says where things
  // stand, whichever way the user changed them (the button reads the same
  // either way, so nothing else would say it).
  const settingsTrip = useRef(false);
  useEffect(() => {
    const sub = AppState.addEventListener('change', (state) => {
      if (state !== 'active' || !settingsTrip.current) return;
      settingsTrip.current = false;
      void refreshPermission().then((next) =>
        sayAfterUnlock(
          t(
            next == null
              ? 'mobile.notificationPermission.statusUnknown'
              : PERMISSION_STATUS_KEY[next],
          ),
        ),
      );
    });
    return () => sub.remove();
  }, [refreshPermission, sayAfterUnlock, t]);
  const onPermissionAction = useCallback(() => {
    if (permissionBusy) return;
    if (permission !== 'askable') {
      settingsTrip.current = true;
      void Linking.openSettings().catch(() => {
        settingsTrip.current = false;
      });
      return;
    }
    setPermissionBusy(true);
    void (async () => {
      try {
        // Through the OS-sheet gate, like the other permission prompts: the
        // sheet flips the app inactive, and the lock must not cover it.
        const granted = await whileOsSheetOpen(() => ensurePermission()).catch(() => false);
        await refreshPermission();
        if (granted) void rescheduleReminders();
        await sayAfterUnlock(
          t(
            granted
              ? 'mobile.notificationPermission.allowedDone'
              : 'mobile.notificationPermission.stillNotAllowed',
          ),
        );
      } finally {
        setPermissionBusy(false);
      }
    })();
  }, [permission, permissionBusy, refreshPermission, sayAfterUnlock, t]);
  const permissionActionLabel = t(
    permission === 'askable'
      ? 'mobile.notificationPermission.allow'
      : 'mobile.notificationPermission.openSettings',
  );
  // Device-local haptic feedback for the external-sync start/end cues (default on).
  const [haptics, setHaptics] = useHapticsPref();
  // Device-local app-icon badge (today's open tasks + upcoming events; default on).
  const [appBadge, setAppBadge] = useAppBadgePref();
  // Live Activities for appointments (default on), offered only where there
  // are any: an iPhone on iOS 17 or later — an iPad has none, and a switch
  // there would send the user looking for a setting that does not exist.
  // Whether iOS's own switch for Aperio allows them is read again on every
  // return, and said after a trip through the button below, as the
  // notification line is.
  const [liveActivities, setLiveActivities] = useLiveActivitiesPref();
  const [liveSupport, setLiveSupport] = useState<{ available: boolean; enabled: boolean } | null>(
    null,
  );
  const liveSettingsTrip = useRef(false);
  useEffect(() => {
    if (Platform.OS !== 'ios') return;
    const read = () =>
      CalFfi.liveActivitySupportJson()
        .then((json) => {
          const support = JSON.parse(json) as { available: boolean; enabled: boolean };
          setLiveSupport(support);
          return support;
        })
        .catch(() => {
          setLiveSupport(null);
          return null;
        });
    void read();
    const sub = AppState.addEventListener('change', (state) => {
      if (state !== 'active') return;
      void read().then((support) => {
        if (!liveSettingsTrip.current || support == null) return;
        liveSettingsTrip.current = false;
        void sayAfterUnlock(
          t(
            support.enabled
              ? 'dialogs.settings.general.liveActivitiesSystemOn'
              : 'dialogs.settings.general.liveActivitiesSystemOff',
          ),
        );
      });
    });
    return () => sub.remove();
  }, [sayAfterUnlock, t]);
  // Android: the ongoing notification exists everywhere; from Android 16 it
  // can be promoted to a Live Update, which the user may forbid per app.
  const [promotion, setPromotion] = useState<{ supported: boolean; allowed: boolean } | null>(
    null,
  );
  const promotionTrip = useRef(false);
  useEffect(() => {
    if (Platform.OS !== 'android') return;
    const read = () =>
      CalFfi.liveActivityPromotionJson()
        .then((json) => {
          const next = JSON.parse(json) as { supported: boolean; allowed: boolean };
          setPromotion(next);
          return next;
        })
        .catch(() => {
          setPromotion(null);
          return null;
        });
    void read();
    const sub = AppState.addEventListener('change', (state) => {
      if (state !== 'active') return;
      void read().then((next) => {
        if (!promotionTrip.current || next == null) return;
        promotionTrip.current = false;
        void sayAfterUnlock(
          t(
            next.allowed
              ? 'dialogs.settings.general.liveActivitiesPromotionOn'
              : 'dialogs.settings.general.liveActivitiesPromotionOff',
          ),
        );
      });
    });
    return () => sub.remove();
  }, [sayAfterUnlock, t]);
  // Device-local OS background sync (default on) — wakes the app to sync while
  // it's backgrounded/closed; the OS decides the exact timing.
  const [bgSync, setBgSync] = useBackgroundSyncPref();
  // Device-local app lock (default off) — biometrics / device code on start.
  // Both toggle directions demand one successful OS authentication. Every
  // outcome of the ASYNC flip is ANNOUNCED: the switch's own state change
  // happens after the auth sheet closes, when the screen reader is no longer
  // reading the switch — without a spoken result the toggle feels dead.
  const [appLock, setAppLock] = useAppLockPref();
  const [appLockMessage, setAppLockMessage] = useState<string | null>(null);
  // In-flight guard: a double activation must not stack two OS auth sheets.
  const [appLockBusy, setAppLockBusy] = useState(false);
  const onAppLockToggle = useCallback(() => {
    if (appLockBusy) return;
    setAppLockBusy(true);
    void (async () => {
      try {
        const next = !appLock;
        const result = await setAppLock(next);
        if (result === 'ok') {
          setAppLockMessage(null);
          AccessibilityInfo.announceForAccessibility(
            t(next ? 'mobile.appLock.enabledAnnounce' : 'mobile.appLock.disabledAnnounce'),
          );
          return;
        }
        if (result === 'cancelled') {
          // The user closed the sheet — the sheet itself was the feedback.
          setAppLockMessage(null);
          return;
        }
        const message = t(
          result === 'unavailable'
            ? 'mobile.appLock.settingUnavailable'
            : 'mobile.appLock.settingFailed',
        );
        setAppLockMessage(message);
        AccessibilityInfo.announceForAccessibility(message);
      } finally {
        setAppLockBusy(false);
      }
    })();
  }, [appLock, appLockBusy, setAppLock, t]);

  // Localized full weekday names for the picker. 7 Jan 2024 is a Sunday (index
  // 0 of `weekStartsOn`), so option d maps to that weekday.
  const weekdayOptions = useMemo(() => {
    const fmt = new Intl.DateTimeFormat(i18n.language, { weekday: 'long' });
    return Array.from({ length: 7 }, (_, d) => ({
      value: d as Settings['weekStartsOn'],
      label: fmt.format(new Date(2024, 0, 7 + d)),
    }));
  }, [i18n.language]);

  return (
    <ScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
    >
      <View style={styles.section}>
        <RadioGroup<LanguageChoice>
          label={t('dialogs.settings.general.languageLabel')}
          labelAsHeading
          value={settings.language}
          options={[
            { value: 'system', label: t('dialogs.settings.general.languageSystem') },
            { value: 'de', label: t('dialogs.settings.general.languageGerman') },
            { value: 'en', label: t('dialogs.settings.general.languageEnglish') },
          ]}
          onChange={(to) => set({ set: 'language', to })}
        />
      </View>

      <View style={styles.section}>
        <RadioGroup<Settings['weekStartsOn']>
          label={t('dialogs.settings.general.weekStartLabel')}
          labelAsHeading
          value={settings.weekStartsOn}
          options={weekdayOptions}
          onChange={(to) => set({ set: 'weekStartsOn', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.general.weekStartHint')}
        </Text>
        <SwitchRow
          label={t('dialogs.settings.general.weekNumbersLabel')}
          hint={t('dialogs.settings.general.weekNumbersHintMobile')}
          value={settings.weekNumbers}
          onToggle={() => set({ set: 'weekNumbers', to: !settings.weekNumbers })}
        />
        <RadioGroup<number>
          label={t('dialogs.settings.general.timeStepLabel')}
          labelAsHeading
          value={settings.timeStepMinutes}
          options={choices.timeSteps.map((min) => ({
            value: min,
            label: t('dialogs.settings.general.timeStepOption', { count: min }),
          }))}
          onChange={(to) => set({ set: 'timeStepMinutes', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.general.timeStepHintMobile')}
        </Text>
        <SwitchRow
          label={t('dialogs.settings.general.startOnTodayLabel')}
          hint={t('dialogs.settings.general.startOnTodayHint')}
          value={settings.startOnToday}
          onToggle={() => set({ set: 'startOnToday', to: !settings.startOnToday })}
        />
        <SwitchRow
          label={t('dialogs.settings.general.showCancelledLabel')}
          hint={t('dialogs.settings.general.showCancelledHint')}
          value={settings.showCancelledEvents}
          onToggle={() =>
            set({ set: 'showCancelledEvents', to: !settings.showCancelledEvents })
          }
        />
        <SwitchRow
          label={t('dialogs.settings.general.showHiddenCalendarTargetsLabel')}
          hint={t('dialogs.settings.general.showHiddenCalendarTargetsHint')}
          value={settings.showHiddenCalendarTargets}
          onToggle={() =>
            set({ set: 'showHiddenCalendarTargets', to: !settings.showHiddenCalendarTargets })
          }
        />
      </View>

      <View style={styles.section}>
        <RadioGroup<DayViewMode>
          label={t('dialogs.settings.calendars.dayViewMode.heading')}
          labelAsHeading
          value={settings.dayViewMode}
          options={[
            {
              value: 'grid',
              label: t('dialogs.settings.calendars.dayViewMode.options.grid'),
            },
            {
              value: 'list',
              label: t('dialogs.settings.calendars.dayViewMode.options.list'),
            },
          ]}
          onChange={(to) => set({ set: 'dayViewMode', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.calendars.dayViewMode.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.settings.calendars.dayWindow.heading')}
        </Text>
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.calendars.dayWindow.hint')}
        </Text>
        <SelectFieldButton<number>
          label={t('dialogs.settings.calendars.dayWindow.startLabel')}
          value={settings.dayStartMin}
          options={DAY_WINDOW_START_OPTIONS}
          onChange={(to) => set({ set: 'dayStartMin', to })}
        />
        <SelectFieldButton<number>
          label={t('dialogs.settings.calendars.dayWindow.endLabel')}
          value={settings.dayEndMin}
          options={DAY_WINDOW_END_OPTIONS}
          onChange={(to) => set({ set: 'dayEndMin', to })}
        />
      </View>

      <View style={styles.section}>
        <RadioGroup<ThemeModeChoice>
          label={t('dialogs.settings.general.themeLabel')}
          labelAsHeading
          value={themeMode}
          options={[
            { value: 'system', label: t('dialogs.settings.general.themeSystem') },
            { value: 'light', label: t('dialogs.settings.general.themeLight') },
            { value: 'dark', label: t('dialogs.settings.general.themeDark') },
          ]}
          onChange={setThemeMode}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.general.themeHint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.settings.notifications.heading')}
        </Text>
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.notifications.hint')}
        </Text>
        <Text style={styles.hint} accessibilityRole="text">
          {t(
            permission == null
              ? 'mobile.notificationPermission.statusUnknown'
              : PERMISSION_STATUS_KEY[permission],
          )}
        </Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={permissionActionLabel}
          accessibilityState={{ disabled: permissionBusy, busy: permissionBusy }}
          disabled={permissionBusy}
          onPress={onPermissionAction}
          style={({ pressed }) => [
            styles.button,
            pressed && styles.pressed,
            permissionBusy && styles.disabled,
          ]}
        >
          <Text style={styles.buttonText} importantForAccessibility="no">
            {permissionActionLabel}
          </Text>
        </Pressable>
        {!globalSound.loading && (
          <SoundSelect
            label={t('dialogs.settings.notifications.globalLabel')}
            value={globalSound.value}
            allowInherit={false}
            onChange={(next) => void globalSound.save(next)}
          />
        )}
        <SwitchRow
          label={t('dialogs.settings.general.hapticsLabel')}
          hint={t('dialogs.settings.general.hapticsHint')}
          value={haptics}
          onToggle={() => setHaptics(!haptics)}
        />
        <SwitchRow
          label={t('dialogs.settings.general.appBadgeLabel')}
          hint={t('dialogs.settings.general.appBadgeHint')}
          value={appBadge}
          onToggle={() => setAppBadge(!appBadge)}
        />
        {liveSupport?.available === true && (
          <>
            <SwitchRow
              label={t('dialogs.settings.general.liveActivitiesLabel')}
              hint={t('dialogs.settings.general.liveActivitiesHint')}
              value={liveActivities}
              // Re-planned at once: off ends the running activities and brings
              // every reminder back as a notification.
              onToggle={() => void setLiveActivities(!liveActivities).then(rescheduleReminders)}
            />
            {liveActivities && !liveSupport.enabled && (
              <>
                <Text style={styles.hint} accessibilityRole="text">
                  {t('dialogs.settings.general.liveActivitiesSystemOff')}
                </Text>
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={t('dialogs.settings.general.liveActivitiesOpenSettings')}
                  onPress={() => {
                    liveSettingsTrip.current = true;
                    void Linking.openSettings().catch(() => {
                      liveSettingsTrip.current = false;
                    });
                  }}
                  style={({ pressed }) => [styles.button, pressed && styles.pressed]}
                >
                  <Text style={styles.buttonText} importantForAccessibility="no">
                    {t('dialogs.settings.general.liveActivitiesOpenSettings')}
                  </Text>
                </Pressable>
              </>
            )}
          </>
        )}
        {Platform.OS === 'android' && (
          <>
            <SwitchRow
              label={t('dialogs.settings.general.liveActivitiesLabel')}
              hint={t('dialogs.settings.general.liveActivitiesHintAndroid')}
              value={liveActivities}
              // Re-planned at once: off removes the notification and brings
              // every reminder back to the ordinary ones.
              onToggle={() => void setLiveActivities(!liveActivities).then(rescheduleReminders)}
            />
            {liveActivities && promotion?.supported === true && !promotion.allowed && (
              <>
                <Text style={styles.hint} accessibilityRole="text">
                  {t('dialogs.settings.general.liveActivitiesPromotionOff')}
                </Text>
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={t('dialogs.settings.general.liveActivitiesPromotionOpen')}
                  onPress={() => {
                    promotionTrip.current = true;
                    void CalFfi.openLiveActivityPromotionSettings().catch(() => {
                      promotionTrip.current = false;
                    });
                  }}
                  style={({ pressed }) => [styles.button, pressed && styles.pressed]}
                >
                  <Text style={styles.buttonText} importantForAccessibility="no">
                    {t('dialogs.settings.general.liveActivitiesPromotionOpen')}
                  </Text>
                </Pressable>
              </>
            )}
          </>
        )}
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.settings.general.refreshHeading')}
        </Text>
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.general.refreshIntervalHint')}
        </Text>
        <RadioGroup<number>
          label={t('dialogs.settings.general.refreshIntervalLabel')}
          value={settings.refreshMinutes}
          options={choices.refreshMinutes.map((min) => ({
            value: min,
            label: t('dialogs.settings.general.refreshIntervalOption', { count: min }),
          }))}
          onChange={(to) =>
            set(
              { set: 'refreshMinutes', to },
              t('dialogs.settings.general.refreshIntervalChanged', { count: to }),
            )
          }
        />
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.settings.general.backgroundSyncHeading')}
        </Text>
        <SwitchRow
          label={t('dialogs.settings.general.backgroundSyncLabel')}
          hint={t('dialogs.settings.general.backgroundSyncHint')}
          value={bgSync}
          onToggle={() => setBgSync(!bgSync)}
        />
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('mobile.appLock.settingHeading')}
        </Text>
        <SwitchRow
          label={t(
            Platform.OS === 'android'
              ? 'mobile.appLock.settingLabelAndroid'
              : 'mobile.appLock.settingLabel',
          )}
          hint={t('mobile.appLock.settingHint')}
          value={appLock}
          onToggle={onAppLockToggle}
          disabled={appLockBusy}
        />
        {appLockMessage != null && (
          // Announced imperatively in the toggle handler — RN's "alert" role
          // is not a live region on iOS, so the render alone would be silent.
          <Text style={styles.hint} accessibilityRole="text">
            {appLockMessage}
          </Text>
        )}
      </View>
    </ScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 24 },
    section: { gap: 8 },
    heading: { fontSize: 17, fontWeight: '700', color: c.textLabel },
    hint: { fontSize: 14, color: c.textSecondary, lineHeight: 20 },
    button: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    pressed: { opacity: 0.7 },
    disabled: { opacity: 0.5 },
  });
