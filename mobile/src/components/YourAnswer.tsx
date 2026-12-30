import {
  answerInvitation,
  say,
  type EventForm,
  type EventFormOn,
  type Sentence,
  type YourAnswer as Yours,
} from '@aperio/shared';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, View } from 'react-native';

import { showSaid } from '../a11y/said';
import type { AttendeeStatus } from '../api/calendar';
import { useThemedStyles, type ThemeColors } from '../theme';

/** Your answer to the invitation that is open: yes, maybe or no (DESIGN.md §7.3). The twin of
 *  the desktop's. */
export function YourAnswer({
  yours,
  on,
  scope,
  note,
  onAnswered,
}: {
  yours: Yours;
  on: Extract<EventFormOn, { opens: 'stored' }>;
  /** How much of the series is meant. */
  scope: EventForm['scope'];
  /** Why that cannot be answered. */
  note: string | null;
  onAnswered: () => void;
}) {
  const { t, i18n } = useTranslation();
  const words = (said: Sentence) => say([said], t, i18n.language);
  const styles = useThemedStyles(makeStyles);
  // An editor that stays open holds the event as it was before.
  const [given, setGiven] = useState(yours.given);
  const [isSending, setIsSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const label = words(yours.label);

  const give = async (answer: AttendeeStatus) => {
    setIsSending(true);
    setError(null);
    const { said, stands } = await answerInvitation(on, scope, answer, t, i18n.language);
    setIsSending(false);
    if (stands === 'nothing') {
      showSaid(setError, said);
      return;
    }
    setGiven(answer);
    AccessibilityInfo.announceForAccessibility(said);
    onAnswered();
  };

  return (
    <View style={styles.field}>
      <Text style={styles.label}>{label}</Text>
      {note ? (
        <Text style={styles.hint} accessibilityRole="text">
          {note}
        </Text>
      ) : (
        <View accessibilityRole="radiogroup" accessibilityLabel={label} style={styles.buttons}>
          {yours.offered.map(({ answer, label }) => {
            const isGiven = answer === given;
            return (
              <Pressable
                key={answer}
                accessibilityRole="button"
                accessibilityState={{ selected: isGiven, disabled: isSending }}
                accessibilityLabel={words(label)}
                disabled={isSending}
                onPress={() => void give(answer)}
                style={({ pressed }) => [
                  styles.button,
                  isGiven && styles.buttonGiven,
                  pressed && styles.pressed,
                ]}
              >
                <Text
                  style={[styles.buttonText, isGiven && styles.buttonTextGiven]}
                  importantForAccessibility="no"
                >
                  {words(label)}
                </Text>
              </Pressable>
            );
          })}
        </View>
      )}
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
    hint: { fontSize: 15, color: c.textSecondary },
    buttons: { flexDirection: 'row', flexWrap: 'wrap', gap: 10 },
    button: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    buttonGiven: { backgroundColor: c.accent, borderColor: c.accent },
    buttonText: { fontSize: 16, fontWeight: '600', color: c.textPrimary },
    buttonTextGiven: { color: c.textOnAccent, fontWeight: '700' },
    error: { fontSize: 14, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
  });
