import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  buildRRule,
  dayParts,
  DEFAULT_RECURRENCE_CAPABILITIES,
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

import { FocusableNote } from '../a11y/FocusableNote';
import type { RecurrenceCapabilities } from '../api/types';
import type { EndMode, FieldEndFacts, Freq, MonthlyOption, ParsedRule } from '@aperio/shared';

/**
 * Recurrence editor for the event dialog.
 *
 * Speaks the subset of RFC 5545 that 95% of users actually need:
 * FREQ, INTERVAL, COUNT, UNTIL, BYDAY (weekly weekday picker), and —
 * for MONTHLY/YEARLY — a derived "repeat on" picker that offers the
 * absolute (BYMONTHDAY) vs. relative (BYDAY=Nxx, "third Wednesday")
 * shapes computed from the event's start date.
 *
 * The relative shapes are NEVER authored from independent ordinal +
 * weekday pickers; instead the start date dictates the 2-3 sensible
 * options (the same UX Google / Apple / Outlook use), so the surface
 * stays small and keyboard-accessible.
 *
 * Communicates with the parent purely through a `value: string | null`
 * (the RRULE body, without the "RRULE:" prefix) and an `onChange`
 * callback. Storing the body matches what `cal-core::EventRecurrence`
 * already keeps in `rrule`. The `start` date is needed to derive the
 * monthly/yearly options and to fill defaults for legacy rules that
 * carry only `FREQ=MONTHLY` with no day specifier.
 */
export interface RecurrenceSelectorProps {
  value: string | null;
  onChange: (rrule: string | null) => void;
  /** The day the series starts on, `YYYY-MM-DD` as the form holds it —
   *  drives the derived monthly/yearly options, read off the key by the
   *  core (`cal_core::day_parts`). Optional so non-event callers still
   *  work; today when omitted or not a day (only matters for the derived
   *  defaults, never for an explicit rule). */
  startDay?: string;
  /** Recurrence shapes the target calendar's adapter can store.
   *  Unsupported options are rendered disabled rather than hidden, so
   *  the user can see the option exists but isn't available for this
   *  source; a control that is off, or that holds what the source
   *  cannot store, says so in a hint (e.g. EWS has no yearly interval).
   *  Absent → full RFC-5545 support (the local store + most
   *  adapters). */
  capabilities?: RecurrenceCapabilities;
  /** For a STORED series' rule only: the facts its end field reads and
   *  writes its day on, the series' zone as it is saved
   *  (DESIGN-series-time-zone.md, stage 12, part 3). Absent, a typed end
   *  stays the day it names, `{D}T235959Z`, which the save spells
   *  (`settled_end`). */
  endFacts?: FieldEndFacts | null;
  /** The name of the clock the end field reads its day on, the series' zone
   *  as it is saved (`seriesEndClockName`), for its label; `null` where it is
   *  the device's own. It may differ from the other fields' clock. */
  clockName?: string | null;
  /** The editor's announcer: a refused end is said once, where the focus
   *  is, as the phone says it. */
  announce?: (message: string) => void;
}

const WEEKDAYS: { iso: number; rrule: string; key: string }[] = [
  { iso: 1, rrule: 'MO', key: 'mon' },
  { iso: 2, rrule: 'TU', key: 'tue' },
  { iso: 3, rrule: 'WE', key: 'wed' },
  { iso: 4, rrule: 'TH', key: 'thu' },
  { iso: 5, rrule: 'FR', key: 'fri' },
  { iso: 6, rrule: 'SA', key: 'sat' },
  { iso: 7, rrule: 'SU', key: 'sun' },
];

