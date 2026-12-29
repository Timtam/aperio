import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, View } from 'react-native';

import { readFailureSentence, say, type Availability } from '@aperio/shared';

import { checkAvailability } from '../api/calendar';
import { useThemedStyles, type ThemeColors } from '../theme';
import { showSaid } from '../a11y/said';

// Attendee free/busy check for the event editor — the mobile twin of the
// desktop EventDialog's "Check availability". On demand it asks whether the
// attendees are free in the currently-entered window (through the account that
// owns the calendar) and shows a per-attendee Busy/Free verdict + a summary.
// Screen-reader-first: a labelled button,
// a polite result summary announcement, and each attendee row an addressable
// element labelled "{email}: {Busy|Free}".

export function AvailabilityChecker({
  calendarId,
  attendees,
  start,
  end,
}: {
  calendarId: string;
  /** Free-form attendee entries ("Name <email>" / bare email). */
  attendees: string[];
  /** The event window as RFC-3339 instants, or null when unparseable. */
  start: string | null;
  end: string | null;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);

  // The last check's answer, cleared whenever the attendees or window change so
  // a stale verdict never shows.
  const [availability, setAvailability] = useState<Availability | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const attendeesKey = JSON.stringify(attendees);
  useEffect(() => {
    setAvailability(null);
    setError(null);
  }, [attendeesKey, start, end, calendarId]);

  // A failure shown in the line below and said on both platforms.
  const fail = useCallback((message: string) => showSaid(setError, message), []);

  const check = useCallback(async () => {
    // An unparseable/empty window: tell the user why nothing happened,
    // matching the desktop — a silent no-op button is a dead end for a
    // screen-reader user.
    if (start == null || end == null) {
      fail(t('dialogs.event.dateInvalid'));
      return;
    }
    setChecking(true);
    setError(null);
    try {
      const answer = await checkAvailability(calendarId, attendees, start, end);
      setAvailability(answer);
      AccessibilityInfo.announceForAccessibility(say(answer.said, t));
    } catch (err) {
      // A check that failed says why, and the previous answer goes: "All
      // attendees are free" must never stand beside it (decision 273).
      setAvailability(null);
      fail(readFailureSentence('dialogs.event.availability.failed', err, t));
    } finally {
      setChecking(false);
    }
  }, [attendees, calendarId, end, fail, start, t]);

  return (
    <View style={styles.field}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ disabled: checking }}
        accessibilityLabel={t('dialogs.event.availability.check')}
        disabled={checking}
        onPress={() => void check()}
        style={({ pressed }) => [styles.button, pressed && styles.pressed]}
      >
        <Text style={styles.buttonText}>
          {checking
            ? t('dialogs.event.availability.checking')
            : t('dialogs.event.availability.check')}
        </Text>
      </Pressable>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {availability != null && (
        <View style={styles.results}>
          {/* The result is announced once via announceForAccessibility in check()
              (the desktop announce-once pattern); this Text is the navigable
              read-back, so it must NOT also be a live region or TalkBack speaks
              the same summary twice. */}
          <Text style={styles.summary} accessibilityRole="text">
            {say(availability.said, t)}
          </Text>
          {availability.guests.length > 0 && (
            <View accessibilityRole="list" style={styles.list}>
              {availability.guests.map(({ email, busy }) => {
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
