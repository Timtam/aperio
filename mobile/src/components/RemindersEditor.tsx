import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import {
  remindersShown,
  remindersWith,
  say,
  type Message,
  type PlacedReminder,
  type ReminderDistance,
  type ReminderRow,
  type ReminderRowChange,
  type ReminderRowKind,
  type RemindersChange,
  type RemindersOf,
  type ReminderTime,
  type ReminderUnit,
} from '@aperio/shared';

import { sayAfterFocusMoveEverywhere } from '../a11y/said';
import { useListFocusManager, type RowRefCallback } from '../a11y/useListFocusManager';
import { useThemedStyles, type ThemeColors } from '../theme';
import { DateTimeFieldButton } from './DateTimeFieldButton';
import { NumberField } from './NumberField';
import type { RadioOption } from './RadioGroup';
import { ReadOnlyField } from './ReadOnlyField';
import { SelectFieldButton } from './SelectFieldButton';

const UNITS: readonly ReminderUnit[] = ['minutes', 'hours', 'days'];

const MINUTES: Record<ReminderUnit, number> = { minutes: 1, hours: 60, days: 24 * 60 };

const inMinutes = ({ count, unit }: ReminderDistance) => count * MINUTES[unit];

/**
 * The reminders of an event, a task or a calendar. What a row may be and what a change makes
 * of it is the core's (`shared/reminders.ts`); whoever shows this keeps them. Mirrors the
 * desktop, but for the sound of a single one, which only the desktop has.
 */
export function RemindersEditor({
  value,
  onChange,
  of,
}: {
  value: readonly PlacedReminder[];
  onChange: (next: PlacedReminder[]) => void;
  /** Whose they are, which decides what a row offers. */
  of: RemindersOf;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const words = (message: Message) => say(message, t, i18n.language);
  /** How many rows went. Those left are made anew then: each keeps what is typed into it,
   *  and moves up into the place of another. */
  const [gone, setGone] = useState(0);
  const { never, brought, rows, hint } = remindersShown(value, of);
  const { registerRow, registerAdd, onAdd, onRemove } = useListFocusManager(rows.length);
  const change = (next: RemindersChange) => onChange(remindersWith(value, of, next));

  const remove = (at: number, index: number) => {
    onRemove(index);
    setGone((count) => count + 1);
    change({ do: 'remove', at });
    sayAfterFocusMoveEverywhere(t('reminders.removed', { n: index + 1 }));
  };

  return (
    <View style={styles.field}>
      <Text style={styles.label}>{t('reminders.label')}</Text>
      {brought.map((phrase, i) => (
        <ReadOnlyField
          key={`brought-${i}`}
          label={t('reminders.fromCalendarLabel', { n: i + 1 })}
          value={words(phrase)}
        />
      ))}
      {never && (
        <Text style={styles.hint} accessibilityRole="text">
          {words(never)}
        </Text>
      )}
      {!never && rows.length + brought.length === 0 && (
        <Text style={styles.hint} accessibilityRole="text">
          {t('reminders.empty')}
        </Text>
      )}
      {rows.map((row, i) => (
        <ReminderFields
          key={`${gone}-${i}`}
          row={row}
          name={t('reminders.rowLabel', { n: i + 1 })}
          words={words}
          rowRef={registerRow(i)}
          onChange={(next) => change({ do: 'set', at: row.at, change: next })}
          removeLabel={t('reminders.removeAria', { n: i + 1 })}
          onRemove={() => remove(row.at, i)}
        />
      ))}
      {!never && (
        <Pressable
          ref={registerAdd}
          accessibilityRole="button"
          accessibilityLabel={t('reminders.add')}
          onPress={() => {
            onAdd();
            change({ do: 'add' });
          }}
          style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
        >
          <Text style={styles.ghostButtonText}>{t('reminders.add')}</Text>
        </Pressable>
      )}
      {hint && (
        <Text style={styles.hint} accessibilityRole="text">
          {words(hint)}
        </Text>
      )}
    </View>
  );
}

/** Choosing what is chosen already changes nothing, as in a select of the desktop: rows nobody
 *  touched go on following their calendar. */
function RowPicker<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: RadioOption<T>[];
  onChange: (value: T) => void;
}) {
  return (
    <SelectFieldButton<T>
      label={label}
      value={value}
      options={options}
      onChange={(to) => {
        if (to !== value) onChange(to);
      }}
    />
  );
}

interface FieldsProps {
  /** „Erinnerung 1“: the phone has no groups, so each field to type in says whose it is. */
  name: string;
  onChange: (change: ReminderRowChange) => void;
}

