import { useFocusEffect } from '@react-navigation/native';
import { useCallback, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View, type TextInstance } from 'react-native';
import {
  askedBetween,
  hostCall,
  onHostEvent,
  readErrorMessage,
  say,
  type SyncLogLine,
} from '@aperio/shared';

import { landSoonOn } from '../../a11y/landOn';
import { sayAfterFocusMoveEverywhere, showSaid } from '../../a11y/said';
import { formatLongDateTime } from '../../intl/dateFormat';
import { beginQuestions } from '../../state/askQuestion';
import { useSyncActions } from '../../state/useSyncActions';
import { useThemedStyles, type ThemeColors } from '../../theme';

/**
 * Settings → Sync: how the last rounds went, the newest first (DESIGN.md §19.9). The host
 * words them and says when one was added.
 */
export function SyncProtocolSection() {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const styles = useThemedStyles(makeStyles);
  const actions = useSyncActions();
  /** `null` until they are read. */
  const [lines, setLines] = useState<SyncLogLine[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isClearing, setIsClearing] = useState(false);
  const emptyRef = useRef<TextInstance>(null);

  useFocusEffect(
    useCallback(() => {
      const read = () => {
        hostCall('sync_log').then(
          (all) => {
            setLines(all);
            setError(null);
          },
          (err: unknown) => setError(readErrorMessage(err, t)),
        );
      };
      read();
      return onHostEvent('sync_log', read);
    }, [t]),
  );

  const clear = async () => {
    const asker = isClearing ? null : beginQuestions(t, language);
    if (asker === null) return;
    setError(null);
    const told = await actions.clearLog(askedBetween(asker, setIsClearing));
    setIsClearing(false);
    if (told === null) return;
    if (told.stands === 'nothing') {
      showSaid(setError, told.said);
      return;
    }
    // The button goes with the list.
    setLines([]);
    landSoonOn(emptyRef);
    sayAfterFocusMoveEverywhere(told.said);
  };

  const row = ({ id, at, success, ...line }: SyncLogLine) => {
    const trigger = say(line.trigger, t, language);
    const when = formatLongDateTime(new Date(at), language);
    const summary = say(line.summary, t, language);
    const took = line.took ? say(line.took, t, language) : null;
    return (
      <View
        key={id}
        accessible
        accessibilityRole="text"
        accessibilityLabel={[trigger, when, summary, took].filter(Boolean).join(', ')}
        style={styles.row}
      >
        <Text style={styles.rowHead} importantForAccessibility="no">
          {`${trigger} · ${when}`}
        </Text>
        <Text
          style={[styles.rowSummary, !success && styles.rowError]}
          importantForAccessibility="no"
        >
          {[summary, took].filter(Boolean).join(' · ')}
        </Text>
      </View>
    );
  };

  return (
    <View style={styles.section}>
      <Text style={styles.label} accessibilityRole="header">
        {t('dialogs.settings.sync.protocolTitle')}
      </Text>
      <Text style={styles.hint} accessibilityRole="text">
        {t('dialogs.settings.sync.protocolBody')}
      </Text>
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
      {lines?.length === 0 && (
        <Text ref={emptyRef} style={styles.hint} accessibilityRole="text">
          {t('dialogs.settings.sync.protocolEmpty')}
        </Text>
      )}
      {lines !== null && lines.length > 0 && (
        <>
          <View
            accessibilityRole="list"
            accessibilityLabel={t('dialogs.settings.sync.protocolListLabel')}
            style={styles.list}
          >
            {lines.map(row)}
          </View>
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ disabled: isClearing }}
            accessibilityLabel={t('dialogs.settings.sync.protocolClear')}
            disabled={isClearing}
            onPress={() => void clear()}
            style={({ pressed }) => [styles.button, pressed && styles.pressed]}
          >
            <Text style={styles.buttonText}>
              {isClearing
                ? t('dialogs.settings.sync.protocolClearing')
                : t('dialogs.settings.sync.protocolClear')}
            </Text>
          </Pressable>
        </>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    section: { gap: 8, marginTop: 8 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
    list: { gap: 8 },
    row: {
      gap: 2,
      padding: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowHead: { fontSize: 14, fontWeight: '600', color: c.textPrimary },
    rowSummary: { fontSize: 13, color: c.textSecondary },
    rowError: { color: c.danger },
    button: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    buttonText: { fontSize: 16, fontWeight: '600', color: c.link },
    pressed: { opacity: 0.7 },
  });
