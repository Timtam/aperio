import { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { Alert, StyleSheet, View } from 'react-native';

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
 * button; a tap outside and Android's back close as Close does. The screen
 * behind is left empty, so nothing of the form shows and nothing on it moves
 * the screen reader's focus away from the alert. The screen's header says
 * Close too (`useCancelHeader`). Mirrors the desktop's `CloseOnlyNotice`.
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
  // Once per sentence: a second mount of the same effect (React's
  // StrictMode) must not stack a second alert.
  const shownFor = useRef<string | null>(null);
  useEffect(() => {
    if (shownFor.current === sentence) return;
    shownFor.current = sentence;
    let closed = false;
    const close = () => {
      if (closed) return;
      closed = true;
      onCloseRef.current();
    };
    Alert.alert(title, sentence, [{ text: t('dialogs.close'), onPress: close }], {
      cancelable: true,
      onDismiss: close,
    });
  }, [sentence, t, title]);
  return <View style={styles.screen} />;
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
  });
