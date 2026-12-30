import { useRef } from 'react';
import { useTranslation } from 'react-i18next';

import { todayIsoKey } from '@aperio/shared';

import type {
  MonthDay,
  RepeatEnds,
  RepeatShown,
  TaskFormChange,
  TaskRepeat,
  Weekday,
} from '../api/types';
import { DayField } from './DayField';
import { NumberField } from './NumberField';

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

export interface TaskRecurrenceSelectorProps {
  value: TaskRepeat;
  /** Which fields it has, and which the task's list does not keep. Those stay to be seen,
   *  disabled and with a hint. */
  shown: RepeatShown;
  onChange: (next: TaskRepeat) => void;
  onFrequency: (to: TaskRepeat['frequency']) => void;
  /** What takes other fields of it along. */
  onStep: (change: TaskFormChange) => void;
}

/** How a task repeats (DESIGN.md §9.12). */
export function TaskRecurrenceSelector({
  value,
  shown,
  onChange,
  onFrequency,
  onStep,
}: TaskRecurrenceSelectorProps) {
  const { t } = useTranslation();
  const update = (patch: Partial<TaskRepeat>) => onChange({ ...value, ...patch });
  const { interval, weekdays, day_of_month: dayOfMonth } = shown;
  const keepsEnd = shown.ends.some(({ ends, kept }) => ends === value.ends && kept);

  const notKept = (
    <span className="form__hint recurrence__unsupported">
      {t('dialogs.task.recurrence.unsupportedHint')}
    </span>
  );

  return (
    <div className="recurrence">
      <label className="form__field">
        <span className="form__label">{t('dialogs.task.recurrence.label')}</span>
        <select
          value={value.frequency ?? ''}
          onChange={(e) => onFrequency((e.target.value || null) as TaskRepeat['frequency'])}
        >
          <option value="">{t('dialogs.task.recurrence.none')}</option>
          {shown.frequencies.map(({ frequency, kept }) => (
            <option key={frequency} value={frequency} disabled={!kept}>
              {t(`dialogs.task.recurrence.${frequency}`)}
            </option>
          ))}
        </select>
      </label>

      {value.frequency !== null && (
        <>
          {/* On a day, or back into the backlog without one. */}
          <label className="form__field">
            <span className="form__label">{t('dialogs.task.recurrence.placementLabel')}</span>
            <select
              value={value.placement}
              onChange={(e) =>
                update({ placement: e.target.value as TaskRepeat['placement'] })
              }
            >
              <option value="schedule">
                {t('dialogs.task.recurrence.placement.schedule')}
              </option>
              <option value="backlog">{t('dialogs.task.recurrence.placement.backlog')}</option>
            </select>
          </label>

          {/* From the day the task was for, or from the one it was done on. */}
          <label className="form__field">
            <span className="form__label">{t('dialogs.task.recurrence.anchorLabel')}</span>
            <select
              value={value.anchor}
              onChange={(e) => update({ anchor: e.target.value as TaskRepeat['anchor'] })}
            >
              <option value="from_date">{t('dialogs.task.recurrence.anchor.fromDate')}</option>
              <option value="from_completion">
                {t('dialogs.task.recurrence.anchor.fromCompletion')}
              </option>
            </select>
          </label>

          {interval && (
            <label className="form__field">
              <span className="form__label">
                {t('dialogs.task.recurrence.intervalLabel', {
                  unit: t(`dialogs.task.recurrence.unit.${value.frequency.toUpperCase()}`),
                })}
              </span>
              <NumberField
                value={interval.value}
                least={interval.least}
                most={interval.most}
                disabled={!interval.kept}
                onChange={(next) => update({ interval: next })}
              />
              {!interval.kept && notKept}
              {interval.least === 0 && (
                <span className="form__hint">
                  {t('dialogs.task.recurrence.backlogIntervalHint')}
                </span>
              )}
            </label>
          )}

          {weekdays && (
            <fieldset className="form__field recurrence__weekdays">
              <legend className="form__label">{t('dialogs.task.recurrence.weekdays')}</legend>
              <div className="recurrence__weekdays-row">
                {WEEKDAYS.map((day) => (
                  <label key={day} className="recurrence__weekday">
                    <input
                      type="checkbox"
                      checked={value.weekdays.includes(day)}
                      disabled={!weekdays.kept}
                      onChange={(e) =>
                        onStep({
                          set: 'weekdays',
                          to: e.target.checked
                            ? [...value.weekdays, day]
                            : value.weekdays.filter((other) => other !== day),
                        })
                      }
                    />
                    <span>{t(`dialogs.task.recurrence.short.${day.slice(0, 3)}`)}</span>
                  </label>
                ))}
              </div>
              {!weekdays.kept && notKept}
            </fieldset>
          )}

          {dayOfMonth && (
            <label className="form__field">
              <span className="form__label">{t('dialogs.task.recurrence.dayOfMonthLabel')}</span>
              <NumberField
                value={value.day_of_month}
                least={1}
                most={31}
                disabled={!dayOfMonth.kept}
                placeholder={t('dialogs.task.recurrence.dayOfMonthPlaceholder')}
                onChange={(day_of_month) => update({ day_of_month })}
                onEmpty={() => update({ day_of_month: null })}
              />
              <span className="form__hint">
                {dayOfMonth.kept
                  ? t('dialogs.task.recurrence.dayOfMonthHint')
                  : t('dialogs.task.recurrence.unsupportedHint')}
              </span>
            </label>
          )}

          <FixedDatesEditor
            value={value.fixed_dates}
            onChange={(fixed_dates) => update({ fixed_dates })}
          />

          <label className="form__field">
            <span className="form__label">{t('dialogs.task.recurrence.endLabel')}</span>
            <select
              value={value.ends}
              onChange={(e) =>
                onStep({ set: 'ends', to: e.target.value as RepeatEnds, today: todayIsoKey() })
              }
            >
              {shown.ends.map(({ ends, kept }) => (
                <option key={ends} value={ends} disabled={!kept}>
                  {t(END_KEYS[ends])}
                </option>
              ))}
            </select>
            {!keepsEnd && notKept}
          </label>

          {value.ends === 'after' && (
            <label className="form__field">
              <span className="form__label">{t('dialogs.task.recurrence.countLabel')}</span>
              <NumberField
                value={value.count}
                least={1}
                most={9999}
                disabled={!keepsEnd}
                onChange={(count) => update({ count })}
              />
            </label>
          )}

          {value.ends === 'on_date' && (
            <label className="form__field">
              <span className="form__label">{t('dialogs.task.recurrence.untilLabel')}</span>
              <DayField
                value={value.until}
                disabled={!keepsEnd}
                onChange={(until) => update({ until })}
              />
            </label>
          )}
        </>
      )}
    </div>
  );
}

