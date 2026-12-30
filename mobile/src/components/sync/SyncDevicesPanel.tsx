import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInstance,
} from 'react-native';
import {
  askedBetween,
  hostCall,
  readErrorMessage,
  say,
  type Message,
  type SyncDeviceRow,
  type SyncDevices,
} from '@aperio/shared';

import { landSoonOn } from '../../a11y/landOn';
import { sayAfterFocusMoveEverywhere } from '../../a11y/said';
import { syncDeviceName } from '../../api/sync';
import { beginQuestions } from '../../state/askQuestion';
import { useSyncActions } from '../../state/useSyncActions';
import { useThemedStyles, type ThemeColors } from '../../theme';

const FORGETTING = 'dialogs.settings.sync.deviceForgetting';

const announce = (message: string) => AccessibilityInfo.announceForAccessibility(message);

export interface SyncDevicesPanelProps {
  /** The account this device syncs through, `null` for none; missing until it is known. */
  at: string | null | undefined;
}

/**
 * Settings → Sync, the devices: what this phone is called, and who takes part. The desktop's
 * twin, `src/components/sync/SyncDevicesPanel.tsx`, says why one can be taken off the list.
 *
 * Each device is one line to swipe to that says when it was last here, and taking it off is a
 * custom action of that line as well as a button: on iOS nothing inside the line can be
 * reached. Its whole id is the hint, heard by whoever stays on it. A refusal is announced and
 * the cursor lands on it; it is no live region, or TalkBack would say it twice.
 */
