import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, View } from 'react-native';

import { answerLookAlike, say, type LookAlike } from '@aperio/shared';

import type { Calendar } from '../api/calendar';
import { useThemedStyles, type ThemeColors } from '../theme';

// "These two look like the same appointment — are they?"
// (DESIGN-event-groups.md, Stufe 3) — the RN twin of the desktop notice.
//
// ONE row, above the day, and only when there is something to ask. Its size is
// the point: an offer that cannot be dismissed for good is a daily
// interruption, and with a screen reader it is one more thing to swipe past
// every morning before reaching the actual day.
//
// Both answers are final. Group makes the group; "not the same" is remembered
// (migration 0037) and the pair is never offered again on any device.

export function GroupSuggestionNotice({
  pair,
  calendars,
  onChanged,
}: {
  pair: LookAlike | undefined;
  calendars: readonly Calendar[];
  onChanged: () => void;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [busy, setBusy] = useState(false);

  if (pair === undefined) return null;
  const [first, second] = pair;
  const calendarName = (id: string) => calendars.find((c) => c.id === id)?.name ?? id;

  const answer = async (same: boolean) => {
    if (busy) return;
    setBusy(true);
    // No live region here, so this is the only channel on BOTH platforms.
    try {
      const said = say(await answerLookAlike(pair, same), t, i18n.language);
      AccessibilityInfo.announceForAccessibility(said);
      onChanged();
    } catch {
      AccessibilityInfo.announceForAccessibility(t('views.groupSuggestion.failed'));
    } finally {
      setBusy(false);
    }
  };

  return (
    <View style={styles.notice} accessibilityRole="summary">
      <Text style={styles.message} accessibilityRole="text">
        {t('views.groupSuggestion.message', {
          title: first.title,
          first: calendarName(first.calendar_id),
          second: calendarName(second.calendar_id),
        })}
      </Text>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('views.groupSuggestion.accept')}
        accessibilityState={{ disabled: busy }}
        onPress={() => void answer(true)}
        style={styles.action}
      >
        <Text style={[styles.actionText, busy && styles.disabled]}>
          {t('views.groupSuggestion.accept')}
        </Text>
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('views.groupSuggestion.refuse')}
        accessibilityState={{ disabled: busy }}
        onPress={() => void answer(false)}
        style={styles.action}
      >
        <Text style={[styles.actionText, busy && styles.disabled]}>
          {t('views.groupSuggestion.refuse')}
        </Text>
      </Pressable>
    </View>
  );
}

function makeStyles(c: ThemeColors) {
  return StyleSheet.create({
    notice: {
      gap: 8,
      padding: 12,
      borderRadius: 8,
      backgroundColor: c.surfaceAlt,
      borderWidth: 1,
      borderColor: c.border,
    },
    message: { fontSize: 15, color: c.textPrimary },
    action: {
      minHeight: 44,
      justifyContent: 'center',
      paddingHorizontal: 12,
      borderRadius: 8,
      backgroundColor: c.surface,
    },
    actionText: { fontSize: 16, color: c.textPrimary },
    disabled: { color: c.textSecondary },
  });
}
