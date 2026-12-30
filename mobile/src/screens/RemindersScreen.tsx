import { useFocusEffect } from '@react-navigation/native';
import { useCallback, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';

import { readErrorMessage, say, tapOpens, type ReminderOverview } from '@aperio/shared';

import { reminderOverview, type UpcomingReminder } from '../api/reminders';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';
import { SaidText } from '../components/SaidText';
import { showSaid } from '../a11y/said';
import { useOpenEditor } from '../state/eventEditors';

// What rings in the coming months, from the settings. The system is handed only
// the next days of it (reminders/scheduler.ts). A row opens the appointment or
// the task it is for.

const NOTHING: ReminderOverview = { reminders: [], more: false };

export default function RemindersScreen({
  navigation,
}: RootStackScreenProps<'Reminders'>) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);

  const [{ reminders, more }, setListed] = useState<ReminderOverview>(NOTHING);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setListed(await reminderOverview());
    } catch (err) {
      const message = readErrorMessage(err, t);
      // Heard on both platforms, a busy provider included (decision 272).
      showSaid(setError, message);
    } finally {
      setLoading(false);
    }
  }, [t]);

  // Refresh on every focus so a just-created event/task's reminder shows up.
  useFocusEffect(
    useCallback(() => {
      void load();
    }, [load]),
  );

  const whenLabel = useCallback(
    (iso: string): string =>
      new Date(iso).toLocaleString(i18n.language, {
        weekday: 'long',
        month: 'long',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      }),
    [i18n.language],
  );

  const rowLabel = useCallback(
    (r: UpcomingReminder): string =>
      t(r.item_kind === 'event' ? 'dialogs.reminders.eventRow' : 'dialogs.reminders.taskRow', {
        when: whenLabel(r.trigger_at),
        title: r.title,
      }),
    [t, whenLabel],
  );

  const openEditor = useOpenEditor(navigation);
  // A row opens what a tap on its notification opens (TODO A5).
  const openReminder = useCallback(
    async (r: UpcomingReminder) => {
      const opens = await tapOpens(r.tap);
      switch (opens.kind) {
        case 'event':
          openEditor({ ...opens, opens: 'row' });
          return;
        case 'task':
          navigation.navigate('TaskEditor', {
            taskId: opens.task.id,
            listId: opens.task.list_id,
          });
          return;
        case 'gone':
          AccessibilityInfo.announceForAccessibility(t('dialogs.reminders.tapNotFound'));
      }
    },
    [navigation, openEditor, t],
  );

  return (
    <ScrollView style={styles.screen} contentContainerStyle={styles.content}>
      <SaidText style={styles.count}>
        {t(more ? 'dialogs.reminders.countAndMore' : 'dialogs.reminders.count', {
          count: reminders.length,
        })}
      </SaidText>

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      {loading ? (
        <Text style={styles.muted} accessibilityLabel={t('dialogs.reminders.loading')}>
          {t('dialogs.reminders.loading')}
        </Text>
      ) : reminders.length === 0 ? (
        <Text style={styles.muted}>{t('dialogs.reminders.empty')}</Text>
      ) : (
        <View
          accessibilityRole="list"
          accessibilityLabel={t('dialogs.reminders.listLabel')}
          style={styles.list}
        >
          {reminders.map((r) => (
            <Pressable
              key={`${r.item_id}:${r.trigger_at}`}
              accessibilityRole="button"
              accessibilityLabel={rowLabel(r)}
              accessibilityHint={t('dialogs.reminders.openHint')}
              onPress={() => void openReminder(r)}
              style={({ pressed }) => [styles.row, pressed && styles.rowPressed]}
            >
              <Text style={styles.rowTitle}>{r.title}</Text>
              <Text style={styles.rowWhen}>
                {`${r.item_kind === 'event' ? t('dialogs.reminders.kindEvent') : t('dialogs.reminders.kindTask')} · ${whenLabel(r.trigger_at)}`}
              </Text>
              <Text style={styles.rowBody}>{say(r.body, t, i18n.language)}</Text>
            </Pressable>
          ))}
        </View>
      )}
    </ScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 12 },
    count: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    list: { gap: 12 },
    row: {
      gap: 2,
      padding: 16,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    rowPressed: { backgroundColor: c.surfacePressed },
    rowTitle: { fontSize: 18, fontWeight: '600', color: c.textPrimary },
    rowWhen: { fontSize: 14, color: c.textSecondary },
    rowBody: { fontSize: 14, color: c.textLabel },
    muted: { fontSize: 15, color: c.textSecondary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
