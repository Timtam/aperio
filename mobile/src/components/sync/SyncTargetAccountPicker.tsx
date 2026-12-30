import { useNavigation } from '@react-navigation/native';
import { useRef, useState } from 'react';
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
  say,
  type Message,
  type SyncPage,
  type SyncPlaceGroup,
  type SyncPlaceRow,
} from '@aperio/shared';

import { landSoonOn } from '../../a11y/landOn';
import { beginQuestions } from '../../state/askQuestion';
import { useSyncActions } from '../../state/useSyncActions';
import { useThemedStyles, type ThemeColors } from '../../theme';

const announce = (message: string) => AccessibilityInfo.announceForAccessibility(message);

export interface SyncTargetAccountPickerProps {
  /** `null` until it is read, and where it cannot be. */
  page: SyncPage | null;
  /** Why it cannot. */
  loadError: string | null;
  /** This device syncs through another account, or no longer trusts a server. Through once
   *  the page shows it. */
  onChanged: () => Promise<void>;
}

/**
 * Settings → Sync: which of your accounts holds the dataset. What is said here, and what is
 * asked before one is chosen, is the core's; the desktop's twin is
 * `src/components/sync/SyncTargetAccountPicker.tsx`.
 *
 * Each account is one line to swipe to that says what it is to the sync, and choosing it is
 * a custom action of that line as well as a button: on iOS nothing inside the line can be
 * reached. The passphrase and the fingerprint are therefore beside it.
 *
 * Neither the status nor the refusal is a live region: each change is announced here and the
 * cursor lands on it, so TalkBack would say it twice.
 */
