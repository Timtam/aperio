import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { isMailAddress, isSeriesOccurrence, replyAddressOffers, seriesIdOf } from '@aperio/shared';

import { getEventById, invitationMail } from '../api/calendar';
import { FormScrollView } from '../components/FormScrollView';
import { TitleSuggestions, type SuggestionSpeech } from '../components/TitleSuggestions';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { handInvitation, type InvitationHanded } from '../state/handInvitation';
import { useReplyAddress } from '../state/useReplyAddress';
import { useThemedStyles, type ThemeColors } from '../theme';

/** What each outcome of the hand-off says; `noMail` stays on the screen. */
const HANDED_SENTENCE: Record<Exclude<InvitationHanded, 'noMail'>, string> = {
  sent: 'dialogs.sendInvitation.sent',
  draft: 'dialogs.sendInvitation.draft',
  cancelled: 'dialogs.sendInvitation.abandoned',
  handed: 'dialogs.sendInvitation.handed',
  shared: 'dialogs.sendInvitation.shared',
  offered: 'dialogs.sendInvitation.offered',
};

/**
 * Sending an invitation as a file from the phone (DESIGN-invitation-file.md,
 * E2, E9, stage 5) — the twin of the desktop `SendInvitationDialog`: after a
 * save that has something to tell the guests (`offer`), or from the editor
 * and the event's actions (`'menu'`). The core writes the file; the mail
 * composer opens a new mail to the guests with it attached and the title as
 * subject, and the user writes the text there. "Reply to" is where the
 * answers go: the calendar's own setting, changeable for this one mail, with
 * the known addresses under the field (E9).
 */
export default function SendInvitationModal({
  route,
  navigation,
}: RootStackScreenProps<'SendInvitation'>) {
  const { event, offer } = route.params;
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { initial, known, rememberUsed } = useReplyAddress(event.calendar_id);
  const [replyTo, setReplyTo] = useState('');
  const [touched, setTouched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const live = useRef(true);
  useEffect(
    () => () => {
      live.current = false;
    },
    [],
  );
  useCancelHeader(navigation, 'mobile.cancel', { writing: busy });

  const update = offer === 'update';
  useLayoutEffect(() => {
    navigation.setOptions({
      title: t(update ? 'dialogs.sendInvitation.updateTitle' : 'dialogs.sendInvitation.title'),
    });
  }, [navigation, t, update]);

  useEffect(() => {
    if (initial != null && !touched) setReplyTo(initial);
  }, [initial, touched]);

  const fail = useCallback((message: string) => {
    setError(message);
    AccessibilityInfo.announceForAccessibility(message);
  }, []);

  const send = useCallback(async () => {
    if (busy) return;
    const address = replyTo.trim();
    if (!isMailAddress(address)) {
      fail(t('dialogs.sendInvitation.replyToInvalid'));
      return;
    }
    setError(null);
    setBusy(true);
    try {
      // An occurrence stands for its series: the file invites to the whole
      // of it, under the series' UID. Mirrors the desktop.
      const whole = isSeriesOccurrence(event)
        ? ((await getEventById(seriesIdOf(event), event.calendar_id)) ?? event)
        : event;
      const file = await invitationMail({ event: whole, replyTo: address });
      const handed = await handInvitation(file, whole.title);
      if (!live.current) return;
      if (handed === 'noMail') {
        fail(t('dialogs.sendInvitation.noMail'));
        return;
      }
      await rememberUsed(address);
      AccessibilityInfo.announceForAccessibility(t(HANDED_SENTENCE[handed]));
      navigation.goBack();
    } catch (err) {
      if (!live.current) return;
      const code = (err as { code?: string } | null)?.code;
      fail(
        code === 'invitation_no_uid'
          ? t('dialogs.sendInvitation.noUid')
          : code === 'invitation_no_attendees'
            ? t('dialogs.sendInvitation.noAttendees')
            : t('dialogs.sendInvitation.failed', {
                message: (err as { message?: string } | null)?.message ?? String(err),
              }),
      );
    } finally {
      if (live.current) setBusy(false);
    }
  }, [busy, replyTo, event, fail, navigation, rememberUsed, t]);

  const offers = useMemo(
    () => replyAddressOffers(known, replyTo).map((address) => ({ id: address, title: address })),
    [known, replyTo],
  );
  const speech = useMemo<SuggestionSpeech>(
    () => ({
      count: (n) => t('dialogs.sendInvitation.knownBelow', { count: n }),
      acceptHint: t('dialogs.sendInvitation.addressHint'),
      applied: (address) => t('dialogs.sendInvitation.addressTaken', { address }),
    }),
    [t],
  );
  const changeReplyTo = useCallback((next: string) => {
    setTouched(true);
    setReplyTo(next);
  }, []);

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      <Text style={styles.heading} accessibilityRole="header">
        {t(update ? 'dialogs.sendInvitation.askUpdate' : 'dialogs.sendInvitation.ask', {
          title: event.title,
          count: event.attendees.length,
        })}
      </Text>
      <Text style={styles.hint} accessibilityRole="text">
        {t('dialogs.sendInvitation.how')}
      </Text>
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
      <View style={styles.field}>
        <Text style={styles.legend} accessibilityElementsHidden importantForAccessibility="no">
          {t('dialogs.sendInvitation.replyTo')}
        </Text>
        <TextInput
          style={styles.input}
          value={replyTo}
          onChangeText={changeReplyTo}
          accessibilityLabel={t('dialogs.sendInvitation.replyTo')}
          keyboardType="email-address"
          textContentType="emailAddress"
          autoComplete="email"
          autoCapitalize="none"
          autoCorrect={false}
          editable={!busy}
          returnKeyType="send"
          onSubmitEditing={() => void send()}
        />
        <TitleSuggestions
          options={offers}
          onAccept={changeReplyTo}
          editable={!busy}
          speech={speech}
        />
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.sendInvitation.send')}
        accessibilityState={{ disabled: busy }}
        disabled={busy}
        onPress={() => void send()}
        style={({ pressed }) => [
          styles.button,
          pressed && styles.buttonPressed,
          busy && styles.buttonDisabled,
        ]}
      >
        <Text style={styles.buttonText}>{t('dialogs.sendInvitation.send')}</Text>
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={
          offer === 'menu' ? t('dialogs.confirm.cancel') : t('dialogs.sendInvitation.later')
        }
        accessibilityState={{ disabled: busy }}
        disabled={busy}
        onPress={() => navigation.goBack()}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
      >
        <Text style={styles.ghostButtonText}>
          {offer === 'menu' ? t('dialogs.confirm.cancel') : t('dialogs.sendInvitation.later')}
        </Text>
      </Pressable>
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 20, gap: 16 },
    heading: { fontSize: 20, fontWeight: '700', color: c.textPrimary },
    hint: { fontSize: 14, color: c.textSecondary },
    field: { gap: 10 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textLabel },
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
