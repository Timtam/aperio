import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { askedBetween, replyAddressOffers, say, type Message } from '@aperio/shared';

import { showSaid } from '../a11y/said';
import { FormScrollView } from '../components/FormScrollView';
import { TitleSuggestions, type SuggestionSpeech } from '../components/TitleSuggestions';
import { useActionHeader } from '../components/useActionHeader';
import { useCancelHeader } from '../components/useCancelHeader';
import type { RootStackScreenProps } from '../navigation/types';
import { beginQuestions } from '../state/askQuestion';
import { sendInvitation } from '../state/sendInvitation';
import { useReplyAddress } from '../state/useReplyAddress';
import { useThemedStyles, type ThemeColors } from '../theme';

/**
 * Sending an invitation as a file (DESIGN-invitation-file.md): after a save or a deletion
 * that has something to tell the guests, or because you ask for it. The core says what it is
 * about, asks where somebody gets a mail of their own, and writes the files; the phone's mail
 * composer opens a new mail with each. "Reply to" is where the answers come back to: the
 * calendar's own setting, changeable for this one mail, with the known addresses below the
 * field. The next of several offers takes the place of this screen once it is sent or left.
 * Mirrors the desktop's `SendInvitationDialog`.
 */
export default function SendInvitationModal({
  route,
  navigation,
}: RootStackScreenProps<'SendInvitation'>) {
  const [offered, ...next] = route.params.offers;
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const words = (message: Message) => say(message, t, language);
  const styles = useThemedStyles(makeStyles);
  const { address, known } = useReplyAddress(offered.mail.event.calendar_id);
  /** What is typed; `null` until something is. */
  const [typed, setTyped] = useState<string | null>(null);
  const replyTo = typed ?? address?.first ?? '';
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const isLeft = useRef(false);
  useEffect(
    () => () => {
      isLeft.current = true;
    },
    [],
  );

  const title = words(offered.title);
  useLayoutEffect(() => navigation.setOptions({ title }), [navigation, title]);

  // Every way out offers the next send too: the header button, the swipe, Android's back
  // button, VoiceOver's escape. The replacement itself passes, marked by `leaving`.
  const leaving = useRef(false);
  const goOn = useRef(() => {});
  goOn.current = () => {
    leaving.current = true;
    if (next.length > 0) navigation.replace('SendInvitation', { offers: next });
    else navigation.goBack();
  };
  const leave = useCallback(() => goOn.current(), []);
  const hasNext = next.length > 0;
  useEffect(() => {
    if (!hasNext) return;
    return navigation.addListener('beforeRemove', (event) => {
      if (leaving.current) return;
      event.preventDefault();
      leave();
    });
  }, [hasNext, navigation, leave]);
  const header = useMemo(
    () => ({
      setOptions: (options: Parameters<typeof navigation.setOptions>[0]) =>
        navigation.setOptions(options),
      goBack: leave,
    }),
    [navigation, leave],
  );
  useCancelHeader(header, 'mobile.cancel', { writing: busy });

  const send = async () => {
    const asker = busy ? null : beginQuestions(t, language);
    if (asker === null) return;
    setError(null);
    setBusy(true);
    const told = await sendInvitation(
      offered.mail,
      replyTo,
      askedBetween(asker, setBusy),
      { t, language },
    );
    const hasGone = told !== null && told.stands !== 'nothing';
    if (hasGone) AccessibilityInfo.announceForAccessibility(told.said);
    if (isLeft.current) return;
    setBusy(false);
    if (hasGone) leave();
    else if (told !== null) showSaid(setError, told.said);
  };
  const sending = useRef(send);
  sending.current = send;

  // Send in the header, always on screen: below the reply field, with the
  // keyboard open, VoiceOver did not reach a button at the end of the form
  // (useActionHeader, as the editors and the feedback form since SDK 58).
  const sendFromHeader = useCallback(() => void sending.current(), []);
  useActionHeader(navigation, {
    label: words(offered.send),
    onPress: sendFromHeader,
    disabled: busy,
  });

  const offers = useMemo(
    () => replyAddressOffers(known, replyTo).map((it) => ({ id: it, title: it })),
    [known, replyTo],
  );
  const speech = useMemo<SuggestionSpeech>(
    () => ({
      count: (n) => t('dialogs.sendInvitation.knownBelow', { count: n }),
      acceptHint: t('dialogs.sendInvitation.addressHint'),
      applied: (it) => t('dialogs.sendInvitation.addressTaken', { address: it }),
    }),
    [t],
  );

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      <Text style={styles.heading} accessibilityRole="header">
        {words(offered.question)}
      </Text>
      <Text style={styles.hint} accessibilityRole="text">
        {words(offered.how)}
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
          onChangeText={setTyped}
          accessibilityLabel={t('dialogs.sendInvitation.replyTo')}
          keyboardType="email-address"
          textContentType="emailAddress"
          autoComplete="email"
          autoCapitalize="none"
          autoCorrect={false}
          editable={!busy}
          returnKeyType="send"
          onSubmitEditing={sendFromHeader}
        />
        <TitleSuggestions options={offers} onAccept={setTyped} editable={!busy} speech={speech} />
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={words(offered.leave)}
        accessibilityState={{ disabled: busy }}
        disabled={busy}
        onPress={leave}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
      >
        <Text style={styles.ghostButtonText}>{words(offered.leave)}</Text>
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
