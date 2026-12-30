import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { conferenceShown, say, type Sentence } from '@aperio/shared';

import { openConference } from '../intl/conferencing';
import { useThemedStyles, type ThemeColors } from '../theme';

/**
 * The meeting an event has, whoever made it: its button to join, and what somebody needs to
 * get in. Nothing where there is none. The twin of the desktop's.
 *
 * Each detail is a stop of its own: a number and a password in one text are read out as one
 * run-on sentence, and a password is what someone needs to hear letter by letter.
 */
export function ConferenceSection({
  location,
  description,
}: {
  location: string;
  description: string;
}) {
  const { t, i18n } = useTranslation();
  const words = (said: Sentence) => say([said], t, i18n.language);
  const styles = useThemedStyles(makeStyles);
  const conference = useMemo(
    () => conferenceShown(location, description),
    [location, description],
  );
  if (!conference) return null;

  return (
    <View style={styles.section} accessibilityLabel={t('conferencing.label')}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={words(conference.join)}
        onPress={() => void openConference(conference.url, t)}
        style={({ pressed }) => [styles.join, pressed && styles.joinPressed]}
      >
        <Text style={styles.joinText}>{words(conference.join)}</Text>
      </Pressable>
      {conference.details.map(({ label, value, line }, at) => (
        <View key={at} style={styles.detail} accessible accessibilityLabel={words(line)}>
          {/* Hidden from BOTH readers: `importantForAccessibility` is
              Android's, `accessibilityElementsHidden` iOS's. With only the
              first, VoiceOver read the label, the value and the row — three
              stops for one detail. */}
          <Text
            style={styles.detailLabel}
            importantForAccessibility="no"
            accessibilityElementsHidden
          >
            {words(label)}
          </Text>
          <Text
            style={styles.detailValue}
            importantForAccessibility="no"
            accessibilityElementsHidden
            selectable
          >
            {value}
          </Text>
        </View>
      ))}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    section: {
      gap: 8,
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    join: {
      paddingVertical: 12,
      paddingHorizontal: 16,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    joinPressed: { backgroundColor: c.accentPressed },
    joinText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    detail: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
    detailLabel: { fontSize: 15, fontWeight: '600', color: c.textSecondary },
    detailValue: { fontSize: 15, color: c.textPrimary },
  });
