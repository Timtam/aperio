import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, StyleSheet, Text, TextInput, View } from 'react-native';
import { isMailAddress, replyAddressOffers, replyToPrefKey } from '@aperio/shared';

import { calendarCurrentUserEmail } from '../api/calendar';
import { deleteUserPref, getUserPref, setUserPref } from '../api/prefs';
import { useReplyAddress } from '../state/useReplyAddress';
import { useThemedStyles, type ThemeColors } from '../theme';
import { TitleSuggestions, type SuggestionSpeech } from './TitleSuggestions';

/**
 * Where the answers to this calendar's invitations sent as a file go
 * (DESIGN-invitation-file.md, E9) — edited where the calendar is, beside its
 * signature. Empty means the account's own address. A synced setting
 * (`calendar.<id>.replyTo`); the send screen opens with it and can change it
 * for one mail. Saved when the field is left (Return leaves it). Mirrors the
 * desktop's `CalendarReplyToField`, with the known addresses under the field.
 */
export function CalendarReplyToField({ calendarId }: { calendarId: string }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { known } = useReplyAddress(calendarId);
  const [stored, setStored] = useState<string | null>(null);
  const [own, setOwn] = useState<string | null>(null);
  const [value, setValue] = useState('');
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    void Promise.all([
      getUserPref(replyToPrefKey(calendarId)).catch(() => null),
      calendarCurrentUserEmail(calendarId).catch(() => null),
    ]).then(([setting, address]) => {
      if (!live) return;
      setStored(setting?.trim() || null);
      setValue(setting?.trim() ?? '');
      setOwn(address?.trim() || null);
    });
    return () => {
      live = false;
    };
  }, [calendarId]);

  const save = useCallback(
    async (raw: string) => {
      const next = raw.trim();
      if (next === (stored ?? '')) {
        setError(null);
        return;
      }
      if (next !== '' && !isMailAddress(next)) {
        const message = t('dialogs.sendInvitation.replyToInvalid');
        setError(message);
        AccessibilityInfo.announceForAccessibility(message);
        return;
      }
      setError(null);
      try {
        if (next === '') {
          await deleteUserPref(replyToPrefKey(calendarId));
          setStored(null);
        } else {
          await setUserPref(replyToPrefKey(calendarId), next);
          setStored(next);
        }
        AccessibilityInfo.announceForAccessibility(
          t('dialogs.settings.calendars.replyToSaved', {
            address: next || own || t('dialogs.settings.calendars.replyToAccount'),
          }),
        );
      } catch (err) {
        const message = String((err as { message?: string } | null)?.message ?? err);
        setError(message);
        AccessibilityInfo.announceForAccessibility(message);
      }
    },
    [calendarId, own, stored, t],
  );

  const offers = useMemo(
    () => replyAddressOffers(known, value).map((address) => ({ id: address, title: address })),
    [known, value],
  );
  const speech = useMemo<SuggestionSpeech>(
    () => ({
      count: (n) => t('dialogs.sendInvitation.knownBelow', { count: n }),
      acceptHint: t('dialogs.sendInvitation.addressHint'),
      applied: (address) => t('dialogs.sendInvitation.addressTaken', { address }),
    }),
    [t],
  );
  // An address taken from the list is saved at once: there is no field to
  // leave after it.
  const accept = useCallback(
    (address: string) => {
      setValue(address);
      void save(address);
    },
    [save],
  );

  return (
    <View style={styles.field}>
      <Text style={styles.label} accessibilityElementsHidden importantForAccessibility="no">
        {t('dialogs.settings.calendars.replyTo')}
      </Text>
      <TextInput
        style={styles.input}
        value={value}
        onChangeText={setValue}
        // Return ends the editing too: one save, said once (review round 3,
        // finding 15).
        onEndEditing={() => void save(value)}
        accessibilityLabel={t('dialogs.settings.calendars.replyTo')}
        accessibilityHint={
          own
            ? t('dialogs.settings.calendars.replyToHint', { address: own })
            : t('dialogs.settings.calendars.replyToHintNoAccount')
        }
        keyboardType="email-address"
        textContentType="emailAddress"
        autoComplete="email"
        autoCapitalize="none"
        autoCorrect={false}
        returnKeyType="done"
      />
      <Text style={styles.hint} accessibilityElementsHidden importantForAccessibility="no">
        {own
          ? t('dialogs.settings.calendars.replyToHint', { address: own })
          : t('dialogs.settings.calendars.replyToHintNoAccount')}
      </Text>
      <TitleSuggestions options={offers} onAccept={accept} speech={speech} />
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    field: { gap: 8 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    input: {
      minHeight: 44,
      borderWidth: 1,
      borderColor: c.border,
      borderRadius: 8,
      paddingHorizontal: 12,
      fontSize: 16,
      color: c.textPrimary,
      backgroundColor: c.surface,
    },
    hint: { fontSize: 14, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