/** Days of the year it comes back on, such as the change of tyres on 1 April and 1 October.
 *  With one of them the interval does not count. */
function FixedDatesEditor({
  value,
  onChange,
}: {
  value: MonthDay[];
  onChange: (next: MonthDay[]) => void;
}) {
  const { t } = useTranslation();
  const addRef = useRef<HTMLButtonElement>(null);
  const setAt = (at: number, patch: Partial<MonthDay>) =>
    onChange(value.map((date, i) => (i === at ? { ...date, ...patch } : date)));
  return (
    <fieldset className="form__field recurrence__fixed-dates">
      <legend className="form__label">{t('dialogs.task.recurrence.fixedDatesLabel')}</legend>
      {value.map((date, i) => (
        // By position: rows only come and go, and hold nothing but a number half typed.
        <div key={i} className="recurrence__fixed-date-row">
          <NumberField
            aria-label={t('dialogs.task.recurrence.fixedDateMonth')}
            value={date.month}
            least={1}
            most={12}
            onChange={(month) => setAt(i, { month })}
          />
          <NumberField
            aria-label={t('dialogs.task.recurrence.fixedDateDay')}
            value={date.day}
            least={1}
            most={31}
            onChange={(day) => setAt(i, { day })}
          />
          <button
            type="button"
            className="recurrence__fixed-date-remove"
            aria-label={t('dialogs.task.recurrence.fixedDateRemove')}
            onClick={() => {
              // The rows below move up into it; only the last button goes, and it has the focus.
              if (i === value.length - 1) addRef.current?.focus();
              onChange(value.filter((_, other) => other !== i));
            }}
          >
            ×
          </button>
        </div>
      ))}
      <button
        ref={addRef}
        type="button"
        className="recurrence__fixed-date-add"
        onClick={() => onChange([...value, { month: 1, day: 1 }])}
      >
        {t('dialogs.task.recurrence.fixedDateAdd')}
      </button>
      <span className="form__hint">{t('dialogs.task.recurrence.fixedDatesHint')}</span>
    </fieldset>
  );
}
