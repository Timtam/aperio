import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInputInstance,
  type TextInstance,
} from 'react-native';
import {
  askedBetween,
  readErrorMessage,
  type AdapterKindInfo,
  type SyncPlaceChosen,
} from '@aperio/shared';

import { landSoonOn } from '../../a11y/landOn';
import { sayAfterFocusMoveEverywhere } from '../../a11y/said';
import { listAdapterKinds } from '../../api/accounts';
import { beginQuestions } from '../../state/askQuestion';
import { useAccountForm } from '../../state/useAccountForm';
import { useSyncActions } from '../../state/useSyncActions';
import { useThemedStyles, type ThemeColors } from '../../theme';
import { AccountSchemaForm } from '../AccountSchemaForm';
import { RadioGroup } from '../RadioGroup';

/**
 * Where the dataset is to be kept, asked of a device that starts: it has no account yet to
 * choose. Mirrors `src/components/sync/SyncTargetSchemaForm.tsx`.
 *
 * A refusal is announced and the cursor lands on it, or on the passphrase where that is what
 * is missing. It is no live region, or TalkBack would say it twice.
 */
export function SyncTargetSchemaForm({
  onConnected,
}: {
  /** This device syncs. */
  onConnected: (chosen: SyncPlaceChosen) => void;
}) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const styles = useThemedStyles(makeStyles);
  const actions = useSyncActions();

  const [kinds, setKinds] = useState<AdapterKindInfo[]>([]);
  const [kind, setKind] = useState('');
  const [deviceName, setDeviceName] = useState('');
  const [passphrase, setPassphrase] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const errorRef = useRef<TextInstance>(null);
  const passphraseRef = useRef<TextInputInstance>(null);

  const announce = useCallback(
    (message: string) => AccessibilityInfo.announceForAccessibility(message),
    [],
  );
  // Each time, also where the same is refused again.
  const showError = useCallback(
    (why: string, ofPassphrase = false) => {
      setError(why);
      if (ofPassphrase) {
        // The field does not say what is wrong with it, and its read-out would cut that off.
        landSoonOn(passphraseRef);
        sayAfterFocusMoveEverywhere(why);
      } else {
        announce(why);
        landSoonOn(errorRef);
      }
    },
    [announce],
  );
  const showRefused = useCallback(
    (why: string | null) => (why === null ? setError(null) : showError(why)),
    [showError],
  );

  useEffect(() => {
    let isGone = false;
    listAdapterKinds(language).then(
      (all) => {
        if (isGone) return;
        // Also the folder of this device, whose account is always there.
        const usable = all.filter((it) => it.can_sync && (it.offered || it.implicit));
        setKinds(usable);
        setKind((now) =>
          usable.some((it) => it.kind === now) ? now : (usable[0]?.kind ?? ''),
        );
      },
      (err: unknown) => {
        if (!isGone) showError(readErrorMessage(err, t));
      },
    );
    return () => {
      isGone = true;
    };
  }, [showError, language, t]);
  const kindOptions = useMemo(
    () => kinds.map((it) => ({ value: it.kind as string, label: it.name })),
    [kinds],
  );

  const { form, values, change } = useAccountForm({ kind }, showRefused);

  const connect = async () => {
    const asker = busy || !form ? null : beginQuestions(t, language);
    if (asker === null) return;
    setError(null);
    setBusy(true);
    // A label that changes is not read again where the cursor already is.
    announce(t('dialogs.settings.sync.adapterConnecting'));
    const told = await actions.choose(
      { at: 'new', adapter_kind: kind, values, device_name: deviceName },
      passphrase,
      askedBetween(asker, setBusy),
    );
    setBusy(false);
    if (told === null) return;
    const { said, stands, answer } = told;
    if (stands === 'nothing' || answer === null) {
      showError(said, answer?.asks_passphrase);
      return;
    }
    announce(said);
    onConnected(answer);
  };

  const isOff = busy || !form;
  const connectLabel = busy
    ? t('dialogs.settings.sync.adapterConnecting')
    : t('dialogs.settings.sync.targetConnect');

  return (
    <View style={styles.form}>
      <RadioGroup<string>
        label={t('dialogs.settings.sync.adapterKind')}
        value={kind}
        options={kindOptions}
        onChange={setKind}
      />

      {form && <AccountSchemaForm form={form} values={values} onChange={change} />}

      <View style={styles.field}>
        <Text style={styles.label} aria-hidden>
          {t('dialogs.settings.sync.deviceName')}
        </Text>
        <TextInput
          style={styles.input}
          value={deviceName}
          onChangeText={setDeviceName}
          autoCapitalize="none"
          autoCorrect={false}
          accessibilityLabel={t('dialogs.settings.sync.deviceName')}
        />
      </View>

      <View style={styles.field}>
        <Text style={styles.label} aria-hidden>
          {t('dialogs.settings.sync.adoptRemoteE2ePassphraseLabel')}
        </Text>
        <TextInput
          ref={passphraseRef}
          style={styles.input}
          value={passphrase}
          onChangeText={setPassphrase}
          secureTextEntry
          autoCapitalize="none"
          autoCorrect={false}
          accessibilityLabel={t('dialogs.settings.sync.adoptRemoteE2ePassphraseLabel')}
          accessibilityHint={t('dialogs.settings.sync.placePassphraseHint')}
        />
        <Text style={styles.hint} aria-hidden>
          {t('dialogs.settings.sync.placePassphraseHint')}
        </Text>
      </View>

      {error != null && (
        <Text ref={errorRef} style={styles.error} accessibilityRole="text">
          {error}
        </Text>
      )}

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={connectLabel}
        accessibilityState={{ disabled: isOff, busy }}
        disabled={isOff}
        onPress={() => void connect()}
        style={({ pressed }) => [styles.primaryButton, pressed && styles.pressed]}
      >
        <Text style={styles.primaryButtonText}>{connectLabel}</Text>
      </Pressable>
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    form: { gap: 14 },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    input: {
      borderWidth: 1,
      borderColor: c.border,
      borderRadius: 10,
      paddingHorizontal: 12,
      paddingVertical: 12,
      fontSize: 16,
      color: c.textPrimary,
      backgroundColor: c.surface,
    },
    primaryButton: {
      paddingVertical: 14,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    primaryButtonText: {
      fontSize: 16,
      fontWeight: '700',
      color: c.textOnAccent,
    },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
  });
