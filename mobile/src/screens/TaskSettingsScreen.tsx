import { useTranslation } from 'react-i18next';
import { Pressable, ScrollView, StyleSheet, Switch, Text, View } from 'react-native';
import {
  dayStartKey,
  settingChoices,
  type CarryOverDefault,
  type CheckoffMode,
} from '@aperio/shared';

import { RadioGroup } from '../components/RadioGroup';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';
import { useSayWhatWasBrought, useSetSetting, useSettings } from '../state/useSettings';

// Tasks settings — what holds for the tasks of every list (the mobile twin of the
// desktop TasksPanel; what one list has of its own is set in its editor). Each
// control carries the desktop's hint text.
// Screen-reader-first: the radio group is one focus stop per option; each switch
// row is a single switch node (role + checked + label on the Pressable, the
// visual Switch hidden + non-interactive), with its hint as the next element.

/** One accessible switch row: the Pressable owns role/checked/label/tap; the
 *  inner Switch is the visual indicator only (hidden from SR, tap routed to the
 *  Pressable). Matches the EventEditorModal all-day-switch pattern. */
function SwitchRow({
  label,
  value,
  onToggle,
}: {
  label: string;
  value: boolean;
  onToggle: () => void;
}) {
  const styles = useThemedStyles(makeStyles);
  const { colors } = useTheme();
  return (
    <Pressable
      accessibilityRole="switch"
      accessibilityState={{ checked: value }}
      accessibilityLabel={label}
      onPress={onToggle}
      style={({ pressed }) => [styles.switchRow, pressed && styles.pressed]}
    >
      <Text style={styles.switchLabel} importantForAccessibility="no">
        {label}
      </Text>
      <View pointerEvents="none">
        <Switch
          value={value}
          trackColor={{ false: colors.border, true: colors.accent }}
          importantForAccessibility="no"
          accessibilityElementsHidden
        />
      </View>
    </Pressable>
  );
}

