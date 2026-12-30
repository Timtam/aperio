import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import {
  type MonthDay,
  type RepeatEnds,
  type RepeatShown,
  type TaskFormChange,
  type TaskRepeat,
  todayIsoKey,
  type Weekday,
} from '@aperio/shared';

import { useListFocusManager } from '../a11y/useListFocusManager';
import { useThemedStyles, type ThemeColors } from '../theme';
import { DateTimeFieldButton } from './DateTimeFieldButton';
import { MultiSelectFieldButton } from './MultiSelectFieldButton';
import { NumberField } from './NumberField';
import { SelectFieldButton } from './SelectFieldButton';

const WEEKDAYS: Weekday[] = [
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
  'sunday',
];

const END_KEYS: Record<RepeatEnds, string> = {
  never: 'dialogs.task.recurrence.end.never',
  after: 'dialogs.task.recurrence.end.count',
  on_date: 'dialogs.task.recurrence.end.until',
};

type Frequency = NonNullable<TaskRepeat['frequency']>;

/**
 * How a task repeats (DESIGN.md §9.12). What the task's list does not keep is left out: a row
 * you cannot tap is of no use on a touch screen. What the task already has stays to be read,
 * and to be changed to something else.
 */
export function TaskRecurrenceSelector({
  value,
  shown,
  onChange,
  onFrequency,
  onStep,
}: {
  value: TaskRepeat;
  shown: RepeatShown;
  onChange: (next: TaskRepeat) => void;
  onFrequency: (to: TaskRepeat['frequency']) => void;
  /** What takes other fields of it along. */
  onStep: (change: TaskFormChange) => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const update = (patch: Partial<TaskRepeat>) => onChange({ ...value, ...patch });
  const { interval } = shown;
  const keepsEnd = shown.ends.some(({ ends, kept }) => ends === value.ends && kept);
  const intervalLabel =
    value.frequency !== null
      ? t('dialogs.task.recurrence.intervalLabel', {
          unit: t(`dialogs.task.recurrence.unit.${value.frequency.toUpperCase()}`),
        })
      : '';

  return (
    <View style={styles.group}>
      <SelectFieldButton<Frequency | ''>
        label={t('dialogs.task.recurrence.label')}
        value={value.frequency ?? ''}
        options={[
          { value: '', label: t('dialogs.task.recurrence.none') },
          ...shown.frequencies
            .filter(({ frequency, kept }) => kept || frequency === value.frequency)
            .map(({ frequency }) => ({
              value: frequency,
              label: t(`dialogs.task.recurrence.${frequency}`),
            })),
        ]}
        onChange={(to) => onFrequency(to || null)}
      />

      {value.frequency !== null && (
        <>
          {/* On a day, or back into the backlog without one. */}
          <SelectFieldButton<TaskRepeat['placement']>
            label={t('dialogs.task.recurrence.placementLabel')}
            value={value.placement}
            options={[
              { value: 'schedule', label: t('dialogs.task.recurrence.placement.schedule') },
              { value: 'backlog', label: t('dialogs.task.recurrence.placement.backlog') },
            ]}
            onChange={(placement) => update({ placement })}
          />

          {/* From the day the task was for, or from the one it was done on. */}
          <SelectFieldButton<TaskRepeat['anchor']>
            label={t('dialogs.task.recurrence.anchorLabel')}
            value={value.anchor}
            options={[
              { value: 'from_date', label: t('dialogs.task.recurrence.anchor.fromDate') },
              {
                value: 'from_completion',
                label: t('dialogs.task.recurrence.anchor.fromCompletion'),
              },
            ]}
            onChange={(anchor) => update({ anchor })}
          />

          {interval && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {intervalLabel}
              </Text>
              <NumberField
                label={intervalLabel}
                value={interval.value}
                least={interval.least}
                most={interval.most}
                editable={interval.kept}
                onChange={(next) => update({ interval: next })}
              />
              {interval.least === 0 && (
                <Text style={styles.hint} accessibilityRole="text">
                  {t('dialogs.task.recurrence.backlogIntervalHint')}
                </Text>
              )}
            </View>
          )}

          {shown.weekdays?.kept && (
            <MultiSelectFieldButton<Weekday>
              label={t('dialogs.task.recurrence.weekdays')}
              values={value.weekdays}
              options={WEEKDAYS.map((day) => ({
                value: day,
                label: t(`dialogs.task.recurrence.short.${day.slice(0, 3)}`),
              }))}
              emptyLabel={t('dialogs.task.recurrence.weekdaysNone')}
              onChange={(to) => onStep({ set: 'weekdays', to })}
            />
          )}

          {shown.day_of_month?.kept && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {t('dialogs.task.recurrence.dayOfMonthLabel')}
              </Text>
              <NumberField
                label={t('dialogs.task.recurrence.dayOfMonthLabel')}
                value={value.day_of_month}
                least={1}
                most={31}
                placeholder={t('dialogs.task.recurrence.dayOfMonthPlaceholder')}
                onChange={(day_of_month) => update({ day_of_month })}
                onEmpty={() => update({ day_of_month: null })}
              />
              <Text style={styles.hint} accessibilityRole="text">
                {t('dialogs.task.recurrence.dayOfMonthHint')}
              </Text>
            </View>
          )}

          <FixedDatesEditor
            value={value.fixed_dates}
            onChange={(fixed_dates) => update({ fixed_dates })}
          />

          <SelectFieldButton<RepeatEnds>
            label={t('dialogs.task.recurrence.endLabel')}
            value={value.ends}
            options={shown.ends
              .filter(({ ends, kept }) => kept || ends === value.ends)
              .map(({ ends }) => ({ value: ends, label: t(END_KEYS[ends]) }))}
            onChange={(to) => onStep({ set: 'ends', to, today: todayIsoKey() })}
          />

          {value.ends === 'after' && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {t('dialogs.task.recurrence.countLabel')}
              </Text>
              <NumberField
                label={t('dialogs.task.recurrence.countLabel')}
                value={value.count}
                least={1}
                most={9999}
                editable={keepsEnd}
                onChange={(count) => update({ count })}
              />
            </View>
          )}

          {value.ends === 'on_date' && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {t('dialogs.task.recurrence.untilLabel')}
              </Text>
              <DateTimeFieldButton
                label={t('dialogs.task.recurrence.untilLabel')}
                mode="date"
                value={value.until ?? ''}
                disabled={!keepsEnd}
                onChange={(until) => update({ until })}
              />
            </View>
          )}
        </>
      )}
    </View>
  );
}

