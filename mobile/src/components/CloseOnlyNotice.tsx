import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Alert, Pressable, StyleSheet, Text, View } from 'react-native';

import { whenAlertCanShow } from '../state/whenAlertCanShow';
import { useThemedStyles, type ThemeColors } from '../theme';

/**
 * What a screen shows once a write landed in part: the sentence and Close.
 * A new series that may stand (decisions 203, 210), an item created without
 * one of its follow-up steps (273), or a move whose original stayed behind
 * (277) — saving again would write twice what already stands, so the form
 * never comes back.
 *
 * The sentence is the system's own alert (Toni, 2026-12-01: notices on the
 * phone as native pop-ups), titled as the screen is, with Close as its one
 * button; VoiceOver's escape scrub, a tap outside and Android's back close
 * as Close does. It opens only with the app in front and unlocked
 * (`whenAlertCanShow`): above the lock's cover it would show its words
 * before the unlock. Behind it the screen holds nothing of the form, only a
 * Close of its own, which moves no focus: the way out should the alert be
 * closed some other way or never come. The screen's header says Close too
 * (`useCancelHeader`). Mirrors the desktop's `CloseOnlyNotice`.
 */
export function CloseOnlyNotice({
  title,
  sentence,
  onClose,
}: {
  /** The screen's title, as its header says it. */
  title: string;
  sentence: string;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);
  // Once per sentence, counted when it opens: a second run of the same
  // effect (React's StrictMode) must not stack a second alert, and a run
  // cancelled while it waited must not count.
  const shownFor = useRef<string | null>(null);
  useEffect(() => {
    if (shownFor.current === sentence) return;
    let cancelled = false;
    void whenAlertCanShow().then(() => {
      if (cancelled || shownFor.current === sentence) return;
      shownFor.current = sentence;
      let closed = false;
      const close = () => {
        if (closed) return;
        closed = true;
        onCloseRef.current();
      };
      Alert.alert(title, sentence, [{ text: t('dialogs.close'), style: 'cancel', onPress: close }], {
        cancelable: true,
        onDismiss: close,
      });
    });
    return () => {
      cancelled = true;
    };
  }, [sentence, t, title]);
  return (
    <View style={styles.screen}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.close')}
        onPress={() => onCloseRef.current()}
        style={({ pressed }) => [styles.button, pressed && styles.buttonPressed]}
      >
        <Text style={styles.buttonText}>{t('dialogs.close')}</Text>
      </Pressable>
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background, padding: 20 },
    button: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonText: { fontSize: 17, fontWeight: '700', color: c.textOnAccent },
  });
