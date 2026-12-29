import { useRef, useState, type FocusEvent } from 'react';
import { useTranslation } from 'react-i18next';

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
  type SoundConfig,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { NumberField } from './NumberField';
import { SoundPicker } from './SoundPicker';

const UNITS: readonly ReminderUnit[] = ['minutes', 'hours', 'days'];

export interface RemindersEditorProps {
  value: readonly PlacedReminder[];
  onChange: (next: PlacedReminder[]) => void;
  /** Whose they are, which decides what a row offers. */
  of: RemindersOf;
}

/**
 * The reminders of an event, a task or a calendar. What a row may be and what a change makes
 * of it is the core's (`shared/reminders.ts`); whoever shows this keeps them.
 */
export function RemindersEditor({ value, onChange, of }: RemindersEditorProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const words = (message: Message) => say(message, t, i18n.language);
  const addRef = useRef<HTMLButtonElement | null>(null);
  /** How many rows went. Those left are made anew then: each keeps what is typed into it,
   *  and moves up into the place of another. */
  const [gone, setGone] = useState(0);
  const { never, brought, rows, hint } = remindersShown(value, of);
  const change = (next: RemindersChange) => onChange(remindersWith(value, of, next));

  /** The button that had the focus goes with its row, so it moves to one that stays. */
  const remove = (at: number, n: number) => {
    change({ do: 'remove', at });
    setGone((count) => count + 1);
    announce(t('reminders.removed', { n }));
    requestAnimationFrame(() => addRef.current?.focus({ preventScroll: true }));
  };

  return (
    <fieldset className="form__field reminders">
      <legend className="form__label">{t('reminders.label')}</legend>

      {brought.map((phrase, i) => (
        // A field to read, as the others of a form shown as received: Tab reaches it, and
        // the reading cursor does not skip it.
        <label key={i} className="form__field">
          <span className="form__label">{t('reminders.fromCalendarLabel', { n: i + 1 })}</span>
          <input type="text" readOnly value={words(phrase)} />
        </label>
      ))}
      {never && <p className="form__hint">{words(never)}</p>}
      {!never && rows.length + brought.length === 0 && (
        <p className="form__hint">{t('reminders.empty')}</p>
      )}
      {rows.length > 0 && (
        <ul className="reminders__list" role="list">
          {rows.map((row, i) => (
            <li key={`${gone}-${i}`} className="reminders__row">
              <ReminderFields
                row={row}
                n={i + 1}
                sound={value[row.at].sound}
                words={words}
                onChange={(next) => change({ do: 'set', at: row.at, change: next })}
                onRemove={() => remove(row.at, i + 1)}
              />
            </li>
          ))}
        </ul>
      )}

      {!never && (
        <button
          ref={addRef}
          type="button"
          className="form__action reminders__add"
          onClick={() => change({ do: 'add' })}
        >
          {t('reminders.add')}
        </button>
      )}
      {hint && <p className="form__hint">{words(hint)}</p>}
    </fieldset>
  );
}

interface ReminderFieldsProps {
  row: ReminderRow;
  /** Its number, from 1. */
  n: number;
  sound: SoundConfig | null;
  words: (message: Message) => string;
  onChange: (change: ReminderRowChange) => void;
  onRemove: () => void;
}

function ReminderFields({ row, n, sound, words, onChange, onRemove }: ReminderFieldsProps) {
  const { t } = useTranslation();
  const { kind, kinds, distance, days, time, moment, hint, place } = row;
  const isOnDay = kind === 'on_the_day' || kind === 'days_before' || kind === 'days_after';

  return (
    <div
      className="reminders__row-inner"
      role="group"
      aria-label={t('reminders.rowLabel', { n })}
    >
      <label className="form__field">
        <span className="form__label">{t('reminders.kindLabel')}</span>
        <select
          value={kind}
          onChange={(e) => onChange({ set: 'kind', to: e.target.value as ReminderRowKind })}
        >
          {kinds.map((offered) => (
            <option key={offered.kind} value={offered.kind}>
              {words(offered.label)}
            </option>
          ))}
        </select>
      </label>

      {distance && <DistanceFields distance={distance} onChange={onChange} />}
      {/* Another kind starts them afresh. */}
      {isOnDay && <DayFields key={kind} days={days} time={time} onChange={onChange} />}

      {moment !== null && (
        <label className="form__field">
          <span className="form__label">{t('reminders.absoluteAtLabel')}</span>
          <input
            type="datetime-local"
            value={moment.slice(0, MINUTE)}
            onChange={(e) => {
              const typed = e.target.value;
              if (typed) onChange({ set: 'moment', to: `${typed.slice(0, MINUTE)}:00` });
            }}
          />
        </label>
      )}

      {hint && <p className="form__hint">{words(hint)}</p>}

      {/* None stands for the one of what it belongs to (DESIGN §14.4). */}
      {row.has_sound && (
        <SoundPicker value={sound} onChange={(to) => onChange({ set: 'sound', to })} compact />
      )}

      {place && (
        <label className="form__field">
          <span className="form__label">{t('reminders.placement.label')}</span>
          <select
            value={place.is_attached ? 'attach' : 'local'}
            onChange={(e) => onChange({ set: 'attached', to: e.target.value === 'attach' })}
          >
            <option value="local">{t('reminders.placement.local')}</option>
            <option value="attach">{words(place.attached)}</option>
          </select>
        </label>
      )}

      <button
        type="button"
        className="form__action form__action--danger reminders__remove"
        onClick={onRemove}
        aria-label={t('reminders.removeAria', { n })}
      >
        {t('reminders.remove')}
      </button>
    </div>
  );
}

