import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, View } from 'react-native';

import { readFailureSentence, say, type Availability, type EventTimes } from '@aperio/shared';

import { checkAvailability } from '../api/calendar';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';

/** Asks whether the guests of an event are free while it takes place, and says who is not. */
export function AvailabilityChecker({
  calendarId,
  guests,
  takesPlace,
}: {
  calendarId: string;
  guests: string[];
  /** None while a time cannot be read. */
  takesPlace: EventTimes | null;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [answer, setAnswer] = useState<Availability | null>(null);
  const [isAsking, setIsAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // An answer is about the guests and the times it was asked for.
  const asked = JSON.stringify([calendarId, guests, takesPlace]);
  const isAskedNow = useRef(asked);
  isAskedNow.current = asked;
  useEffect(() => {
    setAnswer(null);
    setError(null);
  }, [asked]);

  const check = async () => {
    if (takesPlace === null) {
      showSaid(setError, t('dialogs.event.dateInvalid'));
      return;
    }
    setIsAsking(true);
    setError(null);
    try {
      const { start, end } = takesPlace;
      const found = await checkAvailability(calendarId, guests, start, end);
      if (isAskedNow.current !== asked) return;
      setAnswer(found);
      AccessibilityInfo.announceForAccessibility(say(found.said, t, i18n.language));
    } catch (err) {
      if (isAskedNow.current !== asked) return;
      // The answer before goes: "All attendees are free" must never stand beside a check that
      // failed (decision 273).
      setAnswer(null);
      showSaid(setError, readFailureSentence('dialogs.event.availability.failed', err, t));
    } finally {
      setIsAsking(false);
    }
  };

  return (
    <View style={styles.field}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ disabled: isAsking }}
        accessibilityLabel={t('dialogs.event.availability.check')}
        disabled={isAsking}
        onPress={() => void check()}
        style={({ pressed }) => [styles.button, pressed && styles.pressed]}
      >
        <Text style={styles.buttonText}>
          {isAsking
            ? t('dialogs.event.availability.checking')
            : t('dialogs.event.availability.check')}
        </Text>
      </Pressable>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {answer != null && (
        <View style={styles.results}>
          {/* The result is announced once via announceForAccessibility in check()
              (the desktop announce-once pattern); this Text is the navigable
              read-back, so it must NOT also be a live region or TalkBack speaks
              the same summary twice. */}
          <Text style={styles.summary} accessibilityRole="text">
            {say(answer.said, t, i18n.language)}
          </Text>
          {answer.guests.length > 0 && (
            <View accessibilityRole="list" style={styles.list}>
              {answer.guests.map(({ email, busy }) => {
                const status = busy
                  ? t('dialogs.event.availability.busy')
                  : t('dialogs.event.availability.free');
                return (
                  <View key={email} style={styles.row}>
                    <Text
                      style={styles.email}
                      accessibilityRole="text"
                      accessibilityLabel={`${email}: ${status}`}
                    >
                      {email}
                    </Text>
                    <Text
                      style={[styles.status, busy ? styles.statusBusy : styles.statusFree]}
                      aria-hidden
                    >
                      {status}
                    </Text>
                  </View>
                );
              })}
            </View>
          )}
        </View>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    field: { gap: 8 },
    button: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    buttonText: { fontSize: 16, fontWeight: '600', color: c.accent },
    results: { gap: 8 },
    summary: { fontSize: 15, fontWeight: '600', color: c.textPrimary },
    list: { gap: 8 },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 10,
      paddingVertical: 8,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    email: { flex: 1, fontSize: 15, color: c.textPrimary },
    status: { fontSize: 14, fontWeight: '700' },
    statusBusy: { color: c.danger },
    statusFree: { color: c.accent },
    error: { fontSize: 14, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
  });
