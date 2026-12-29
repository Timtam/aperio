import { useCallback, useEffect, useRef, useState } from 'react';
import { dayOffers, parseDayKey } from '@aperio/shared';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  findNodeHandle,
  Pressable,
  StyleSheet,
  Text,
  View,
  type ViewInstance,
} from 'react-native';

import type { Task, TaskChange } from '@aperio/shared';

import { getTaskById } from '../api/client';
import { DateTimeFieldButton } from '../components/DateTimeFieldButton';
import { FormScrollView } from '../components/FormScrollView';
import { CloseOnlyNotice } from '../components/CloseOnlyNotice';
import { useCancelHeader } from '../components/useCancelHeader';
import { formatFullDay } from '../intl/dateFormat';
import { formatLocalDate } from '../intl/dateTimeField';
import { useTaskStore } from '../state/taskStoreContext';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import type { RootStackScreenProps } from '../navigation/types';
import { useThemedStyles, type ThemeColors } from '../theme';
import { useSettings } from '../state/useSettings';
import { useTaskActions } from '../state/useTaskActions';

// Plan-from-backlog quick scheduler — the RN twin of the desktop PlanTaskDialog
// (DESIGN.md §9.3). Picks a scheduled day three ways: quick presets (the days the
// core offers by name), a custom YYYY-MM-DD field, or "back to backlog". What
// each makes of the task is the core's (`cal_core::task_change`).

const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

/** True when a date string is malformed in shape OR calendar value. Mirrors the
 *  QuickAdd/TaskEditor guard so the user gets a localized message, not a raw
 *  bridge error. */
function dateInvalid(date: string): boolean {
  const d = date.trim();
  if (!DATE_RE.test(d)) return true;
  const [y, m, day] = d.split('-').map(Number);
  const probe = new Date(y, m - 1, day);
  return probe.getFullYear() !== y || probe.getMonth() !== m - 1 || probe.getDate() !== day;
}

