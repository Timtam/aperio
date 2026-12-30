import { useState } from 'react';
import { useTranslation } from 'react-i18next';

import { say } from '@aperio/shared';

import type {
  EventRepeat,
  EventRepeatChange,
  EventRepeatShown,
  RepeatEnds,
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
  never: 'dialogs.event.recurrence.end.never',
  after: 'dialogs.event.recurrence.end.count',
  on_date: 'dialogs.event.recurrence.end.until',
};

export interface RecurrenceSelectorProps {
  repeat: EventRepeat;
  /** What its calendar does not keep stays to be seen, disabled and with a hint. */
  shown: EventRepeatShown;
  /** The label of the day it ends on. It names the clock where that is not this device's. */
  untilLabel: string;
  onChange: (change: EventRepeatChange) => void;
}

/** How an event repeats (DESIGN-core-frontends.md §3.40). */
export function RecurrenceSelector({
  repeat,
  shown,
  untilLabel,
  onChange: change,
}: RecurrenceSelectorProps) {
  const { t, i18n } = useTranslation();
  // A field that locks once it reads 1 locks when it is left: disabled under
  // the focus, it would drop the keyboard to the page.
  const [isInInterval, setIsInInterval] = useState(false);
  const { interval, weekdays } = shown;

  return (
    <div className="recurrence">
      <label className="form__field">
        <span className="form__label">{t('dialogs.event.recurrence.label')}</span>
        <select
          value={repeat.frequency ?? ''}
          onChange={(e) =>
            change({
              change: 'frequency',
              to: (e.target.value || null) as EventRepeat['frequency'],
            })
          }
        >
          <option value="">{t('dialogs.event.recurrence.none')}</option>
          {shown.frequencies.map(({ frequency, kept }) => (
            <option key={frequency} value={frequency} disabled={!kept}>
              {t(`dialogs.event.recurrence.${frequency}`)}
            </option>
          ))}
        </select>
      </label>

      {repeat.frequency !== null && (
        <>
          {interval && (
            <label
              className="form__field"
              onFocus={() => setIsInInterval(true)}
              onBlur={(e) => {
                // A window switch blurs the field and gives it the focus back
                // afterwards, which a disabled one cannot take.
                if (document.activeElement !== e.target) setIsInInterval(false);
              }}
            >
              <span className="form__label">
                {t('dialogs.event.recurrence.intervalLabel', {
                  unit: t(`dialogs.event.recurrence.unit.${repeat.frequency.toUpperCase()}`),
                })}
              </span>
              <NumberField
                value={repeat.interval}
                least={1}
                most={interval.most}
                disabled={!interval.is_open && !isInInterval}
                onChange={(to) => change({ change: 'interval', to })}
              />
              {interval.note && (
                <span className="form__hint recurrence__unsupported">
                  {say([interval.note], t, i18n.language)}
                </span>
              )}
            </label>
          )}

          {weekdays && (
            <fieldset className="form__field recurrence__weekdays">
              <legend className="form__label">{t('dialogs.event.recurrence.weekdays')}</legend>
              <div className="recurrence__weekdays-row">
                {WEEKDAYS.map((day) => (
                  <label key={day} className="recurrence__weekday">
                    <input
                      type="checkbox"
                      checked={repeat.weekdays.includes(day)}
                      disabled={!weekdays.kept}
                      onChange={(e) =>
                        change({
                          change: 'weekdays',
                          to: e.target.checked
                            ? [...repeat.weekdays, day]
                            : repeat.weekdays.filter((other) => other !== day),
                        })
                      }
                    />
                    <span>{t(`dialogs.event.recurrence.short.${day.slice(0, 3)}`)}</span>
                  </label>
                ))}
              </div>
              {!weekdays.kept && (
                <span className="form__hint recurrence__unsupported">
                  {t('dialogs.event.recurrence.unsupportedHint')}
                </span>
              )}
            </fieldset>
          )}

          {shown.days.length > 0 && (
            <label className="form__field">
              <span className="form__label">{t('dialogs.event.recurrence.by.label')}</span>
              <select
                value={shown.days.findIndex((day) => day.is_chosen)}
                onChange={(e) =>
                  change({ change: 'day', to: shown.days[Number(e.target.value)]!.day })
                }
              >
                {shown.days.map((day, at) => (
                  <option key={at} value={at} disabled={!day.kept}>
                    {say(day.words, t, i18n.language)}
                  </option>
                ))}
              </select>
              {shown.days_note && (
                <span className="form__hint recurrence__unsupported">
                  {say([shown.days_note], t, i18n.language)}
                </span>
              )}
            </label>
          )}

          <label className="form__field">
            <span className="form__label">{t('dialogs.event.recurrence.endLabel')}</span>
            <select
              value={repeat.ends}
              onChange={(e) => change({ change: 'ends', to: e.target.value as RepeatEnds })}
            >
              {shown.ends.map(({ ends, kept }) => (
                <option key={ends} value={ends} disabled={!kept}>
                  {t(END_KEYS[ends])}
                </option>
              ))}
            </select>
          </label>

          {repeat.ends === 'after' && (
            <label className="form__field">
              <span className="form__label">{t('dialogs.event.recurrence.countLabel')}</span>
              <NumberField
                value={repeat.count}
                least={1}
                most={9999}
                onChange={(to) => change({ change: 'count', to })}
              />
            </label>
          )}

          {repeat.ends === 'on_date' && (
            <label className="form__field">
              <span className="form__label">{untilLabel}</span>
              <DayField
                value={repeat.until}
                staysFilled
                onChange={(to) => {
                  if (to !== null) change({ change: 'until', to });
                }}
              />
            </label>
          )}
        </>
      )}
    </div>
  );
}
