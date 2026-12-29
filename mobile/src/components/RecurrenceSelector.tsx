import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { DEFAULT_RECURRENCE_CAPABILITIES } from '@aperio/shared';
import { AccessibilityInfo, StyleSheet, Text, TextInput, View } from 'react-native';

import {
  buildRRule,
  dayParts,
  deriveMonthlyOptions,
  freqSupported,
  intervalField,
  localDateKey,
  parseRRule,
  recurrenceStartDate,
  repeatDaySupported,
  resolveAgainstDay,
  UntilNotSpelledError,
  withEndMode,
  withFreq,
} from '@aperio/shared';
import type {
  EndMode,
  FieldEndFacts,
  Freq,
  MonthlyOption,
  ParsedRule,
  RecurrenceCapabilities,
} from '@aperio/shared';

import { useThemedStyles, type ThemeColors } from '../theme';
import { DateTimeFieldButton } from './DateTimeFieldButton';
import { MultiSelectFieldButton } from './MultiSelectFieldButton';
import { SelectFieldButton } from './SelectFieldButton';

// Mobile EVENT recurrence editor — a faithful RN port of the desktop
// RecurrenceSelector. The RRULE parse/build logic is shared (@aperio/shared
// rrule.ts); the value model is the raw RRULE body string (what
// cal_core::EventRecurrence keeps in `rrule`), `null` = non-recurring.
// <select> → collapsed picker, <input type=number> → numeric TextInput, weekday
// checkboxes → a collapsed weekday multi-select, <input type=date> → the
// editor's own date button (DateTimeFieldButton), as for the start.
//
// Capability gating: `capabilities` (the owning calendar's recurrence caps,
// stamped by the Host from the adapter's plugin manifest) FILTERS options the
// backend can't store — an unsupported frequency / interval / weekday picker /
// monthly mode / end-mode is dropped from the picker rather than offered then
// silently lost on save. (The desktop greys them out; on mobile, hiding keeps a
// screen-reader pass short.) Absent → full RFC-5545 (DEFAULT_RECURRENCE_CAPABILITIES).

const WEEKDAYS: { rrule: string; key: string }[] = [
  { rrule: 'MO', key: 'mon' },
  { rrule: 'TU', key: 'tue' },
  { rrule: 'WE', key: 'wed' },
  { rrule: 'TH', key: 'thu' },
  { rrule: 'FR', key: 'fri' },
  { rrule: 'SA', key: 'sat' },
  { rrule: 'SU', key: 'sun' },
];

/** Parse an integer from a text field, clamped to [min, max]; empty/NaN → min. */
function clampInt(raw: string, min: number, max: number): number {
  const n = Math.trunc(Number(raw));
  if (!Number.isFinite(n)) return min;
  return Math.min(max, Math.max(min, n));
}

