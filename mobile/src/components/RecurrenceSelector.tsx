import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { StyleSheet, Text, View } from 'react-native';

import { eventRepeatShown, repeatGiven, repeatsOfRules, say } from '@aperio/shared';
import type {
  EventRepeat,
  EventRepeatChange,
  RepeatEndClock,
  RepeatEnds,
  RepeatTakes,
  Sentence,
  Weekday,
} from '@aperio/shared';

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
  never: 'dialogs.event.recurrence.end.never',
  after: 'dialogs.event.recurrence.end.count',
  on_date: 'dialogs.event.recurrence.end.until',
};

export interface RecurrenceSelectorProps {
  /** The rule, without "RRULE:". None where the event does not repeat. */
  value: string | null;
  onChange: (rrule: string | null) => void;
  /** The day the series starts on, `YYYY-MM-DD` as the form holds it. */
  startDay?: string;
  /** What its calendar keeps. What it does not is left out, but for what the rule has. */
  capabilities?: RepeatTakes;
  /** For a stored series: the clock its end is read and written on
   *  (DESIGN-series-time-zone.md, stage 12, part 3). */
  endClock?: RepeatEndClock | null;
  /** The name of that clock for the label of the end, where it is not that of this device. */
  clockName?: string | null;
}

/** How an event repeats (DESIGN-core-frontends.md §3.40). */
export function RecurrenceSelector({
  value,
  onChange,
  startDay,
  capabilities,
  endClock = null,
  clockName,
}: RecurrenceSelectorProps) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [repeats] = useState(repeatsOfRules);
  const given = useMemo(
    () => repeatGiven(startDay, endClock, capabilities),
    [startDay, endClock, capabilities],
  );
  const repeat = repeats.of(value, endClock);
  const shown = useMemo(() => eventRepeatShown(repeat, given), [repeat, given]);
  const change = (to: EventRepeatChange) => onChange(repeats.with(repeat, to, given));
  // A field that locks once it reads 1 locks when it is left: locked while
  // someone types, it would take the keyboard away under them.
  const [isInInterval, setIsInInterval] = useState(false);
  const { interval } = shown;
  const intervalLabel =
    repeat.frequency !== null
      ? t('dialogs.event.recurrence.intervalLabel', {
          unit: t(`dialogs.event.recurrence.unit.${repeat.frequency.toUpperCase()}`),
        })
      : '';
  const untilLabel = clockName
    ? t('dialogs.event.recurrence.untilLabelWithClock', { clock: clockName })
    : t('dialogs.event.recurrence.untilLabel');
  const hint = (note: Sentence | null) =>
    note && <Text style={styles.hint}>{say([note], t, i18n.language)}</Text>;

  return (
    <View style={styles.group}>
      <SelectFieldButton<NonNullable<EventRepeat['frequency']> | ''>
        label={t('dialogs.event.recurrence.label')}
        value={repeat.frequency ?? ''}
        options={[
          { value: '', label: t('dialogs.event.recurrence.none') },
          ...shown.frequencies
            .filter(({ frequency, kept }) => kept || frequency === repeat.frequency)
            .map(({ frequency }) => ({
              value: frequency,
              label: t(`dialogs.event.recurrence.${frequency}`),
            })),
        ]}
        onChange={(to) => change({ change: 'frequency', to: to || null })}
      />

      {repeat.frequency !== null && (
        <>
          {interval && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {intervalLabel}
              </Text>
              <NumberField
                label={intervalLabel}
                value={repeat.interval}
                least={1}
                most={interval.most}
                editable={interval.is_open || isInInterval}
                onFocus={() => setIsInInterval(true)}
                onBlur={() => setIsInInterval(false)}
                onChange={(to) => change({ change: 'interval', to })}
              />
              {hint(interval.note)}
            </View>
          )}

          {shown.weekdays?.kept && (
            <MultiSelectFieldButton<Weekday>
              label={t('dialogs.event.recurrence.weekdays')}
              values={repeat.weekdays}
              options={WEEKDAYS.map((day) => ({
                value: day,
                label: t(`dialogs.event.recurrence.short.${day.slice(0, 3)}`),
              }))}
              emptyLabel={t('dialogs.event.recurrence.weekdaysNone')}
              onChange={(to) => change({ change: 'weekdays', to })}
            />
          )}

          {shown.days.length > 0 && (
            <SelectFieldButton<string>
              label={t('dialogs.event.recurrence.by.label')}
              value={String(shown.days.findIndex((day) => day.is_chosen))}
              options={shown.days
                .map((day, at) => ({ ...day, value: String(at) }))
                .filter((day) => day.kept || day.is_chosen)
                .map((day) => ({ value: day.value, label: say(day.words, t, i18n.language) }))}
              onChange={(at) => change({ change: 'day', to: shown.days[Number(at)]!.day })}
            />
          )}
          {hint(shown.days_note)}

          <SelectFieldButton<RepeatEnds>
            label={t('dialogs.event.recurrence.endLabel')}
            value={repeat.ends}
            options={shown.ends
              .filter(({ ends, kept }) => kept || ends === repeat.ends)
              .map(({ ends }) => ({ value: ends, label: t(END_KEYS[ends]) }))}
            onChange={(to) => change({ change: 'ends', to })}
          />

          {repeat.ends === 'after' && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {t('dialogs.event.recurrence.countLabel')}
              </Text>
              <NumberField
                label={t('dialogs.event.recurrence.countLabel')}
                value={repeat.count}
                least={1}
                most={9999}
                onChange={(to) => change({ change: 'count', to })}
              />
            </View>
          )}

          {repeat.ends === 'on_date' && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {untilLabel}
              </Text>
              <DateTimeFieldButton
                label={untilLabel}
                mode="date"
                value={repeat.until ?? ''}
                onChange={(to) => change({ change: 'until', to })}
              />
            </View>
          )}
        </>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    group: { gap: 14 },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 15, color: c.textSecondary },
  });