function ReminderFields({
  row,
  name,
  words,
  rowRef,
  onChange,
  removeLabel,
  onRemove,
}: FieldsProps & {
  row: ReminderRow;
  words: (message: Message) => string;
  rowRef: RowRefCallback;
  removeLabel: string;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { kind, kinds, distance, days, time, moment, hint, place } = row;
  const isOnDay = kind === 'on_the_day' || kind === 'days_before' || kind === 'days_after';

  return (
    <View style={styles.row}>
      <Text ref={rowRef} style={styles.rowLabel} accessibilityRole="text">
        {name}
      </Text>

      <RowPicker<ReminderRowKind>
        label={t('reminders.kindLabel')}
        value={kind}
        options={kinds.map((offered) => ({ value: offered.kind, label: words(offered.label) }))}
        onChange={(to) => onChange({ set: 'kind', to })}
      />

      {distance && <DistanceFields name={name} distance={distance} onChange={onChange} />}
      {/* Another kind starts them afresh. */}
      {isOnDay && <DayFields key={kind} name={name} days={days} time={time} onChange={onChange} />}
      {moment !== null && <MomentFields name={name} moment={moment} onChange={onChange} />}

      {hint && (
        <Text style={styles.hint} accessibilityRole="text">
          {words(hint)}
        </Text>
      )}

      {place && (
        <RowPicker<'local' | 'attach'>
          label={t('reminders.placement.label')}
          value={place.is_attached ? 'attach' : 'local'}
          options={[
            { value: 'local', label: t('reminders.placement.local') },
            { value: 'attach', label: words(place.attached) },
          ]}
          onChange={(to) => onChange({ set: 'attached', to: to === 'attach' })}
        />
      )}

      <Pressable
        accessibilityRole="button"
        accessibilityLabel={removeLabel}
        onPress={onRemove}
        style={({ pressed }) => [styles.ghostButton, pressed && styles.pressed]}
      >
        <Text style={styles.ghostButtonText}>{t('reminders.remove')}</Text>
      </Pressable>
    </View>
  );
}

/** How many minutes, hours or days before or after. */
function DistanceFields({
  name,
  distance,
  onChange,
}: FieldsProps & { distance: ReminderDistance }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  /** As it was typed, until the field is left: 120 minutes read as two hours only then. The
   *  number changed under the cursor otherwise, and the next digit made another one of it.
   *  Another kind can make it another distance without the field being left. */
  const [typed, setTyped] = useState<ReminderDistance | null>(null);
  const isAsTyped = typed !== null && inMinutes(typed) === inMinutes(distance);
  const { count, unit } = isAsTyped ? typed : distance;

  return (
    <View style={styles.fields}>
      <View style={styles.field}>
        <Text style={styles.label} aria-hidden>
          {t('reminders.amountLabel')}
        </Text>
        <NumberField
          label={`${name} – ${t('reminders.amountLabel')}`}
          value={count}
          least={1}
          most={9999}
          onChange={(next) => {
            const to = { count: next, unit };
            setTyped(to);
            onChange({ set: 'distance', to });
          }}
          onBlur={() => setTyped(null)}
        />
      </View>
      <RowPicker<ReminderUnit>
        label={t('reminders.unitLabel')}
        value={unit}
        options={UNITS.map((offered) => ({
          value: offered,
          label: t(`reminders.unit.${offered}`),
        }))}
        onChange={(to) => {
          // The number may still have the keyboard.
          setTyped(null);
          onChange({ set: 'distance', to: { count, unit: to } });
        }}
      />
    </View>
  );
}

/** How many days from the day itself, and at what time of the day. */
function DayFields({
  name,
  days,
  time,
  onChange,
}: FieldsProps & { days: number | null; time: ReminderTime | null }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  /** What was chosen here stays for as long as the row does, or the button that has the
   *  screen reader's focus would go: midnight is the whole day, and on the day itself
   *  nothing asks for a time any more where only the start of the day is offered. */
  const [held, setHeld] = useState<'own' | 'day_start' | null>(null);
  const isOwn = time?.own != null || held === 'own';

  return (
    <View style={styles.fields}>
      {days !== null && (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>
            {t('reminders.daysLabel')}
          </Text>
          <NumberField
            label={`${name} – ${t('reminders.daysLabel')}`}
            value={days}
            least={1}
            most={999}
            onChange={(to) => onChange({ set: 'days', to })}
          />
        </View>
      )}
      {(time !== null || held !== null) && (
        <RowPicker<'day_start' | 'clock'>
          label={t('reminders.timeLabel')}
          value={isOwn ? 'clock' : 'day_start'}
          options={[
            { value: 'day_start', label: t('reminders.time.dayStart') },
            { value: 'clock', label: t('reminders.time.clock') },
          ]}
          onChange={(to) => {
            setHeld(to === 'clock' ? 'own' : 'day_start');
            onChange({ set: 'has_time', to: to === 'clock' });
          }}
        />
      )}
      {isOwn && (
        <View style={styles.field}>
          <Text style={styles.label} aria-hidden>
            {t('reminders.clockLabel')}
          </Text>
          <DateTimeFieldButton
            mode="time"
            label={`${name} – ${t('reminders.clockLabel')}`}
            value={time?.own ?? '00:00'}
            onChange={(to) => {
              setHeld('own');
              onChange({ set: 'time', to });
            }}
          />
        </View>
      )}
    </View>
  );
}

function MomentFields({ name, moment, onChange }: FieldsProps & { moment: string }) {
  const { t } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const day = moment.slice(0, 10);
  const time = moment.slice(11, 16);
  const label = (part: 'date' | 'time') =>
    `${name} – ${t(`dialogs.task.fields.scheduled.${part}`)}`;

  return (
    <View style={styles.field}>
      <Text style={styles.label} aria-hidden>
        {t('reminders.absoluteAtLabel')}
      </Text>
      <DateTimeFieldButton
        mode="date"
        label={label('date')}
        value={day}
        onChange={(to) => onChange({ set: 'moment', to: `${to}T${time}:00` })}
      />
      <DateTimeFieldButton
        mode="time"
        label={label('time')}
        value={time}
        onChange={(to) => onChange({ set: 'moment', to: `${day}T${to}:00` })}
      />
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 13, color: c.textSecondary },
    row: {
      gap: 10,
      padding: 12,
      borderRadius: 12,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    rowLabel: { fontSize: 14, fontWeight: '700', color: c.textPrimary },
    fields: { gap: 10 },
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