export function RecurrenceSelector({
  value,
  onChange,
  startDay: startDayProp,
  capabilities,
  endFacts,
  clockName,
  announce,
}: RecurrenceSelectorProps) {
  const { t, i18n } = useTranslation();
  const caps = capabilities ?? DEFAULT_RECURRENCE_CAPABILITIES;
  // The day the derived options come from: the form's, or today where it
  // has none yet (a key the core refuses falls back too). The Date is for
  // naming the month only.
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
  // written (D6): the field shows the end it had and says why, aloud too —
  // the note is no live region, and the focus stays where it was.
  const [untilRefused, setUntilRefused] = useState(false);
  /** The rule it wrote, `undefined` where it wrote none. */
  const update = (next: ParsedRule): string | null | undefined => {
    let built: string | null;
    try {
      built = buildRRule(next, endFacts ?? undefined);
    } catch (e) {
      if (e instanceof UntilNotSpelledError) {
        setUntilRefused(true);
        setUntilDraft(rule.until);
        announce?.(t('dialogs.event.recurrence.untilUnavailable'));
        return undefined;
      }
      throw e;
    }
    setUntilRefused(false);
    onChange(built);
    return built;
  };

  // Choosing yearly in a calendar that stores it without an interval drops the
  // interval. The arrow keys pass over it on the way to another frequency, so
  // the interval comes back with the next one that takes it, as long as nothing
  // else changed the rule.
  const dropped = useRef<{ from: string; interval: number } | null>(null);
  const chooseFreq = (freq: Freq) => {
    const kept = dropped.current?.from === value ? dropped.current.interval : 1;
    const interval = Math.max(rule.interval, kept);
    const written = update(withFreq({ ...rule, interval }, freq, caps));
    dropped.current = written ? { from: written, interval } : null;
  };

  const isMonthlyish = rule.freq === 'MONTHLY' || rule.freq === 'YEARLY';
  // Relative ("third Wednesday") options are gated per-frequency:
  // a source may store relative-monthly but not relative-yearly.
  const relativeAllowed =
    rule.freq === 'YEARLY' ? caps.relative_yearly : caps.relative_monthly;
  const monthlyOptions = useMemo(
    () =>
      isMonthlyish
        ? deriveMonthlyOptions(startDay, {
            relative: relativeAllowed,
            fifthWeekday: caps.fifth_weekday,
            // Its own axis, and it was never asked: a source that repeats on
            // the item's own day and cannot take a separate day number still
            // had "on the 14th" offered here, and the value was accepted and
            // dropped on save.
            dayOfMonth: caps.monthly_day_of_month,
          })
        : [],
    [isMonthlyish, startDay, relativeAllowed, caps.fifth_weekday, caps.monthly_day_of_month],
  );
  const selectedOptionKey = monthlyOptionKey(rule);
  const daySupported = repeatDaySupported(rule, caps);
  const intervalUse = intervalField(rule, caps);
  // A field that locks once it reads 1 locks when it is left: disabled under
  // the focus, it would drop the keyboard to the page.
  const [intervalFocused, setIntervalFocused] = useState(false);

  // The interval field keeps its OWN draft text so the user can clear it
  // mid-edit — binding straight to `rule.interval` (a number) snapped an
  // emptied field back to 1, forcing "type the new digit first, then delete
  // the old" (which silently produced e.g. "every 13 weeks"). We only push a
  // number up to the rule when the draft parses to a valid one; an empty /
  // invalid draft leaves the last valid value in place and restores it on
  // blur. Resync from the rule whenever IT changes (freq switch, external
  // edit).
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

  // The end date keeps its own draft for the same reason. WebView2 reports
  // `''` while a date input's segments name no date: a segment cleared, or
  // the 31st typed over 30 November on the way to 31 December. Bound to the
  // rule, that wrote no end at all: the control read "never", and the field
  // vanished under the keyboard focus. Only a whole date goes up to the
  // rule; on blur an unfinished one shows the rule's date again.
  const [untilDraft, setUntilDraft] = useState(rule.until);
  useEffect(() => {
    setUntilDraft(rule.until);
  }, [rule.until]);
  const commitUntil = (text: string) => {
    setUntilDraft(text);
    if (/^\d{4}-\d{2}-\d{2}$/.test(text)) {
      update({ ...rule, until: text });
    }
  };

  // Locale-aware weekday / month names for the option labels — reuse
  // the browser's Intl rather than carrying a full weekday/month
  // dictionary in the i18n files (the app already leans on Intl for
  // date formatting).
  const weekdayName = (rruleDay: string) =>
    intlWeekdayName(i18n.language, rruleDay);
  const monthName = intlMonthName(i18n.language, startDate);

  const optionLabel = (opt: MonthlyOption): string => {
    const yearly = rule.freq === 'YEARLY';
    if (opt.mode === 'DAY_OF_MONTH') {
      return yearly
        ? t('dialogs.event.recurrence.by.yearlyOnDay', {
            day: opt.day,
            month: monthName,
          })
        : t('dialogs.event.recurrence.by.monthlyOnDay', { day: opt.day });
    }
    const wd = weekdayName(opt.weekday);
    if (opt.ordinal === -1) {
      return yearly
        ? t('dialogs.event.recurrence.by.yearlyOnLastWeekday', {
            weekday: wd,
            month: monthName,
          })
        : t('dialogs.event.recurrence.by.monthlyOnLastWeekday', {
            weekday: wd,
          });
    }
    const position = t(`dialogs.event.recurrence.ordinal.${opt.ordinal}`);
    return yearly
      ? t('dialogs.event.recurrence.by.yearlyOnWeekday', {
          position,
          weekday: wd,
          month: monthName,
        })
      : t('dialogs.event.recurrence.by.monthlyOnWeekday', {
          position,
          weekday: wd,
        });
  };

  return (
    <div className="recurrence">
      <label className="form__field">
        <span className="form__label">
          {t('dialogs.event.recurrence.label')}
        </span>
        <select
          value={rule.freq}
          onChange={(e) => chooseFreq(e.target.value as Freq)}
        >
          <option value="NONE">{t('dialogs.event.recurrence.none')}</option>
          <option value="DAILY" disabled={!freqSupported('DAILY', caps)}>
            {t('dialogs.event.recurrence.daily')}
          </option>
          <option value="WEEKLY" disabled={!freqSupported('WEEKLY', caps)}>
            {t('dialogs.event.recurrence.weekly')}
          </option>
          <option value="MONTHLY" disabled={!freqSupported('MONTHLY', caps)}>
            {t('dialogs.event.recurrence.monthly')}
          </option>
          <option value="YEARLY" disabled={!freqSupported('YEARLY', caps)}>
            {t('dialogs.event.recurrence.yearly')}
          </option>
        </select>
      </label>

      {rule.freq !== 'NONE' && (
        <>
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.event.recurrence.intervalLabel', {
                unit: t(`dialogs.event.recurrence.unit.${rule.freq}`),
              })}
            </span>
            <input
              type="number"
              min={1}
              max={365}
              value={intervalText}
              disabled={intervalUse === 'locked' && !intervalFocused}
              onChange={(e) => commitInterval(e.target.value)}
              onFocus={() => setIntervalFocused(true)}
              onBlur={(e) => {
                // A window switch blurs the field and gives it the focus back
                // afterwards, which a disabled one cannot take.
                if (document.activeElement !== e.currentTarget) setIntervalFocused(false);
                setIntervalText(String(rule.interval));
              }}
            />
            {intervalUse !== 'free' && (
              <span className="form__hint recurrence__unsupported">
                {intervalUse === 'lower'
                  ? t('dialogs.event.recurrence.intervalOnlyOneHint')
                  : t('dialogs.event.recurrence.unsupportedHint')}
              </span>
            )}
          </label>

          {rule.freq === 'WEEKLY' && (
            <fieldset className="form__field recurrence__weekdays">
              <legend className="form__label">
                {t('dialogs.event.recurrence.weekdays')}
              </legend>
              <div className="recurrence__weekdays-row">
                {WEEKDAYS.map((d) => {
                  const checked = rule.byDay.includes(d.rrule);
                  return (
                    <label key={d.rrule} className="recurrence__weekday">
                      <input
                        type="checkbox"
                        checked={checked}
                        disabled={!caps.weekly_byday}
                        onChange={(e) => {
                          const next = e.target.checked
                            ? [...rule.byDay, d.rrule]
                            : rule.byDay.filter((x) => x !== d.rrule);
                          update({ ...rule, byDay: next });
                        }}
                      />
                      <span>{t(`dialogs.event.recurrence.short.${d.key}`)}</span>
                    </label>
                  );
                })}
              </div>
              {!caps.weekly_byday && (
                <span className="form__hint recurrence__unsupported">
                  {t('dialogs.event.recurrence.unsupportedHint')}
                </span>
              )}
            </fieldset>
          )}

          {isMonthlyish && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.event.recurrence.by.label')}
              </span>
              <select
                value={selectedOptionKey}
                onChange={(e) => {
                  const opt = monthlyOptions.find(
                    (o) => o.key === e.target.value,
                  );
                  if (!opt) return;
                  update(applyMonthlyOption(rule, opt));
                }}
              >
                {monthlyOptions.map((opt) => (
                  <option key={opt.key} value={opt.key} disabled={opt.disabled}>
                    {optionLabel(opt)}
                  </option>
                ))}
              </select>
              {!relativeAllowed ? (
                <span className="form__hint recurrence__unsupported">
                  {t('dialogs.event.recurrence.relativeUnsupportedHint')}
                </span>
              ) : (
                !daySupported && (
                  <span className="form__hint recurrence__unsupported">
                    {t('dialogs.event.recurrence.unsupportedHint')}
                  </span>
                )
              )}
            </label>
          )}

          <label className="form__field">
            <span className="form__label">
              {t('dialogs.event.recurrence.endLabel')}
            </span>
            <select
              value={rule.endMode}
              onChange={(e) => update(withEndMode(rule, e.target.value as EndMode, startDay))}
            >
              <option value="NEVER">
                {t('dialogs.event.recurrence.end.never')}
              </option>
              <option value="COUNT" disabled={!caps.count}>
                {t('dialogs.event.recurrence.end.count')}
              </option>
              <option value="UNTIL" disabled={!caps.until}>
                {t('dialogs.event.recurrence.end.until')}
              </option>
            </select>
          </label>

          {rule.endMode === 'COUNT' && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.event.recurrence.countLabel')}
              </span>
              <input
                type="number"
                min={1}
                max={9999}
                value={rule.count}
                onChange={(e) =>
                  update({
                    ...rule,
                    count: Math.max(1, Number(e.target.value) || 1),
                  })
                }
              />
            </label>
          )}

          {rule.endMode === 'UNTIL' && (
            <label className="form__field">
              <span className="form__label">
                {clockName
                  ? t('dialogs.event.recurrence.untilLabelWithClock', { clock: clockName })
                  : t('dialogs.event.recurrence.untilLabel')}
              </span>
              <input
                type="date"
                value={untilDraft}
                onChange={(e) => commitUntil(e.target.value)}
                onBlur={() => setUntilDraft(rule.until)}
              />
            </label>
          )}
          {/* Also after "Bis Datum" was refused in the end select, which
              then still reads the end it had. */}
          {untilRefused && (
            <FocusableNote className="form__hint">
              {t('dialogs.event.recurrence.untilUnavailable')}
            </FocusableNote>
          )}
        </>
      )}
    </div>
  );
}

/** Which option key matches the current rule. */
function monthlyOptionKey(rule: ParsedRule): string {
  if (rule.monthlyMode === 'DAY_OF_MONTH') return 'dom';
  return rule.relOrdinal === -1 ? 'last' : 'nth';
}

/** Fold a chosen option back into the rule. */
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
  // Pick any date that falls on the target weekday. 2024-01-01 is a
  // Monday; offset from there by the RRULE code's index.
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