export function SyncDevicesPanel({ at }: SyncDevicesPanelProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const styles = useThemedStyles(makeStyles);
  const actions = useSyncActions();
  const words = (message: Message) => say(message, t, language);

  const [name, setName] = useState('');
  const [savedName, setSavedName] = useState('');
  /** What the phone is called in its own settings, offered and never written by itself. */
  const [suggested, setSuggested] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  /** `null` until they are read. */
  const [read, setRead] = useState<SyncDevices | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const statusRef = useRef<TextInstance>(null);
  const errorRef = useRef<TextInstance>(null);

  // Each time, also where the same is refused again.
  const showError = (why: string) => {
    setError(why);
    announce(why);
    landSoonOn(errorRef);
  };

  useEffect(() => {
    syncDeviceName().then(
      ({ configured, suggested: offered }) => {
        setName(configured ?? '');
        setSavedName(configured ?? '');
        setSuggested(offered);
      },
      (err: unknown) => console.warn('reading the device name failed', err),
    );
  }, []);

  // Only the last read counts: the one of the target before may take longer.
  const reads = useRef(0);
  const readDevices = useCallback(async () => {
    const its = ++reads.current;
    try {
      const devices = await hostCall('sync_devices');
      if (its !== reads.current) return;
      setRead(devices);
      setLoadError(null);
    } catch (err) {
      if (its !== reads.current) return;
      setRead(null);
      setLoadError(readErrorMessage(err, t));
    }
  }, [t]);
  useEffect(() => {
    if (at !== undefined) void readDevices();
  }, [at, readDevices]);

  const isChanged = name.trim() !== savedName;
  const saveName = async () => {
    if (isSaving || !isChanged) return;
    setIsSaving(true);
    setError(null);
    const told = await actions.nameDevice(name);
    if (told.stands === 'nothing') {
      showError(told.said);
    } else {
      setSavedName(name.trim());
      announce(told.said);
      // Its own line is called by it.
      await readDevices();
    }
    setIsSaving(false);
  };

  const forget = async (device: SyncDeviceRow) => {
    const asker = busyId === null ? beginQuestions(t, language) : null;
    if (asker === null) return;
    setError(null);
    const told = await actions.forgetDevice(
      device.id,
      words(device.name),
      askedBetween(asker, (is) => {
        setBusyId(is ? device.id : null);
        // It waits for a round that runs, and its button is not where the cursor is.
        if (is) sayAfterFocusMoveEverywhere(t(FORGETTING, { name: words(device.name) }));
      }),
    );
    if (told !== null && told.stands === 'nothing') {
      showError(told.said);
    } else if (told !== null) {
      await readDevices();
      announce(told.said);
      landSoonOn(statusRef);
    }
    setBusyId(null);
  };

  const ghost = (label: string, isOff: boolean, onPress: () => void) => (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: isOff }}
      accessibilityLabel={label}
      disabled={isOff}
      onPress={onPress}
      style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
    >
      <Text style={styles.ghostButtonText}>{label}</Text>
    </Pressable>
  );

  const row = (device: SyncDeviceRow) => {
    const called = words(device.name);
    const knownAs = words(device.known_as);
    const blocked = busyId !== null;
    const isGoing = busyId === device.id;
    const label = t(isGoing ? FORGETTING : 'dialogs.settings.sync.deviceForget', { name: called });
    return (
      <View
        key={device.id}
        accessible
        accessibilityRole="text"
        accessibilityLabel={t('dialogs.settings.sync.deviceOptionLabel', {
          name: called,
          summary: words(device.facts),
        })}
        accessibilityHint={knownAs}
        accessibilityActions={
          device.is_this_device || blocked ? undefined : [{ name: 'forget', label }]
        }
        onAccessibilityAction={(e) => {
          if (e.nativeEvent.actionName === 'forget') void forget(device);
        }}
        style={[styles.row, device.is_this_device && styles.rowSelf]}
      >
        <Text style={styles.deviceName}>{called}</Text>
        {device.facts.map((fact, index) => (
          <Text key={index} style={styles.rowNote}>
            {words([fact])}
          </Text>
        ))}
        <Text style={styles.rowNote}>{knownAs}</Text>
        {!device.is_this_device && (
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ disabled: blocked, busy: isGoing }}
            accessibilityLabel={label}
            disabled={blocked}
            onPress={() => void forget(device)}
            style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
          >
            <Text style={styles.smallButtonText}>{label}</Text>
          </Pressable>
        )}
      </View>
    );
  };

  const devices = read?.devices ?? [];
  const status = read ? words(read.status) : t('mobile.loading');
  return (
    <>
      <Text style={styles.label} aria-hidden>
        {t('dialogs.settings.sync.deviceName')}
      </Text>
      <TextInput
        value={name}
        onChangeText={setName}
        placeholder={suggested ?? ''}
        accessibilityLabel={t('dialogs.settings.sync.deviceName')}
        autoCapitalize="words"
        autoCorrect={false}
        style={styles.input}
      />
      <Text style={styles.hint}>{t('dialogs.settings.sync.deviceNameHint')}</Text>
      {ghost(
        t('dialogs.settings.sync.deviceNameSave'),
        isSaving || !isChanged,
        () => void saveName(),
      )}
      {suggested != null &&
        !name.trim() &&
        ghost(
          t('dialogs.settings.sync.deviceNameUseSuggested', { name: suggested }),
          false,
          () => setName(suggested),
        )}

      {error != null && (
        <Text ref={errorRef} accessibilityRole="text" style={styles.error}>
          {error}
        </Text>
      )}
      <Text
        ref={statusRef}
        accessibilityRole="text"
        style={read?.failed || loadError != null ? styles.error : styles.status}
      >
        {loadError != null
          ? t('dialogs.settings.sync.devicesLoadFailed', { message: loadError })
          : status}
      </Text>
      <Text style={styles.hint}>{t('dialogs.settings.sync.devicesIntro')}</Text>
      {devices.length > 0 && <View style={styles.list}>{devices.map(row)}</View>}
    </>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    label: { fontSize: 15, fontWeight: '700', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    status: { fontSize: 16, color: c.textPrimary, fontWeight: '600' },
    error: { fontSize: 14, color: c.danger },
    input: {
      borderWidth: 1,
      borderColor: c.border,
      borderRadius: 10,
      paddingHorizontal: 12,
      paddingVertical: 10,
      fontSize: 16,
      color: c.textPrimary,
      backgroundColor: c.surface,
    },
    list: { gap: 12 },
    // A column, not a row: the action is named after the device ("Test-Laptop
    // entfernen"), and a long name beside the text squeezes the button into a
    // wrapping sliver on a phone.
    row: {
      gap: 6,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowSelf: { borderColor: c.accent },
    deviceName: { fontSize: 18, color: c.textPrimary, fontWeight: '600' },
    rowNote: { fontSize: 13, color: c.textSecondary },
    ghostButton: {
      paddingVertical: 14,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      alignItems: 'center',
    },
    ghostButtonText: { fontSize: 16, color: c.textPrimary },
    smallButton: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      alignItems: 'center',
    },
    smallButtonText: { fontSize: 15, color: c.textPrimary },
    pressed: { opacity: 0.7 },
  });
