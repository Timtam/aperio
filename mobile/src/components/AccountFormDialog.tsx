import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, TextInput, View, type TextInputInstance } from 'react-native';

import type { AccountTold } from '@aperio/shared';

import { sayAfterFocusMove, showSaid } from '../a11y/said';
import { useAccountActions } from '../state/useAccountActions';
import { TESTING, useAccountForm } from '../state/useAccountForm';
import { useThemedStyles, type ThemeColors } from '../theme';
import { AccountSchemaForm } from './AccountSchemaForm';
import { AppDialog } from './AppDialog';

/** Whose form is open: of a new account of `kind`, or of the account `id`. */
export type AccountFormOf = { title: string; name: string } & (
  | { kind: string; id?: undefined }
  | { kind?: undefined; id: string }
);

const NONE: AccountFormOf = { kind: '', title: '', name: '' };

/** The form of an account, to add or to change it; `of`: `null` while there is none. */
export function AccountFormDialog({
  of,
  onClose,
  onSaved,
}: {
  of: AccountFormOf | null;
  onClose: () => void;
  /** It stands, for the screen to say. */
  onSaved: (told: AccountTold) => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const actions = useAccountActions();
  const [name, setName] = useState('');
  const nameInput = useRef<TextInputInstance>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const showError = useCallback((why: string | null) => {
    if (why === null) setError(null);
    else showSaid(setError, why);
  }, []);

  useEffect(() => {
    setName(of?.name ?? '');
    setError(null);
  }, [of]);
  const open = useAccountForm(of ?? NONE, showError);
  const { form, running, found } = open;

  const save = async () => {
    if (form === null || busy) return;
    setError(null);
    setBusy(true);
    const told = await actions.save(open.typed(name), form.signs_in);
    setBusy(false);
    if (told.stands !== 'nothing') {
      onSaved(told);
    } else if (name.trim() === '') {
      // The cursor goes to where the name is typed, and what VoiceOver reads of it comes
      // before the sentence.
      setError(told.said);
      nameInput.current?.focus();
      sayAfterFocusMove(told.said);
    } else {
      showError(told.said);
    }
  };

  const rests = running !== null || busy;
  const button = (key: string, label: string, busyLabel: string | null, run: () => void) => (
    <Pressable
      key={key}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={form?.actions.find((action) => action.key === key)?.hint ?? undefined}
      accessibilityState={{ disabled: rests }}
      // Not `disabled`: that would take the cursor of VoiceOver away.
      onPress={() => {
        if (!rests) run();
      }}
      style={({ pressed }) => [styles.button, (pressed || rests) && styles.dimmed]}
    >
      <Text style={styles.buttonText}>{(running === key && busyLabel) || label}</Text>
    </Pressable>
  );

  return (
    <AppDialog
      visible={of !== null}
      title={of?.title ?? ''}
      confirmLabel={of?.id === undefined ? t('dialogs.accounts.add') : t('mobile.save')}
      confirmDisabled={form === null}
      cancelLabel={t('mobile.cancel')}
      onConfirm={() => void save()}
      onCancel={onClose}
      busy={busy}
    >
      <View style={styles.field}>
        <Text style={styles.label} aria-hidden>
          {t('dialogs.accounts.nameLabel')}
        </Text>
        <TextInput
          ref={nameInput}
          style={styles.input}
          value={name}
          onChangeText={setName}
          placeholder={t('dialogs.accounts.namePlaceholder')}
          accessibilityLabel={t('dialogs.accounts.nameLabel')}
        />
      </View>
      {form !== null && (
        <>
          <AccountSchemaForm form={form} values={open.values} onChange={open.change} />
          {form.actions.map((action) =>
            button(action.key, action.label, action.busy_label, () => void open.run(action)),
          )}
          {form.can_test &&
            button(
              TESTING,
              t('dialogs.accounts.testConnection'),
              t('dialogs.accounts.testing'),
              () => void open.test(),
            )}
        </>
      )}
      {form === null && error === null && (
        <Text style={styles.hint}>{t('mobile.loading')}</Text>
      )}
      {found !== null && (
        <Text style={styles.hint} accessibilityLiveRegion="polite">
          {found}
        </Text>
      )}
      {error !== null && (
        <Text style={styles.error} accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
    </AppDialog>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary, lineHeight: 18 },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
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
    button: {
      marginTop: 8,
      paddingVertical: 14,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonText: { fontSize: 17, fontWeight: '600', color: c.textOnAccent },
    dimmed: { opacity: 0.7 },
  });
