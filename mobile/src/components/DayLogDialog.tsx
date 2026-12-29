import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AccessibilityInfo, Pressable, StyleSheet, Text, View } from 'react-native';

import { errorMessage, OpenDay, type DayMarker } from '@aperio/shared';

import { listDayMarkers } from '../api/dayMarkers';
import { selectableRole } from '../a11y/roles';
import { useThemedStyles, type ThemeColors } from '../theme';
import { AppDialog } from './AppDialog';
import { sayAfterFocusMove, showSaid } from '../a11y/said';

// Tick a day with the user's own markers. Twin of the desktop DayLogDialog.
//
// One row per marker, each a checkbox that writes STRAIGHT THROUGH. Recording
// a day has to cost almost nothing, and a Save step at the end would be most
// of its cost — so the dialog's only button closes it, and unticking is the
// undo. Nothing to confirm means nothing to lose by backing out.

export function DayLogDialog({
  visible,
  onClose,
  day,
  dayLabel,
}: {
  visible: boolean;
  onClose: () => void;
  /** Local day key, `YYYY-MM-DD`. */
  day: string;
  /** The day as the user reads it, for the dialog title. */
  dayLabel: string;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [markers, setMarkers] = useState<DayMarker[]>([]);
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());
  const openDay = useRef<OpenDay | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // Whether the dialog has shown and moved the focus, and a load failure that
  // came before: said after the focus move, which would cut it off.
  const shown = useRef(false);
  const pendingSay = useRef<string | null>(null);
  const dropSay = useRef<() => void>(() => {});

  // Load each time it opens, not once per mount: the same dialog serves
  // whichever day the user is standing on.
  useEffect(() => {
    if (!visible) return;
    // A new opening: its focus move is still to come.
    shown.current = false;
    pendingSay.current = null;
    dropSay.current();
    const opened = new OpenDay(day, setTicked);
    openDay.current = opened;
    let cancelled = false;
    setLoading(true);
    setTicked(new Set());
    setError(null);
    void (async () => {
      try {
        const [vocabulary] = await Promise.all([listDayMarkers(), opened.read()]);
        if (!cancelled) setMarkers(vocabulary);
      } catch (err) {
        // Said after the dialog's own focus move, which comes once it has
        // faded in: a read that fails sooner waits for it.
        if (!cancelled) {
          const message = errorMessage(err);
          if (shown.current) {
            showSaid(setError, message, message, true);
          } else {
            setError(message);
            pendingSay.current = message;
          }
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
      opened.close();
    };
  }, [visible, day]);

  const onToggle = async (marker: DayMarker) => {
    try {
      await openDay.current?.tick(marker.id);
    } catch (err) {
      setError(errorMessage(err));
      AccessibilityInfo.announceForAccessibility(
        t('dialogs.dayLog.writeFailed', { name: marker.name }),
      );
    }
  };

  if (!visible) return null;

  return (
    <AppDialog
      visible
      onShown={() => {
        shown.current = true;
        const say = pendingSay.current;
        pendingSay.current = null;
        if (say != null) dropSay.current = sayAfterFocusMove(say);
      }}
      title={t('dialogs.dayLog.title', { day: dayLabel })}
      // One way out, not two. Every tick already saved, so there is nothing
      // for a Cancel to undo — offering one would promise an undo that does
      // not exist.
      cancelLabel={t('dialogs.dayLog.close')}
      onCancel={onClose}
    >
      <Text style={styles.intro} accessibilityRole="text">
        {t('dialogs.dayLog.intro')}
      </Text>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {loading ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.dayLog.loading')}
        </Text>
      ) : error != null && markers.length === 0 ? (
        // The read failed. "You have no markers yet" invites the user to go
        // and create the ones they already have.
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.dayLog.readFailed')}
        </Text>
      ) : markers.length === 0 ? (
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.dayLog.noMarkers')}
        </Text>
      ) : (
        <View style={styles.list}>
          {markers.map((m) => {
            const isTicked = ticked.has(m.id);
            return (
              <Pressable
                key={m.id}
                accessible
                accessibilityRole={selectableRole('checkbox')}
                accessibilityState={{ checked: isTicked }}
                // The NAME, never the symbol: a screen reader announces an
                // emoji by whatever name it has for it, which is not what the
                // user called this.
                accessibilityLabel={m.name}
                onPress={() => void onToggle(m)}
                style={({ pressed }) => [
                  styles.row,
                  isTicked && styles.rowChecked,
                  pressed && styles.pressed,
                ]}
              >
                <Text style={styles.marker} importantForAccessibility="no">
                  {isTicked ? '☑' : '☐'}
                </Text>
                <Text style={styles.rowLabel} importantForAccessibility="no">
                  {m.symbol ? `${m.symbol} ${m.name}` : m.name}
                </Text>
              </Pressable>
            );
          })}
        </View>
      )}
    </AppDialog>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    intro: { fontSize: 15, color: c.textSecondary, marginBottom: 12 },
    hint: { fontSize: 13, color: c.textSecondary },
    error: { fontSize: 15, color: c.danger, marginBottom: 8 },
    list: { gap: 6 },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 12,
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    rowChecked: { borderColor: c.accent, backgroundColor: c.surfaceSelected },
    pressed: { backgroundColor: c.surfacePressed },
    marker: { fontSize: 18, width: 22, textAlign: 'center', color: c.textPrimary },
    rowLabel: { flex: 1, fontSize: 16, color: c.textPrimary },
  });
