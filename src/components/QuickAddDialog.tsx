import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import { useAnnouncer } from '../a11y/announcerContext';
import { createEvent as apiCreateEvent } from '../api/client';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { useSettings } from '../state/useSettings';
import { useViewState } from '../state/viewStateContext';
import { timeInputStep } from '../state/timeStep';
import {
  dateInput,
  defaultNewEventTimes,
  eventWriteErrorMessage,
  eventWriteLeftover,
  findOffer,
  gapMessage,
  newEventStart,
  newEventZones,
  offerOptions,
  offerUsable,
  pickedOverOffer,
  rankEventSuggestions,
  selectableEventCalendars,
  timeInput,
  withWaiting,
} from '@aperio/shared';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { useCloseOnlyNotice } from '../state/useCloseOnlyNotice';
import { Modal } from './Modal';
import { QuickDateButton } from './QuickDateButton';
import { TitleSuggestBox } from './TitleSuggestBox';
import { useTitleSuggestions } from '../state/useTitleSuggestions';

/**
 * Quick-add dialog (DESIGN.md section 7.4).
 *
 * The minimal three-field form for one-tap event creation: title,
 * date+time, and calendar. The "More details" button swaps the current
 * dialog with the full EventDialog, carrying the in-progress form values
 * along so nothing is lost.
 */