export function RecurrenceSelector({
  value,
  onChange,
  startDay: startDayProp,
  capabilities,
  endFacts,
  clockName,
}: {
  value: string | null;
  onChange: (rrule: string | null) => void;
  /** The day the series starts on, `YYYY-MM-DD` as the form holds it — drives
   *  the derived monthly/yearly options + defaults, read off the key by the
   *  core (`cal_core::day_parts`). Today when omitted or not a day. */
  startDay?: string;
  /** The owning calendar's recurrence capabilities; absent → full RFC-5545. */
  capabilities?: RecurrenceCapabilities;
  /** For a STORED series' rule only: the facts its end field reads and writes
   *  its day on, the series' zone as it is saved (DESIGN-series-time-zone.md,
   *  stage 12, part 3). Absent, a typed end stays the day it names,
   *  `{D}T235959Z`, which the save spells (`settled_end`). Mirrors the desktop. */
  endFacts?: FieldEndFacts | null;
  /** The name of the clock the end field reads its day on, the series' zone
   *  as it is saved (`seriesEndClockName`), for its label; `null` where it is
   *  the device's own. It may differ from the other fields' clock. */
  clockName?: string | null;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const caps = capabilities ?? DEFAULT_RECURRENCE_CAPABILITIES;
  // The day the derived options come from: the form's, or today where it has
  // none yet (a key the core refuses falls back too). The Date is for naming
  // the month only.
  const startDay = useMemo(
    () =>
      startDayProp && dayParts(startDayProp) !== null
        ? startDayProp
        : localDateKey(new Date()),
    [startDayProp],
  );
  const startDate = useMemo(() => recurrenceStartDate(startDay), [startDay]);
  const parsed = useMemo(() => parseRRule(value, endFacts ?? undefined), [value, endFacts]);
  // With concrete values for the monthly/yearly controls.
  const rule = useMemo(() => resolveAgainstDay(parsed, startDay), [parsed, startDay]);

  // A typed end the core gave no spelling for on the series' facts is not
  // written (D6): the field keeps the end it had and says why, aloud too.
  const [untilRefused, setUntilRefused] = useState(false);
  /** The rule it wrote, `undefined` where it wrote none. */
  const update = (next: ParsedRule): string | null | undefined => {
    let built: string | null;
    try {
      built = buildRRule(next, endFacts ?? undefined);
    } catch (e) {
      if (e instanceof UntilNotSpelledError) {
        setUntilRefused(true);
        AccessibilityInfo.announceForAccessibility(t('dialogs.event.recurrence.untilUnavailable'));
        return undefined;
      }
      throw e;
    }
    setUntilRefused(false);
    onChange(built);
    return built;
  };

  // As on the desktop: the interval a frequency goes without comes back with
  // the next one that takes it, as long as nothing else changed the rule.
  const dropped = useRef<{ from: string; interval: number } | null>(null);
  const chooseFreq = (freq: Freq) => {
    const kept = dropped.current?.from === value ? dropped.current.interval : 1;
    const interval = Math.max(rule.interval, kept);
    const written = update(withFreq({ ...rule, interval }, freq, caps));
    dropped.current = written ? { from: written, interval } : null;
  };
  const untilLabel = clockName
    ? t('dialogs.event.recurrence.untilLabelWithClock', { clock: clockName })
    : t('dialogs.event.recurrence.untilLabel');

  // Draft text for the interval field so the user can CLEAR it mid-edit —
  // binding straight to `rule.interval` snapped an emptied field back to 1,
  // forcing "type the new digit first, then delete the old" (which silently
  // gave e.g. every-13-weeks). Push a number up only when the draft parses to
  // a valid one; an empty/invalid draft keeps the last value and restores it
  // on blur. Resync when the model changes (freq switch).
  const [intervalText, setIntervalText] = useState(String(rule.interval));
  useEffect(() => {
    setIntervalText(String(rule.interval));
  }, [rule.interval]);
  const commitInterval = (text: string) => {
    setIntervalText(text);
    const n = Number.parseInt(text, 10);
    if (Number.isFinite(n) && n >= 1) {
      update({ ...rule, interval: Math.min(365, n) });
    }
  };

  const intervalUse = intervalField(rule, caps);
  // A field that locks once it reads 1 locks when it is left: locked while
  // someone types, it would take the keyboard away under them.
  const [intervalFocused, setIntervalFocused] = useState(false);
  const intervalOpen = intervalUse !== 'locked' || intervalFocused;

  const isMonthlyish = rule.freq === 'MONTHLY' || rule.freq === 'YEARLY';
  // Relative ("third Wednesday") is gated per-frequency; an explicit
  // day-of-month is gated by its own axis (Vikunja can't store one).
  const relativeAllowed =
    rule.freq === 'YEARLY' ? caps.relative_yearly : caps.relative_monthly;
  const selectedOptionKey = monthlyOptionKey(rule);
  const monthlyOptions = useMemo(
    () =>
      isMonthlyish
        ? deriveMonthlyOptions(startDay, {
            relative: relativeAllowed,
            fifthWeekday: caps.fifth_weekday,
            dayOfMonth: caps.monthly_day_of_month,
          }).filter((o) => !o.disabled || o.key === selectedOptionKey)
        : [],
    // Dropped rather than greyed: this picker's house style, and an untappable
    // row is worse on a touch screen than an absent one. It used to filter on
    // `monthly_day_of_month` alone and never look at `disabled`, so a source
    // that cannot store "third Wednesday" still offered it — and the value was
    // accepted and dropped on save.
    //
    // The exception is the option the rule ALREADY uses. Filtering it away
    // would leave the picker holding a value it has no row for, and the button
    // would announce nothing at all — the one outcome a screen-reader user
    // cannot recover from. Offering it keeps the state readable and lets the
    // user change it away.
    [
      isMonthlyish,
      startDay,
      relativeAllowed,
      caps.fifth_weekday,
      caps.monthly_day_of_month,
      selectedOptionKey,
    ],
  );

  // Locale-aware names via Intl (no weekday/month dictionary in the i18n files).
  const monthName = intlMonthName(i18n.language, startDate);
  const optionLabel = (opt: MonthlyOption): string => {
    const yearly = rule.freq === 'YEARLY';
    if (opt.mode === 'DAY_OF_MONTH') {
      return yearly
        ? t('dialogs.event.recurrence.by.yearlyOnDay', { day: opt.day, month: monthName })
        : t('dialogs.event.recurrence.by.monthlyOnDay', { day: opt.day });
    }
    const wd = intlWeekdayName(i18n.language, opt.weekday);
    if (opt.ordinal === -1) {
      return yearly
        ? t('dialogs.event.recurrence.by.yearlyOnLastWeekday', { weekday: wd, month: monthName })
        : t('dialogs.event.recurrence.by.monthlyOnLastWeekday', { weekday: wd });
    }
    const position = t(`dialogs.event.recurrence.ordinal.${opt.ordinal}`);
    return yearly
      ? t('dialogs.event.recurrence.by.yearlyOnWeekday', { position, weekday: wd, month: monthName })
      : t('dialogs.event.recurrence.by.monthlyOnWeekday', { position, weekday: wd });
  };

  return (
    <View style={styles.group}>
      <SelectFieldButton<Freq>
        label={t('dialogs.event.recurrence.label')}
        value={rule.freq}
        options={(
          [
            { value: 'NONE', label: t('dialogs.event.recurrence.none') },
            { value: 'DAILY', label: t('dialogs.event.recurrence.daily') },
            { value: 'WEEKLY', label: t('dialogs.event.recurrence.weekly') },
            { value: 'MONTHLY', label: t('dialogs.event.recurrence.monthly') },
            { value: 'YEARLY', label: t('dialogs.event.recurrence.yearly') },
          ] as { value: Freq; label: string }[]
          // The rule's own frequency stays, also where this calendar cannot
          // store it (picked before the calendar was): without it the button
          // reads out empty while the rule still goes to the save.
        ).filter((o) => o.value === rule.freq || freqSupported(o.value, caps))}
        onChange={chooseFreq}
      />

      {rule.freq !== 'NONE' && (
        <>
          <View style={styles.field}>
            <Text style={styles.label} aria-hidden>
              {t('dialogs.event.recurrence.intervalLabel', {
                unit: t(`dialogs.event.recurrence.unit.${rule.freq}`),
              })}
            </Text>
            <TextInput
              style={[styles.input, !intervalOpen && styles.inputDisabled]}
              value={intervalText}
              onChangeText={commitInterval}
              onFocus={() => setIntervalFocused(true)}
              onBlur={() => {
                setIntervalFocused(false);
                setIntervalText(String(rule.interval));
              }}
              editable={intervalOpen}
              keyboardType="number-pad"
              accessibilityLabel={t('dialogs.event.recurrence.intervalLabel', {
                unit: t(`dialogs.event.recurrence.unit.${rule.freq}`),
              })}
            />
            {intervalUse !== 'free' && (
              // Why the field takes no input, or only a 1, as the desktop
              // says it.
              <Text style={styles.hint}>
                {intervalUse === 'lower'
                  ? t('dialogs.event.recurrence.intervalOnlyOneHint')
                  : t('dialogs.event.recurrence.unsupportedHint')}
              </Text>
            )}
          </View>

          {rule.freq === 'WEEKLY' && caps.weekly_byday && (
            <MultiSelectFieldButton<string>
              label={t('dialogs.event.recurrence.weekdays')}
              values={rule.byDay}
              options={WEEKDAYS.map((d) => ({
                value: d.rrule,
                label: t(`dialogs.event.recurrence.short.${d.key}`),
              }))}
              emptyLabel={t('dialogs.event.recurrence.weekdaysNone')}
              onChange={(days) =>
                update({
                  ...rule,
                  // Canonical Mo–Su order regardless of toggle order, so the
                  // stored BYDAY stays deterministic.
                  byDay: WEEKDAYS.map((d) => d.rrule).filter((x) =>
                    days.includes(x),
                  ),
                })
              }
            />
          )}

          {isMonthlyish && (
            <SelectFieldButton<string>
              label={t('dialogs.event.recurrence.by.label')}
              value={selectedOptionKey}
              options={monthlyOptions.map((opt) => ({
                value: opt.key,
                label: optionLabel(opt),
              }))}
              onChange={(key) => {
                const opt = monthlyOptions.find((o) => o.key === key);
                if (opt) update(applyMonthlyOption(rule, opt));
              }}
            />
          )}
          {!repeatDaySupported(rule, caps) && (
            // The day the rule names, kept in the list though this calendar
            // cannot store it (see above).
            <Text style={styles.hint}>{t('dialogs.event.recurrence.unsupportedHint')}</Text>
          )}

          <SelectFieldButton<EndMode>
            label={t('dialogs.event.recurrence.endLabel')}
            value={rule.endMode}
            options={[
              { value: 'NEVER' as EndMode, label: t('dialogs.event.recurrence.end.never') },
              ...(caps.count
                ? [{ value: 'COUNT' as EndMode, label: t('dialogs.event.recurrence.end.count') }]
                : []),
              ...(caps.until
                ? [{ value: 'UNTIL' as EndMode, label: t('dialogs.event.recurrence.end.until') }]
                : []),
            ]}
            onChange={(endMode) => update(withEndMode(rule, endMode, startDay))}
          />

          {rule.endMode === 'COUNT' && (
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>{t('dialogs.event.recurrence.countLabel')}</Text>
              <TextInput
                style={styles.input}
                value={String(rule.count)}
                onChangeText={(v) => update({ ...rule, count: clampInt(v, 1, 9999) })}
                keyboardType="number-pad"
                accessibilityLabel={t('dialogs.event.recurrence.countLabel')}
              />
            </View>
          )}

          {rule.endMode === 'UNTIL' && (
            // A date picker like the start's, which hands over whole dates
            // only: a text field wrote the rule on every keystroke, and half a
            // date became an end no reader could parse. The visible caption is
            // folded into the button's own label and hidden from the screen
            // reader, as the editor's date fields do, so it is one swipe stop.
            <View style={styles.field}>
              <Text style={styles.label} aria-hidden>
                {untilLabel}
              </Text>
              <DateTimeFieldButton
                label={untilLabel}
                mode="date"
                value={rule.until}
                onChange={(until) => update({ ...rule, until })}
              />
            </View>
          )}
          {/* Also after "Bis Datum" was refused in the end chooser, which
              then still reads the end it had. Mirrors the desktop. */}
          {untilRefused && (
            <Text style={styles.hint} accessibilityLiveRegion="polite">
              {t('dialogs.event.recurrence.untilUnavailable')}
            </Text>
          )}
        </>
      )}
    </View>
  );
}

/** Which option key matches the current rule. */
function monthlyOptionKey(rule: ParsedRule): string {
  if (rule.monthlyMode === 'DAY_OF_MONTH') return 'dom';
  return rule.relOrdinal === -1 ? 'last' : 'nth';
}

/** Fold a chosen monthly/yearly option back into the rule. */
function applyMonthlyOption(rule: ParsedRule, opt: MonthlyOption): ParsedRule {
  if (opt.mode === 'DAY_OF_MONTH') {
    return { ...rule, monthlyMode: 'DAY_OF_MONTH', byMonthDay: opt.day };
  }
  return {
    ...rule,
    monthlyMode: 'WEEKDAY',
    relOrdinal: opt.ordinal,
    relWeekday: opt.weekday,
  };
}

function intlWeekdayName(locale: string, rruleDay: string): string {
  // 2024-01-01 is a Monday; offset from there by the RRULE code's index.
  const order = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'];
  const idx = Math.max(0, order.indexOf(rruleDay));
  const d = new Date(2024, 0, 1 + idx);
  try {
    return new Intl.DateTimeFormat(locale, { weekday: 'long' }).format(d);
  } catch {
    return rruleDay;
  }
}

function intlMonthName(locale: string, date: Date): string {
  try {
    return new Intl.DateTimeFormat(locale, { month: 'long' }).format(date);
  } catch {
    return String(date.getMonth() + 1);
  }
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    group: { gap: 14 },
    field: { gap: 6 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    hint: { fontSize: 15, color: c.textSecondary },
    input: {
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    inputDisabled: { opacity: 0.5 },
  });