function FixedDatesEditor({
  value,
  onChange,
}: {
  value: MonthDay[];
  onChange: (next: MonthDay[]) => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  // Move SR focus to the new/sibling row after add/remove (RN won't on its own).
  const { registerRow, registerAdd, onAdd, onRemove } = useListFocusManager(
    value.length,
  );
  const setAt = (i: number, patch: Partial<MonthDay>) =>
    onChange(value.map((d, j) => (j === i ? { ...d, ...patch } : d)));
  const removeAt = (i: number) => {
    onRemove(i);
    onChange(value.filter((_, j) => j !== i));
  };
  const add = () => {
    onAdd();
    onChange([...value, { month: 1, day: 1 }]);
  };

  return (
    <View style={styles.field}>
      <Text style={styles.label}>
        {t('dialogs.task.recurrence.fixedDatesLabel')}
      </Text>
      {value.map((d, i) => (
        // Index key: a simple add/remove list with controlled inputs, no
        // reordering, so position is a stable identity.
        <View key={i} style={styles.fixedRow}>
          <NumberField
            ref={registerRow(i)}
            style={styles.fixedInput}
            label={t('dialogs.task.recurrence.fixedDateMonth')}
            value={d.month}
            least={1}
            most={12}
            onChange={(month) => setAt(i, { month })}
          />
          <NumberField
            style={styles.fixedInput}
            label={t('dialogs.task.recurrence.fixedDateDay')}
            value={d.day}
            least={1}
            most={31}
            onChange={(day) => setAt(i, { day })}
          />
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t('dialogs.task.recurrence.fixedDateRemove')}
            onPress={() => removeAt(i)}
            style={({ pressed }) => [styles.removeBtn, pressed && styles.pressed]}
          >
            <Text style={styles.removeBtnText} importantForAccessibility="no">
              ×
            </Text>
          </Pressable>
        </View>
      ))}
      <Pressable
        ref={registerAdd}
        accessibilityRole="button"
        accessibilityLabel={t('dialogs.task.recurrence.fixedDateAdd')}
        onPress={add}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
      >
        <Text style={styles.ghostButtonText}>
          {t('dialogs.task.recurrence.fixedDateAdd')}
        </Text>
      </Pressable>
      <Text style={styles.hint} accessibilityRole="text">
        {t('dialogs.task.recurrence.fixedDatesHint')}
      </Text>
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    group: { gap: 14 },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    fixedRow: { flexDirection: 'row', alignItems: 'center', gap: 10 },
    fixedInput: { flex: 1 },
    removeBtn: {
      paddingVertical: 10,
      paddingHorizontal: 16,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    removeBtnText: { fontSize: 20, color: c.danger, fontWeight: '700' },
    ghostButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
      alignItems: 'center',
    },
    ghostButtonText: { fontSize: 16, fontWeight: '600', color: c.link },
    pressed: { backgroundColor: c.surfacePressed },
  });