export function QuickAddDialog({
  isOpen,
  onClose,
  defaultDate,
}: {
  isOpen: boolean;
  onClose: () => void;
  /** YYYY-MM-DD to anchor the new event on (an activated calendar day).
   *  When omitted the dialog falls back to the view's focused day. */
  defaultDate?: string;
}) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { calendars, selectedCalendarIds } = useCalendarStore();
  const { anchor } = useViewState();
  const { showHiddenCalendarTargets, timeStepMinutes } = useSettings();
  const { openEventDialog, invalidateData } = useDialogState();
  const { notice, showNotice } = useCloseOnlyNotice();

  // Writable calendars that can host a new event: the sidebar-visible ones, plus
  // hidden ones when the "show hidden as targets" pref is on.
  const selectable = useMemo(
    () =>
      selectableEventCalendars(calendars, {
        selectedIds: selectedCalendarIds,
        includeHidden: showHiddenCalendarTargets,
      }),
    [calendars, selectedCalendarIds, showHiddenCalendarTargets],
  );
  const initial = useMemo(
    () => buildInitial(selectable, anchor, defaultDate),
    [selectable, anchor, defaultDate],
  );

  const [title, setTitle] = useState(initial.title);
  /**
   * Earlier appointments with this name.
   *
   * Picking one does NOT fill the quick-add: it opens the full editor already
   * filled from that appointment. A one-line capture form has nowhere to put a
   * description, a repetition or a reminder, and the whole point of accepting
   * an offer is that all of it comes along.
   */
  const titleMatches = useTitleSuggestions(title, 'events', isOpen);
  const titleOptions = useMemo(
    () =>
      offerOptions(
        rankEventSuggestions(titleMatches, title, offerUsable(calendars)),
        (e) => e.calendar_id,
        calendars,
        (name) => t('suggestions.hintReadOnly', { name }),
      ),
    [titleMatches, title, calendars, t],
  );
  const [date, setDate] = useState(initial.date);
  const [time, setTime] = useState(initial.time);
  const [calendarId, setCalendarId] = useState(initial.calendarId);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // Live mirrors for the pristine check — refs so the reset effect reads the
  // CURRENT fields without listing them as deps (which would defeat the guard).
  const titleRef = useRef(title);
  titleRef.current = title;
  const dateRef = useRef(date);
  dateRef.current = date;
  const timeRef = useRef(time);
  timeRef.current = time;
  const calendarIdRef = useRef(calendarId);
  calendarIdRef.current = calendarId;
  const appliedInitialRef = useRef<Initial | null>(null);
  /**
   * Whether the user MOVED the calendar picker, recorded when they do it.
   *
   * This used to be inferred by comparing the picker's value with the
   * re-derived default — but that default moves on its own. The catalog
   * arrives after the dialog opens, a background refresh re-derives it, the
   * sidebar selection changes: any of those can make an untouched picker
   * differ from the current default, and the dialog would then report a
   * choice the user never made, so an offer's calendar stopped travelling
   * into the editor. A fact beats a guess.
   */
  const calendarPickedRef = useRef(false);

  // `initial` is a useMemo over `selectable` (calendars + selection), so it
  // re-derives identity on every background catalog refresh while the dialog is
  // open. Re-applying it then wiped the title the user was typing. The guard is
  // PER FIELD: adopt a re-derived value only for a field the user hasn't touched
  // (its live value still equals the last one we applied). This lets a
  // late-arriving default calendar populate an untouched picker on a cold open
  // even after the user has typed a title — an all-or-nothing guard would leave
  // the required calendar empty and block submit.
  useEffect(() => {
    if (!isOpen) {
      appliedInitialRef.current = null;
      calendarPickedRef.current = false;
      return;
    }
    const b = appliedInitialRef.current;
    if (b === null) {
      appliedInitialRef.current = { ...initial };
      setTitle(initial.title);
      setDate(initial.date);
      setTime(initial.time);
      setCalendarId(initial.calendarId);
      setError(null);
      return;
    }
    if (titleRef.current === b.title) {
      b.title = initial.title;
      setTitle(initial.title);
    }
    if (dateRef.current === b.date) {
      b.date = initial.date;
      setDate(initial.date);
    }
    if (timeRef.current === b.time) {
      b.time = initial.time;
      setTime(initial.time);
    }
    // A picker the user moved is theirs; a late default must not slide under
    // it, however untouched it looks by value alone.
    if (!calendarPickedRef.current && calendarIdRef.current === b.calendarId) {
      b.calendarId = initial.calendarId;
      setCalendarId(initial.calendarId);
    }
  }, [isOpen, initial]);

  const onSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault();
      const trimmed = title.trim();
      if (!trimmed) {
        setError(t('dialogs.event.titleRequired'));
        return;
      }
      if (!calendarId) {
        setError(t('dialogs.event.calendarRequired'));
        return;
      }
      // The device's zone as the core gives it for this calendar, at both
      // edges, or none (E1, T10); the editor asks the same.
      const zones = newEventZones(calendars.find((c) => c.id === calendarId));
      // Read on the clock the event gets, as the editor reads it: a time that
      // clock skips is refused with the editor's words (H5).
      const typed = newEventStart(date, time, zones.tzid);
      if (typed.kind === 'gap') {
        setError(gapMessage(typed, i18n.language, t));
        return;
      }
      if (typed.kind !== 'at') {
        setError(t('dialogs.event.dateInvalid'));
        return;
      }
      const start = new Date(typed.at).toISOString();
      const end = new Date(new Date(start).getTime() + 60 * 60 * 1000).toISOString();

      setSubmitting(true);
      try {
        const created = await apiCreateEvent({
          calendar_id: calendarId,
          title: trimmed,
          description: null,
          location: null,
          start,
          end,
          all_day: false,
          recurrence: null,
          ...zones,
          color_label: null,
          reminders: [],
          sound: null,
          attendees: [],
          // No reminder field here, so the calendar's default-reminder mode
          // decides whether the new appointment carries the defaults.
          use_calendar_defaults: true,
          may_wait: true,
        });
        const said = t('dialogs.event.created', { title: trimmed });
        announce(await withWaiting(said, [created], t));
        onClose();
      } catch (err) {
        // Something stands that saving again would write twice: an item saved
        // without one of its follow-up steps (273). Said in place of the
        // form, which only closes, and the data reloads.
        if (eventWriteLeftover(err)) {
          invalidateData();
          showNotice(eventWriteErrorMessage(err, t));
          return;
        }
        setError(eventWriteErrorMessage(err, t));
      } finally {
        setSubmitting(false);
      }
    },
    [title, calendarId, calendars, date, time, announce, onClose, t, i18n, invalidateData, showNotice],
  );

  const openFullDialog = useCallback(() => {
    // Hand off by REPLACING the quick-add frame (not close()+push): the editor
    // then inherits the quick-add's trigger, so closing it returns focus to the
    // calendar grid / day the user activated — not the view's first focusable.
    openEventDialog(null, {
      calendarId: calendarId || undefined,
      defaultDate: date || undefined,
      // Carry the in-progress title AND picked time over so neither is lost on
      // the hand-off.
      defaultTime: time || undefined,
      defaultTitle: title || undefined,
      replace: true,
    });
  }, [openEventDialog, calendarId, date, time, title]);

  if (notice) {
    return (
      <CloseOnlyNotice
        title={t('dialogs.quickAdd.title')}
        sentence={notice}
        onClose={onClose}
        className="modal--form modal--narrow"
      />
    );
  }

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.quickAdd.title')}
      className="modal--form modal--narrow"
      dismissOnBackdrop={false}
    >
      <form onSubmit={onSubmit} className="form">
        <TitleSuggestBox
          label={t('dialogs.event.fields.title')}
          value={title}
          onChange={setTitle}
          options={titleOptions}
          onAccept={(key) => {
            // By calendar AND id: the same id can sit in two calendars, and
            // the offer named one of them.
            const source = findOffer(titleMatches, key, (e) => e.calendar_id);
            if (!source) return;
            // `replace`, like "weitere Details": the editor inherits this
            // dialog's frame, so closing it returns focus where the quick-add
            // was opened from rather than to a dialog that is already gone.
            openEventDialog(null, {
              // An empty picker hands over nothing, not '' — the editor would
              // take '' for a choice and open on its placeholder.
              calendarId: calendarId || undefined,
              defaultDate: date,
              defaultTime: time,
              defaultTitle: source.title,
              prefillFrom: source,
              // A calendar the user moved this dialog's picker to, and left on
              // something other than the default it showed, outranks the one
              // the earlier appointment lived on (decision 160). Compared with
              // the default AS SHOWN: once picked, the baseline stops following
              // the late defaults (see `calendarPickedRef`).
              targetPinned: pickedOverOffer(
                calendarPickedRef.current,
                calendarId,
                appliedInitialRef.current?.calendarId,
              ),
              replace: true,
            });
          }}
          required
        />

        <div className="form__row">
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.event.fields.startDate')}
            </span>
            <input
              type="date"
              value={date}
              onChange={(e) => setDate(e.target.value)}
              required
            />
            <QuickDateButton onPick={setDate} />
          </label>
          <label className="form__field">
            <span className="form__label">
              {t('dialogs.event.fields.startTime')}
            </span>
            <input
              type="time"
              value={time}
              step={timeInputStep(time, timeStepMinutes)}
              onChange={(e) => setTime(e.target.value)}
              required
            />
          </label>
        </div>

        <label className="form__field">
          <span className="form__label">
            {t('dialogs.event.fields.calendar')}
          </span>
          <select
            value={calendarId}
            onChange={(e) => {
              calendarPickedRef.current = true;
              setCalendarId(e.target.value);
            }}
            required
          >
            <option value="" disabled>
              {t('dialogs.event.pickCalendar')}
            </option>
            {selectable.map((cal) => (
              <option key={cal.id} value={cal.id}>
                {cal.name}
              </option>
            ))}
          </select>
        </label>

        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        <div className="form__actions">
          <button
            type="button"
            onClick={openFullDialog}
            aria-disabled={submitting || undefined}
            className="form__action"
          >
            {t('dialogs.quickAdd.moreDetails')}
          </button>
          <button
            type="button"
            onClick={onClose}
            aria-disabled={submitting || undefined}
            className="form__action"
          >
            {t('dialogs.cancel')}
          </button>
          <button
            type="submit"
            aria-disabled={submitting || undefined}
            className="form__action form__action--primary"
          >
            {t('dialogs.create')}
          </button>
        </div>
      </form>
    </Modal>
  );
}

interface Initial {
  title: string;
  date: string;
  time: string;
  calendarId: string;
}

function buildInitial(
  calendars: { id: string }[],
  anchor: Date,
  defaultDate?: string,
): Initial {
  // Same default-time policy as the full dialog: next :00/:30 slot when
  // the focused day is today, 09:00 otherwise. An activated calendar day
  // (`defaultDate`) overrides the view's focused day when present.
  const { start } = defaultNewEventTimes(
    defaultDate || dateInput(anchor),
    new Date(),
  );
  return {
    title: '',
    date: dateInput(start),
    time: timeInput(start),
    calendarId: calendars[0]?.id ?? '',
  };
}