export function SyncTargetAccountPicker({
  page,
  loadError,
  onChanged,
}: SyncTargetAccountPickerProps) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const navigation = useNavigation();
  const styles = useThemedStyles(makeStyles);
  const actions = useSyncActions();
  const words = (message: Message) => say(message, t, language);

  /** The account at work, never two at once: also not by the custom action. */
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The account whose dataset needs a passphrase to be opened. */
  const [lockedId, setLockedId] = useState<string | null>(null);
  const [passphrase, setPassphrase] = useState('');
  const statusRef = useRef<TextInstance>(null);
  const errorRef = useRef<TextInstance>(null);
  const blocked = busyId !== null;

  // Each time, also where the same is refused again.
  const showError = (why: string) => {
    setError(why);
    announce(why);
    landSoonOn(errorRef);
  };
  const showChanged = async (said: string) => {
    await onChanged();
    announce(said);
    landSoonOn(statusRef);
  };

  const choose = async (place: SyncPlaceRow, opens: string) => {
    const asker = blocked ? null : beginQuestions(t, language);
    if (asker === null) return;
    const { account_id: id, choose: button } = place;
    setError(null);
    setBusyId(id);
    // A label that changes is not read again where the cursor already is.
    if (button) announce(words(button.busy_label));
    const told = await actions.choose(
      { at: 'account', account_id: id },
      opens,
      askedBetween(asker, (is) => setBusyId(is ? id : null)),
    );
    if (told !== null && told.stands === 'nothing') {
      // It stays where the passphrase just typed does not open it either.
      setLockedId(told.answer?.asks_passphrase ? id : null);
      setPassphrase('');
      showError(told.said);
    } else if (told !== null) {
      setLockedId(null);
      setPassphrase('');
      await showChanged(told.said);
    }
    setBusyId(null);
  };

  const forgetServer = async (place: SyncPlaceRow) => {
    const asker = blocked ? null : beginQuestions(t, language);
    if (asker === null) return;
    setError(null);
    const told = await actions.forgetServer(place.account_id, asker);
    if (told === null) return;
    if (told.stands === 'nothing') showError(told.said);
    else await showChanged(told.said);
  };

  const small = (label: string, isOff: boolean, onPress: () => void, name = label) => (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: isOff }}
      accessibilityLabel={name}
      disabled={isOff}
      onPress={onPress}
      style={({ pressed }) => [styles.smallButton, pressed && styles.pressed]}
    >
      <Text style={styles.smallButtonText}>{label}</Text>
    </Pressable>
  );

  const row = (group: SyncPlaceGroup, place: SyncPlaceRow) => {
    const { account_id: id, name, choose: button, fingerprint } = place;
    const isCurrent = id === page?.current;
    const isBusy = busyId === id;
    const useLabel = button && words(isBusy ? button.busy_label : button.label);
    return (
      <View key={id} style={styles.rowGroup}>
        <View
          accessible
          accessibilityRole="text"
          accessibilityLabel={
            // On iOS nothing else says that it is being looked at.
            isBusy && useLabel
              ? useLabel
              : t('dialogs.settings.sync.targetOptionLabel', {
                  name,
                  kind: group.name,
                  summary: words(place.summary),
                })
          }
          accessibilityActions={
            useLabel && !blocked ? [{ name: 'use', label: useLabel }] : undefined
          }
          onAccessibilityAction={(e) => {
            if (e.nativeEvent.actionName === 'use') void choose(place, '');
          }}
          style={[styles.row, isCurrent && styles.rowCurrent]}
        >
          <View style={styles.rowText}>
            <Text style={styles.accountName}>{name}</Text>
            <Text style={styles.accountKind}>{group.name}</Text>
            {/* To look at: the label of the line ends in the same. */}
            {isCurrent && (
              <Text style={styles.rowNote} importantForAccessibility="no">
                {words(place.note)}
              </Text>
            )}
          </View>
          {useLabel && small(useLabel, blocked, () => void choose(place, ''))}
        </View>

        {lockedId === id && (
          <View style={styles.pinBlock}>
            <Text style={styles.rowNote} aria-hidden>
              {t('dialogs.settings.sync.targetKeyPassphraseLabel')}
            </Text>
            <TextInput
              value={passphrase}
              onChangeText={setPassphrase}
              secureTextEntry
              autoCapitalize="none"
              autoCorrect={false}
              accessibilityLabel={t('dialogs.settings.sync.targetKeyPassphraseLabel')}
              style={styles.input}
            />
            {small(
              t('dialogs.settings.sync.targetKeyPassphraseUse', { name }),
              blocked || passphrase.trim() === '',
              () => void choose(place, passphrase),
            )}
          </View>
        )}

        {fingerprint && (
          <View style={styles.pinBlock}>
            <Text style={styles.rowNote} accessibilityRole="text">
              {words(fingerprint)}
            </Text>
            <Text style={styles.rowNote} accessibilityRole="text">
              {t('dialogs.settings.sync.sftpPinHint')}
            </Text>
            {small(
              t('dialogs.settings.sync.sftpForgetPin'),
              blocked,
              () => void forgetServer(place),
              // It is not part of the line above, so it says whose.
              `${t('dialogs.settings.sync.sftpForgetPin')}: ${name}`,
            )}
          </View>
        )}
      </View>
    );
  };

  return (
    <>
      {page && (
        <Text ref={statusRef} style={styles.status} accessibilityRole="text">
          {words(page.status)}
        </Text>
      )}
      <Text style={styles.hint} accessibilityRole="text">
        {t('dialogs.settings.sync.targetIntro')}
      </Text>
      {error != null && (
        <Text ref={errorRef} style={styles.error} accessibilityRole="text">
          {error}
        </Text>
      )}

      {loadError != null ? (
        <Text style={styles.error} accessibilityRole="text">
          {t('dialogs.settings.sync.targetLoadFailed', { message: loadError })}
        </Text>
      ) : page === null ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.accounts.loading')}
        </Text>
      ) : page.groups.length === 0 ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.sync.targetEmpty')}
        </Text>
      ) : (
        <View
          accessibilityRole="list"
          accessibilityLabel={t('dialogs.settings.sync.targetSelectorLabel')}
          style={styles.list}
        >
          {page.groups.map((group) => (
            <View key={group.adapter_kind} style={styles.group}>
              <Text style={styles.groupLabel} accessibilityRole="header">
                {group.name}
              </Text>
              {group.places.map((place) => row(group, place))}
            </View>
          ))}
        </View>
      )}

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.settings.sync.targetAddAccount')}
        onPress={() => navigation.navigate('Accounts')}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
      >
        <Text style={styles.ghostButtonText}>
          {t('dialogs.settings.sync.targetAddAccount')}
        </Text>
      </Pressable>
    </>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    status: { fontSize: 16, color: c.textPrimary, fontWeight: '600' },
    hint: { fontSize: 13, color: c.textSecondary },
    list: { gap: 14 },
    group: { gap: 8 },
    groupLabel: { fontSize: 15, fontWeight: '700', color: c.textLabel },
    // A column, not the accounts screen's row: the action here is named after
    // the account ("Sync through Nextcloud NAS"), and a long name beside the
    // text would squeeze the button into a wrapping sliver on a phone.
    row: {
      gap: 10,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowCurrent: { borderColor: c.accent },
    rowText: { gap: 2 },
    accountName: { fontSize: 18, color: c.textPrimary, fontWeight: '600' },
    accountKind: { fontSize: 14, color: c.textSecondary },
    rowNote: { fontSize: 13, color: c.textSecondary },
    rowGroup: { gap: 8 },
    pinBlock: { gap: 8, paddingHorizontal: 16 },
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
    smallButton: {
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
      alignItems: 'center',
    },
    smallButtonText: { fontSize: 15, fontWeight: '600', color: c.accent },
    ghostButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
    pressed: { opacity: 0.7 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