export default function TaskSettingsScreen() {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const settings = useSettings();
  const set = useSetSetting();
  useSayWhatWasBrought();
  const choices = settingChoices(settings);

  return (
    <ScrollView
      style={styles.screen}
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
    >
      <View style={styles.section}>
        <RadioGroup<CheckoffMode>
          label={t('dialogs.tasks.checkoffMode.heading')}
          labelAsHeading
          value={settings.checkoffMode}
          options={[
            { value: 'toggle', label: t('dialogs.tasks.checkoffMode.options.toggle') },
            { value: 'cycle', label: t('dialogs.tasks.checkoffMode.options.cycle') },
          ]}
          onChange={(to) => set({ set: 'checkoffMode', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.checkoffMode.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.statusCoupling.heading')}
        </Text>
        <SwitchRow
          label={t('dialogs.tasks.statusCoupling.label')}
          value={settings.cascadeEnabled}
          onToggle={() => set({ set: 'cascadeEnabled', to: !settings.cascadeEnabled })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.statusCoupling.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.autoDate.heading')}
        </Text>
        <SwitchRow
          label={t('dialogs.tasks.autoDate.label')}
          value={settings.autoDate}
          onToggle={() => set({ set: 'autoDate', to: !settings.autoDate })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.autoDate.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.autoSelfAssign.heading')}
        </Text>
        <SwitchRow
          label={t('dialogs.tasks.autoSelfAssign.label')}
          value={settings.autoSelfAssign}
          onToggle={() => set({ set: 'autoSelfAssign', to: !settings.autoSelfAssign })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.autoSelfAssign.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.twoLevelPriority.heading')}
        </Text>
        <SwitchRow
          label={t('dialogs.tasks.twoLevelPriority.label')}
          value={settings.priorityScale === 'two'}
          onToggle={() =>
            set({
              set: 'priorityScale',
              to: settings.priorityScale === 'two' ? 'three' : 'two',
            })
          }
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.twoLevelPriority.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.visualEffortSizing.heading')}
        </Text>
        <SwitchRow
          label={t('dialogs.tasks.visualEffortSizing.label')}
          value={settings.visualEffortSizing}
          onToggle={() => set({ set: 'visualEffortSizing', to: !settings.visualEffortSizing })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.visualEffortSizing.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.showHiddenTaskListTargets.heading')}
        </Text>
        <SwitchRow
          label={t('dialogs.tasks.showHiddenTaskListTargets.label')}
          value={settings.showHiddenTaskListTargets}
          onToggle={() =>
            set({ set: 'showHiddenTaskListTargets', to: !settings.showHiddenTaskListTargets })
          }
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.showHiddenTaskListTargets.hint')}
        </Text>
      </View>

      {/* Day-start reminders. Three independent switches + the shared
          "X days before" lead time, which the day start reads
          (`cal_core::day_start`). */}
      <View style={styles.section}>
        <Text style={styles.heading} accessibilityRole="header">
          {t('dialogs.tasks.reminders.heading')}
        </Text>
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.reminders.hint')}
        </Text>

        <SwitchRow
          label={t('dialogs.tasks.reminders.untimedToday.label')}
          value={settings.remindUntimedToday}
          onToggle={() => set({ set: 'remindUntimedToday', to: !settings.remindUntimedToday })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.reminders.untimedToday.hint')}
        </Text>

        <SwitchRow
          label={t('dialogs.tasks.reminders.deadlineArrived.label')}
          value={settings.remindDeadlineArrived}
          onToggle={() =>
            set({ set: 'remindDeadlineArrived', to: !settings.remindDeadlineArrived })
          }
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.reminders.deadlineArrived.hint')}
        </Text>

        <SwitchRow
          label={t('dialogs.tasks.reminders.deadlineCountdown.label')}
          value={settings.remindDeadlineCountdown}
          onToggle={() =>
            set({ set: 'remindDeadlineCountdown', to: !settings.remindDeadlineCountdown })
          }
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.reminders.deadlineCountdown.hint')}
        </Text>

        <RadioGroup<number>
          label={t('dialogs.tasks.reminders.countdownDays.label')}
          labelAsHeading
          value={settings.deadlineCountdownDays}
          options={choices.countdownDays.map((days) => ({
            value: days,
            label: t('dialogs.tasks.reminders.countdownDays.option', { count: days }),
          }))}
          onChange={(to) => set({ set: 'deadlineCountdownDays', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.reminders.countdownDays.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <RadioGroup<CarryOverDefault>
          label={t('dialogs.tasks.carryOverDefault.heading')}
          labelAsHeading
          value={settings.carryOverDefault}
          options={[
            { value: 'ask', label: t('dialogs.tasks.carryOverDefault.options.ask') },
            { value: 'today', label: t('dialogs.tasks.carryOverDefault.options.today') },
            { value: 'backlog', label: t('dialogs.tasks.carryOverDefault.options.backlog') },
          ]}
          onChange={(to) => set({ set: 'carryOverDefault', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.carryOverDefault.hint')}
        </Text>
      </View>

      <View style={styles.section}>
        <RadioGroup<string>
          label={t('dialogs.tasks.dayStartTrigger.heading')}
          labelAsHeading
          value={settings.dayStartTrigger}
          options={choices.dayStartTriggers.map((at) => ({
            value: at,
            label: t(dayStartKey(at)),
          }))}
          onChange={(to) => set({ set: 'dayStartTrigger', to })}
        />
        <Text style={styles.hint} accessibilityRole="text">
          {t('dialogs.tasks.dayStartTrigger.hint')}
        </Text>
      </View>
    </ScrollView>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    screen: { flex: 1, backgroundColor: c.background },
    content: { padding: 16, gap: 24 },
    section: { gap: 8 },
    heading: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 14, color: c.textSecondary, lineHeight: 20 },
    switchRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 12,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    switchLabel: { flex: 1, fontSize: 16, color: c.textPrimary },
    pressed: { opacity: 0.7 },
  });