/** `2026-12-24T18:30`, as the field for a day and a time has it. */
const MINUTE = 16;

/** How many minutes, hours or days before or after. */
function DistanceFields({
  distance,
  onChange,
}: {
  distance: ReminderDistance;
  onChange: ReminderFieldsProps['onChange'];
}) {
  const { t } = useTranslation();
  /** What is typed in, until the field is left: 120 minutes read as two hours only then. */
  const [typedIn, setTypedIn] = useState<ReminderUnit | null>(null);
  const unit = typedIn ?? distance.unit;

  return (
    <div className="form__row reminders__relative">
      <label className="form__field" onBlur={() => setTypedIn(null)}>
        <span className="form__label">{t('reminders.amountLabel')}</span>
        <NumberField
          value={distance.count}
          least={1}
          most={9999}
          onChange={(count) => {
            setTypedIn(unit);
            onChange({ set: 'distance', to: { count, unit } });
          }}
        />
      </label>
      <label className="form__field">
        <span className="form__label">{t('reminders.unitLabel')}</span>
        <select
          value={unit}
          onChange={(e) =>
            onChange({
              set: 'distance',
              to: { count: distance.count, unit: e.target.value as ReminderUnit },
            })
          }
        >
          {UNITS.map((offered) => (
            <option key={offered} value={offered}>
              {t(`reminders.unit.${offered}`)}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}

/** How many days from the day itself, and at what time of the day. */
function DayFields({
  days,
  time,
  onChange,
}: {
  days: number | null;
  time: ReminderTime | null;
  onChange: ReminderFieldsProps['onChange'];
}) {
  const { t } = useTranslation();
  /** What was shown last stays as long as the focus is among these fields. Midnight is the
   *  whole day, and an hour typed with its leading zero passes through it; and on the day
   *  itself nothing asks for a time any more where only the start of the day is offered. */
  const [held, setHeld] = useState<'own' | 'day_start' | null>(null);
  const isOwn = time?.own != null || held === 'own';

  const left = ({ currentTarget, relatedTarget }: FocusEvent<HTMLElement>) => {
    // Another window took it, and gives it back.
    if (currentTarget.contains(document.activeElement)) return;
    if (!currentTarget.contains(relatedTarget)) setHeld(null);
  };

  return (
    <div className="form__row reminders__relative" onBlur={left}>
      {days !== null && (
        <label className="form__field">
          <span className="form__label">{t('reminders.daysLabel')}</span>
          <NumberField
            value={days}
            least={1}
            most={999}
            onChange={(to) => onChange({ set: 'days', to })}
          />
        </label>
      )}
      {(time !== null || held !== null) && (
        <label className="form__field">
          <span className="form__label">{t('reminders.timeLabel')}</span>
          <select
            value={isOwn ? 'clock' : 'day_start'}
            onChange={(e) => {
              const to = e.target.value === 'clock';
              setHeld(to ? 'own' : 'day_start');
              onChange({ set: 'has_time', to });
            }}
          >
            <option value="day_start">{t('reminders.time.dayStart')}</option>
            <option value="clock">{t('reminders.time.clock')}</option>
          </select>
        </label>
      )}
      {isOwn && (
        <label className="form__field">
          <span className="form__label">{t('reminders.clockLabel')}</span>
          <input
            type="time"
            value={time?.own ?? '00:00'}
            onChange={(e) => {
              setHeld('own');
              onChange({ set: 'time', to: e.target.value });
            }}
          />
        </label>
      )}
    </div>
  );
}