export default function PlanTaskModal({ route, navigation }: RootStackScreenProps<'PlanTask'>) {
  const { taskId, listId } = route.params;
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { invalidateData } = useTaskStore();
  const { change } = useTaskActions();
  // What the screen says in place of the form once a save landed in part:
  // saving again would write twice what stands (273).
  const { notice, showNotice } = useCloseOnlyNotice();
  const closeNotice = useCallback(() => navigation.goBack(), [navigation]);
  useCancelHeader(navigation, 'mobile.cancel', {
    close: notice != null ? closeNotice : undefined,
  });

  const [task, setTask] = useState<Task | null>(null);
  // Preload the custom field with the task's current scheduled date so
  // editing-after-planning is one keypress less work (desktop parity).
  const [customDate, setCustomDate] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const todayRef = useRef<ViewInstance | null>(null);

  // Load the task fresh, then drive SR focus onto the Today preset — the most
  // frequently-used action (desktop auto-focuses it).
  useEffect(() => {
    let cancelled = false;
    void getTaskById(taskId, listId).then((loaded) => {
      if (cancelled) return;
      if (!loaded) {
        setError(t('mobile.taskMissing'));
        AccessibilityInfo.announceForAccessibility(t('mobile.taskMissing'));
        return;
      }
      setTask(loaded);
      // Seed the custom-date picker with the task's day, or today if it's still
      // in the backlog — the native picker always shows a concrete date.
      setCustomDate(loaded.scheduled_date ?? formatLocalDate(new Date()));
      const tag = findNodeHandle(todayRef.current);
      if (tag != null) AccessibilityInfo.setAccessibilityFocus(tag);
    });
    return () => {
      cancelled = true;
    };
  }, [taskId, listId, t]);

  // Any dismissal refetches the tasks (the desktop DialogState.close behaviour).
  useEffect(() => () => invalidateData(), [invalidateData]);

  const fmtDate = useCallback(
    (iso: string): string => {
      const day = parseDayKey(iso);
      return day === null ? iso : formatFullDay(day, i18n.language);
    },
    [i18n.language],
  );

  const commit = useCallback(
    async (choice: TaskChange) => {
      if (!task) return;
      setSubmitting(true);
      setError(null);
      const { said, stands } = await change(task, choice);
      setSubmitting(false);
      // It landed without all of it (273): said in place of the form, which
      // only closes.
      if (stands === 'partly') {
        showNotice(said);
        return;
      }
      AccessibilityInfo.announceForAccessibility(said);
      if (stands === 'nothing') setError(said);
      else navigation.goBack();
    },
    [task, change, navigation, showNotice],
  );

  const applyCustom = useCallback(() => {
    if (dateInvalid(customDate)) {
      const message = t('dialogs.plan.customDateRequired');
      setError(message);
      AccessibilityInfo.announceForAccessibility(message);
      return;
    }
    void commit({ change: 'plan', day: customDate.trim() });
  }, [commit, customDate, t]);

  const { weekStartsOn } = useSettings();
  const presets = dayOffers(weekStartsOn).map(({ name, day }, at) => ({
    key: name,
    iso: day,
    label: t(`dialogs.quickDate.${name}`, { date: fmtDate(day) }),
    ref: at === 0 ? todayRef : undefined,
  }));

  if (notice != null) {
    return <CloseOnlyNotice title={t('mobile.plan')} sentence={notice} onClose={closeNotice} />;
  }

  return (
    <FormScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      accessibilityViewIsModal
    >
      {task != null && (
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.plan.title', { title: task.title })}
        </Text>
      )}
      <Text style={styles.hint} accessibilityRole="text">
        {t('dialogs.plan.hint')}
      </Text>
      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}

      <View style={styles.field}>
        <Text style={styles.legend} accessibilityRole="header">
          {t('dialogs.plan.quickPresets')}
        </Text>
        {presets.map((p) => (
          <Pressable
            key={p.key}
            ref={p.ref}
            accessibilityRole="button"
            accessibilityLabel={p.label}
            accessibilityState={{ disabled: submitting }}
            disabled={submitting}
            onPress={() => void commit({ change: 'plan', day: p.iso })}
            style={({ pressed }) => [
              styles.button,
              pressed && styles.buttonPressed,
              submitting && styles.buttonDisabled,
            ]}
          >
            <Text style={styles.buttonText}>{p.label}</Text>
          </Pressable>
        ))}
      </View>

      <View style={styles.field}>
        {/* The visible legend is folded into the field button's a11y label —
            one swipe stop; the button opens the picker in a dialog (the inline
            compact picker never joined the VoiceOver swipe order). */}
        <Text
          style={styles.legend}
          accessibilityElementsHidden
          importantForAccessibility="no"
        >
          {t('dialogs.plan.customDate')}
        </Text>
        <DateTimeFieldButton
          label={t('dialogs.plan.customDate')}
          mode="date"
          value={customDate}
          onChange={setCustomDate}
        />
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.plan.applyCustom')}
          accessibilityState={{ disabled: submitting }}
          disabled={submitting}
          onPress={applyCustom}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
        >
          <Text style={styles.ghostButtonText}>{t('dialogs.plan.applyCustom')}</Text>
        </Pressable>
      </View>

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.plan.backToBacklog')}
        accessibilityState={{ disabled: submitting }}
        disabled={submitting}
        onPress={() => void commit({ change: 'to_backlog' })}
        style={({ pressed }) => [styles.secondaryButton, pressed && styles.ghostPressed]}
      >
        <Text style={styles.secondaryButtonText}>{t('dialogs.plan.backToBacklog')}</Text>
      </Pressable>

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.plan.cancel')}
        onPress={() => navigation.goBack()}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.ghostPressed]}
      >
        <Text style={styles.ghostButtonText}>{t('dialogs.plan.cancel')}</Text>
      </Pressable>
    </FormScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 20, gap: 16 },
    heading: { fontSize: 20, fontWeight: '700', color: c.textPrimary },
    hint: { fontSize: 14, color: c.textSecondary },
    field: { gap: 10 },
    legend: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    button: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    buttonPressed: { backgroundColor: c.accentPressed },
    buttonDisabled: { opacity: 0.5 },
    buttonText: { fontSize: 17, fontWeight: '700', color: c.textOnAccent },
    ghostButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostPressed: { backgroundColor: c.surfacePressed },
    ghostButtonText: { fontSize: 17, fontWeight: '600', color: c.link },
    secondaryButton: {
      paddingVertical: 14,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
      alignItems: 'center',
    },
    secondaryButtonText: { fontSize: 16, fontWeight: '600', color: c.textPrimary },
    error: { fontSize: 15, fontWeight: '600', color: c.danger },
  });
