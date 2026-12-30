import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type FocusEvent,
  type FormEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  askAndRemoveEvent,
  carryChange,
  fromFile,
  importedAs,
  importList,
  importWaits,
  meetingPlace,
  offerOptions,
  openedRow,
  pendingEditorNote,
  SAVE_QUESTION,
  saveEventForm,
  say,
  type Asker,
  type CameIn,
  type ChangeToCarry,
  type EdgeShown,
  type EdgeZoneShown,
  type EventFormChange,
  type InvitationWay,
  type Message,
  type OpenEditor,
  type OpenForm,
  type RepeatFieldShown,
  type Sentence,
  type TimePart,
  type TypedTime,
  type ZoneEdge,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { FocusableNote } from '../a11y/FocusableNote';
import { focusReturned } from '../a11y/focusReturned';
import { keepingCaret } from '../a11y/keepingCaret';
import type { CalendarEvent, EventRepeatChange } from '../api/types';
import { useDateFormat } from '../intl/dateFormat';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { timeInputStep } from '../state/timeStep';
import { useEventAnswers } from '../state/useEventAnswers';
import { useQuestions } from '../state/useQuestions';
import { useSettings } from '../state/useSettings';
import { useTitleSuggestions } from '../state/useTitleSuggestions';
import { AttendeePicker, type GuestEntry } from './AttendeePicker';
import { AvailabilityCheck } from './AvailabilityCheck';
import { CloseOnlyNotice } from './CloseOnlyNotice';
import { ColorLabelSelect } from './ColorLabelSelect';
import { ConferenceSection } from './ConferenceSection';
import { DescriptionLinks } from './DescriptionLinks';
import { MeetingControls } from './MeetingControls';
import { Modal } from './Modal';
import { ReadOnlyText } from './ReadOnlyText';
import { RecurrenceSelector } from './RecurrenceSelector';
import { RemindersEditor } from './RemindersEditor';
import { SignatureButton } from './SignatureButton';
import { SoundPrefField } from './SoundPrefField';
import { TitleSuggestBox } from './TitleSuggestBox';
import { useStepWriteWait } from './useStepWriteWait';
import { YourAnswer } from './YourAnswer';
import { ZonePicker } from './ZonePicker';

export interface EventDialogProps {
  onClose: () => void;
  /** What it was opened with. It has what was typed too, for as long as it is open. */
  editor: OpenEditor;
  /** What there is to say of the file an event is from. */
  importNote?: string | null;
  /** Told once the event of a file was created. */
  onImported?: (came: CameIn) => void;
}

/** Creates an event, changes one, or shows one (DESIGN.md §7.2). */
export function EventDialog({ editor, ...rest }: EventDialogProps) {
  if ('birthday' in editor) {
    return <BirthdayDialog event={editor.birthday} onClose={rest.onClose} />;
  }
  return <EventFormDialog open={editor.form} {...rest} />;
}

/** A birthday comes from its contact (DESIGN.md §10.3), so there is nothing to edit. */
function BirthdayDialog({ event, onClose }: { event: CalendarEvent; onClose: () => void }) {
  const { t } = useTranslation();
  return (
    <Modal
      isOpen
      onClose={onClose}
      title={t('dialogs.event.birthdayTitle')}
      className="modal--form modal--birthday"
    >
      <div className="form">
        <FocusableNote className="modal-birthday__name">{event.title}</FocusableNote>
        {event.description && (
          <FocusableNote className="form__hint">
            {t('dialogs.event.birthdayAge', { age: event.description })}
          </FocusableNote>
        )}
        <FocusableNote className="form__hint">{t('dialogs.event.birthdayHint')}</FocusableNote>
        <div className="form__actions">
          <button
            type="button"
            className="form__action form__action--primary"
            onClick={onClose}
          >
            {t('dialogs.event.birthdayClose')}
          </button>
        </div>
      </div>
    </Modal>
  );
}

/** What the core says, in the language of the app. */
function useWords(): (said: Sentence | Message) => string {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  return useCallback(
    (said) => say(Array.isArray(said) ? said : [said], t, language),
    [t, language],
  );
}

const STOPS = ['input', 'textarea', 'select', 'button'];

/**
 * Keeps the focus in a form whose fields are replaced while it is in them: a field by one to
 * read, a button by nothing. On the page's body the screen reader would leave the dialog's
 * application mode. It goes to what stands in the same `data-part`, else to the title.
 */
function useFocusInForm() {
  const formRef = useRef<HTMLFormElement>(null);
  const partRef = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (partRef.current === null) return;
    const { activeElement: at, body } = document;
    if (at !== null && at !== body) return;
    const first = (part: string) =>
      formRef.current?.querySelector<HTMLElement>(
        STOPS.map((stop) => `[data-part="${part}"] ${stop}`).join(', '),
      );
    (first(partRef.current) ?? first('title'))?.focus({ preventScroll: true });
  });
  const onFocus = useCallback((e: FocusEvent<HTMLElement>) => {
    partRef.current = e.target.closest<HTMLElement>('[data-part]')?.dataset.part ?? 'title';
  }, []);
  return { formRef, onFocus };
}

function ReadOnlyField({ label, value }: { label: string; value: string }) {
  return (
    <label className="form__field">
      <span className="form__label">{label}</span>
      <input type="text" readOnly value={value} />
    </label>
  );
}

function EventFormDialog({
  open,
  onClose,
  importNote,
  onImported,
}: Omit<EventDialogProps, 'editor'> & { open: OpenForm }) {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  const words = useWords();
  const announce = useAnnouncer();
  const { openSendInvitation, askForInvitation, invalidateData } = useDialogState();
  const { colorLabels } = useCalendarStore();
  const { form, given, shown, note } = useSyncExternalStore(open.onChange, open.read);
  const { on } = given;
  const event = useMemo(() => openedRow(on), [on]);
  const isToRead = shown.is_to_read;
  const answers = useEventAnswers(on);

  const { begin, questionDialog } = useQuestions();
  const turn = useCallback(
    (change: EventFormChange, tell: (words: string) => void = announce) =>
      open.turn(change, { t, language, begin, tell }),
    [open, t, language, begin, announce],
  );

  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ said: string; goOn: () => Promise<void> } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const { waitDialog, wait, readWait } = useStepWriteWait();
  const { formRef, onFocus } = useFocusInForm();
  const startZoneRef = useRef<HTMLButtonElement>(null);
  const guestEntry = useRef<GuestEntry>(null);
  const descriptionId = useId();
  const guestsId = useId();

  // Whoever closed the editor is not asked any more, and is shown no notice.
  const isOpen = useRef(true);
  useEffect(() => {
    isOpen.current = true;
    return () => {
      isOpen.current = false;
    };
  }, []);

  // An event of a file: what its calendar takes it as (DESIGN-file-import.md, I6).
  const item = on.opens === 'file' ? on.item : null;
  const importing = useMemo(() => importList(item ? [item] : []), [item]);
  const file = useSyncExternalStore(importing.onChange, importing.read);
  useEffect(() => {
    if (item && form.calendar_id) importing.into(form.calendar_id);
  }, [item, importing, form.calendar_id]);
  // The list looks into the calendar chosen before, until the effect above has run.
  const becomes = item && file.calendarId === form.calendar_id ? importedAs(importing) : null;
  useEffect(() => {
    if (becomes !== null && becomes !== form.becomes) turn({ set: 'becomes', to: becomes });
  }, [becomes, form.becomes, turn]);
  const kept = file.rows?.get(0)?.kept;
  const keptNote = kept ? words(kept) : null;
  const saidKept = useRef<string | null>(null);
  useEffect(() => {
    if (keptNote && saidKept.current !== keptNote) announce(keptNote);
    saidKept.current = keptNote;
  }, [keptNote, announce]);

  const earlier = useTitleSuggestions(form.title, 'events', on.opens === 'new');
  const offers = useMemo(() => offerOptions(earlier, t), [earlier, t]);

  // Each arrow in the field for the repeat is a change, and one that starts or ends a series
  // can put the times on another clock. That is said once, when the field is left (134a).
  const repeatRef = useRef<{ clock: string; said: string } | null>(null);
  const clockNow = () => JSON.stringify(open.read().form.times.start_clock);
  const sayRepeat = () => {
    const held = repeatRef.current;
    repeatRef.current = null;
    if (held?.said && held.clock !== clockNow()) announce(held.said);
  };

  /** Ask whether the other copies of the event follow; the form stays until that is through. */
  const carry = async (change: ChangeToCarry) => {
    const run = isOpen.current ? begin() : null;
    if (run === null) return;
    const said = await carryChange(change, t, language, {
      asker: run,
      begins: () => announce(t('dialogs.eventGroupCarry.carrying')),
      wait: async (inSteps, call) => {
        if (inSteps) await focusReturned();
        return wait(inSteps, call);
      },
    });
    if (said) announce(said);
  };

  /** Whether its calendar has the event of a file already is not known yet. */
  const isStillAsked = () => {
    const calendar = given.calendars.find(({ id }) => id === form.calendar_id)?.name ?? '';
    const why = item && importWaits(importing, calendar, t);
    if (why === null) return false;
    setError(why);
    // Asked once more where that failed.
    if (form.calendar_id) importing.into(form.calendar_id);
    return true;
  };

  const save = async () => {
    if (submitting) return;
    sayRepeat();
    setError(null);
    if (guestEntry.current?.settle() === false) return;
    if (isStillAsked()) return;
    const run = begin();
    if (run === null) return;
    setSubmitting(true);
    try {
      const asker: Asker = {
        async ask(question) {
          if (!isOpen.current) return null;
          const choice = await run.ask(question);
          // Where the zone was a reason, the way on is another one. Two frames later, as the
          // question gives the focus back first.
          const isOfZone =
            question.id === 'keep-zone' ||
            (question.id === SAVE_QUESTION && open.read().shown.is_zone_refused);
          if (choice === null && isOfZone) {
            void focusReturned().then(() => startZoneRef.current?.focus({ preventScroll: true }));
          }
          return choice;
        },
        done: run.done,
      };
      const held = fromFile(importing)?.held ?? null;
      const told = await saveEventForm(open, held, { t, language, asker }, {
        read: readWait,
        write: async (inSteps, call) => {
          if (inSteps) await focusReturned();
          return wait(inSteps, call);
        },
      });
      if (told === null) return;
      const { said, stands, answer } = told;
      // One of a file that may stand is not offered again by its list.
      if (item && (stands !== 'nothing' || answer?.may_stand)) {
        onImported?.(answer?.may_stand ? 'in_part' : 'whole');
      }
      if (stands === 'nothing') {
        setError(said);
        return;
      }
      const goOn = async () => {
        if (answer?.carry) await carry(answer.carry);
        onClose();
        if (answer && answer.to_send.length > 0) openSendInvitation(answer.to_send);
      };
      if (!answer?.notice) {
        announce(said);
        await goOn();
      } else if (isOpen.current) {
        setNotice({ said, goOn });
      } else {
        announce(said);
      }
    } finally {
      run.done();
      setSubmitting(false);
    }
  };

  const remove = async () => {
    if (!event || submitting) return;
    const asker = begin();
    if (asker === null) return;
    setError(null);
    setSubmitting(true);
    // How much of its series is meant was said before.
    const reach = on.opens === 'stored' && on.slot !== null ? form.scope : undefined;
    const removal = await askAndRemoveEvent(event, { asker, t, language, reach });
    setSubmitting(false);
    if (removal === null) return;
    if (!removal.removed) {
      setError(removal.said);
      return;
    }
    announce(removal.said);
    onClose();
  };

  // Closing the notice goes on, once.
  const isLeaving = useRef(false);
  if (notice) {
    return (
      <>
        <CloseOnlyNotice
          title={words(shown.title)}
          sentence={notice.said}
          onClose={() => {
            if (isLeaving.current) return;
            isLeaving.current = true;
            void notice.goOn();
          }}
        />
        {waitDialog}
        {questionDialog}
      </>
    );
  }

  const pendingNote = event && pendingEditorNote(t, event, 'event');
  const calendar = given.calendars.find((one) => one.id === form.calendar_id) ?? null;
  const onTime = (edge: ZoneEdge, part: TimePart, to: string) =>
    turn({ set: 'time', edge, part, to });

  return (
    <>
      <Modal
        isOpen
        // Not while it saves: that would leave a write running with nowhere to say how it
        // ended (210).
        onClose={() => {
          if (!submitting) onClose();
        }}
        title={words(shown.title)}
        className="modal--form"
        dismissOnBackdrop={false}
      >
        <form
          ref={formRef}
          onFocus={onFocus}
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            void save();
          }}
          className="form"
          // What is missing is said by the core, in the same words on both apps.
          noValidate
        >
          {/* What is to know before the first field comes first, so it is heard on open. */}
          {pendingNote && <FocusableNote className="form__hint">{pendingNote}</FocusableNote>}
          {shown.hint && (
            <FocusableNote className="form__hint form__hint--invitation">
              {words(shown.hint)}
            </FocusableNote>
          )}
          {importNote && <FocusableNote className="form__hint">{importNote}</FocusableNote>}
          {keptNote && <FocusableNote className="form__hint">{keptNote}</FocusableNote>}
          {on.opens === 'stored' && answers.yours && !shown.is_view_only && (
            <YourAnswer
              yours={answers.yours}
              on={on}
              scope={form.scope}
              note={shown.answer_note && words(shown.answer_note)}
              // What was changed besides is still to be saved.
              onAnswered={() =>
                isToRead || open.changed().is_changed ? invalidateData() : onClose()
              }
            />
          )}
          <div data-part="title" style={{ display: 'contents' }}>
            {isToRead ? (
              <ReadOnlyField label={t('dialogs.event.fields.title')} value={form.title} />
            ) : (
              <TitleSuggestBox
                label={t('dialogs.event.fields.title')}
                value={form.title}
                onChange={(title) => open.set({ title })}
                options={offers}
                onAccept={(key) => {
                  const source = earlier.find((offer) => offer.key === key)?.item;
                  return source ? open.fill(source, { t, language }) : null;
                }}
                required
              />
            )}
          </div>

          {shown.is_calendar_to_read ? (
            <ReadOnlyField
              label={t('dialogs.event.fields.calendar')}
              value={calendar?.name ?? ''}
            />
          ) : (
            <label className="form__field">
              <span className="form__label">{t('dialogs.event.fields.calendar')}</span>
              <select
                value={form.calendar_id}
                onChange={(e) => {
                  // What a save said of the calendar before does not speak of this one.
                  setError(null);
                  turn({ set: 'calendar', to: e.target.value });
                }}
                required
              >
                <option value="" disabled>
                  {t('dialogs.event.pickCalendar')}
                </option>
                {shown.calendars.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
              {note && <span className="form__hint">{note}</span>}
            </label>
          )}

          {!isToRead && (
            <label className="form__field form__field--inline">
              <input
                type="checkbox"
                checked={form.all_day}
                onChange={(e) => turn({ set: 'all_day', to: e.target.checked })}
              />
              <span>{t('dialogs.event.fields.allDay')}</span>
            </label>
          )}

          <EdgeFields
            edge="start"
            time={form.times.start}
            shown={shown.start}
            isAllDay={form.all_day}
            isToRead={isToRead}
            onTime={onTime}
            onZone={turn}
            zoneRef={startZoneRef}
          />
          <EdgeFields
            edge="end"
            time={form.times.end}
            shown={shown.end}
            isAllDay={form.all_day}
            isToRead={isToRead}
            onTime={onTime}
            onZone={turn}
          />
          {shown.times_notes.map(({ label, text }, at) => (
            <ReadOnlyText key={at} label={words(label)} value={words(text)} />
          ))}

          {!isToRead ? (
            <label className="form__field">
              <span className="form__label">{t('dialogs.event.fields.location')}</span>
              <input
                type="text"
                value={form.location}
                onChange={(e) => open.set({ location: e.target.value })}
                autoComplete="off"
              />
            </label>
          ) : (
            form.location.trim() !== '' && (
              <ReadOnlyField label={t('dialogs.event.fields.location')} value={form.location} />
            )
          )}

          {!isToRead ? (
            <div className="form__field">
              <label className="form__label" htmlFor={descriptionId}>
                {t('dialogs.event.fields.description')}
              </label>
              <textarea
                id={descriptionId}
                value={form.description}
                onChange={(e) => open.set({ description: e.target.value })}
                rows={4}
              />
              {/* Outside the label, or the field is called by the button's name as well. */}
              <SignatureButton
                boundTo={form.calendar_id}
                description={form.description}
                onChange={(description) => open.set({ description })}
              />
            </div>
          ) : (
            form.description.trim() !== '' && (
              <ReadOnlyText
                label={t('dialogs.event.fields.description')}
                value={form.description}
              />
            )
          )}
          <DescriptionLinks text={form.description} />
          {/* The meeting it has, whoever made it. */}
          <ConferenceSection location={form.location} description={form.description} />
          {/* The one Aperio makes. */}
          {!isToRead && (
            <MeetingControls
              place={meetingPlace({
                row: event,
                calendar: given.calendars.find((one) => one.id === event?.calendar_id),
                scope: event && on.opens === 'stored' && on.slot !== null ? form.scope : 'series',
              })}
              onEventChanged={(saved, ofSeries) =>
                keepingCaret(() => open.link(saved, ofSeries))
              }
            />
          )}

          {isToRead ? (
            form.attendees.map((guest, at) => (
              <ReadOnlyField
                key={at}
                label={t(
                  at === 0
                    ? 'dialogs.event.fields.attendees'
                    : 'dialogs.event.attendees.chipsLabel',
                )}
                value={guest}
              />
            ))
          ) : (
            <div className="form__field">
              <span className="form__label" id={guestsId}>
                {t('dialogs.event.fields.attendees')}
              </span>
              <AttendeePicker
                value={form.attendees}
                onChange={(to, tell) => turn({ set: 'guests', to }, tell)}
                labelledBy={guestsId}
                entryRef={guestEntry}
              />
            </div>
          )}

          {shown.ways.length > 0 && (
            <fieldset className="form__field">
              <legend className="form__label">{t('dialogs.event.invitationWay.legend')}</legend>
              <Radios<InvitationWay>
                name="event-invitation-way"
                options={shown.ways.map(({ way, ...option }) => ({ ...option, id: way }))}
                onChoose={(to) => turn({ set: 'way', to })}
              />
            </fieldset>
          )}
          {answers.guests && (
            <ReadOnlyText
              label={words(answers.guests.label)}
              value={answers.guests.lines.map(words).join('\n')}
            />
          )}
          {event && shown.sends_invitation && (
            <button
              type="button"
              className="form__action"
              onClick={() => {
                // The file says what is saved, and the dialog that sends it takes the place of
                // this one.
                const later = open.changed().sends_later;
                if (later) {
                  const why = words(later);
                  // The line is read only where it changes.
                  if (why === error) announce(why);
                  else setError(why);
                } else void askForInvitation(event);
              }}
            >
              {t('dialogs.sendInvitation.menu')}
            </button>
          )}
          {shown.asks_to_notify && (
            <label className="form__field form__field--inline">
              <input
                type="checkbox"
                checked={form.notify}
                onChange={(e) => open.set({ notify: e.target.checked })}
              />
              <span>{t('dialogs.event.fields.notifyAttendees')}</span>
            </label>
          )}
          {shown.notice && (
            <FocusableNote className="form__hint">{words(shown.notice)}</FocusableNote>
          )}
          {shown.checks_availability && (
            <AvailabilityCheck
              calendarId={form.calendar_id}
              guests={form.attendees}
              takesPlace={shown.takes_place}
            />
          )}

          {shown.has_color && (
            <label className="form__field">
              <span className="form__label">{t('dialogs.event.fields.colorLabel')}</span>
              <ColorLabelSelect
                value={form.color_label}
                onChange={(color_label) => open.set({ color_label })}
                labels={colorLabels}
                noneLabel={t('dialogs.event.noColorLabel')}
              />
            </label>
          )}

          <div
            data-part="repeat"
            style={{ display: 'contents' }}
            onFocus={(e) => {
              if (isRepeatSelect(e.target)) repeatRef.current = { clock: clockNow(), said: '' };
            }}
            onBlur={(e) => {
              if (isRepeatSelect(e.target)) sayRepeat();
            }}
          >
            <RepeatField
              shown={shown.repeat}
              onChange={(change) =>
                turn({ set: 'repeat', change }, (said) => {
                  if (repeatRef.current) repeatRef.current.said = said;
                  else announce(said);
                })
              }
            />
          </div>

          <RemindersEditor
            value={form.reminders}
            onChange={(to) => turn({ set: 'reminders', to })}
            of={{
              of: 'event',
              all_day: form.all_day,
              calendar,
              is_to_read: shown.is_view_only,
            }}
          />
          {shown.sound_of !== null && (
            <SoundPrefField of={{ of: 'item', id: shown.sound_of }} />
          )}

          {shown.scope.chosen && (
            <ReadOnlyField
              label={t('dialogs.event.scope.label')}
              value={words(shown.scope.chosen)}
            />
          )}
          {shown.scope.offered.length > 0 && (
            <fieldset className="form__field">
              <legend className="form__label">{t('dialogs.event.scope.label')}</legend>
              <Radios
                name="event-scope"
                options={shown.scope.offered.map(({ scope, ...option }) => ({
                  ...option,
                  id: scope,
                }))}
                onChoose={(to) => turn({ set: 'scope', to })}
              />
            </fieldset>
          )}
          {shown.scope.note && <p className="form__hint">{words(shown.scope.note)}</p>}

          {error && (
            <p role="alert" className="form__error">
              {error}
            </p>
          )}

          {/* Not disabled while it saves: the focus would drop to the page, and stay there
              where the save fails. */}
          <div className="form__actions">
            {event && !shown.is_view_only && (
              <button
                type="button"
                onClick={() => void remove()}
                aria-disabled={submitting || undefined}
                className="form__action form__action--danger"
              >
                {t('dialogs.event.delete')}
              </button>
            )}
            <button
              type="button"
              onClick={() => {
                if (!submitting) onClose();
              }}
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
              {event ? t('dialogs.save') : t('dialogs.create')}
            </button>
          </div>
        </form>
      </Modal>
      {waitDialog}
      {questionDialog}
    </>
  );
}

/** The field that says how often it repeats, among those that say more of it. */
function isRepeatSelect(target: EventTarget): boolean {
  if (!(target instanceof HTMLSelectElement)) return false;
  return target === target.closest('.recurrence')?.querySelector('select');
}

function Radios<T extends string>({
  name,
  options,
  onChoose,
}: {
  name: string;
  options: { id: T; label: Sentence; is_chosen: boolean }[];
  onChoose: (id: T) => void;
}) {
  const words = useWords();
  return options.map(({ id, label, is_chosen }) => (
    <label key={id} className="form__field form__field--inline">
      <input type="radio" name={name} checked={is_chosen} onChange={() => onChoose(id)} />
      <span>{words(label)}</span>
    </label>
  ));
}

/** The day, the time and the zone of the start or the end. */
function EdgeFields({
  edge,
  time,
  shown,
  isAllDay,
  isToRead,
  onTime,
  onZone,
  zoneRef,
}: {
  edge: ZoneEdge;
  time: TypedTime;
  shown: EdgeShown;
  isAllDay: boolean;
  isToRead: boolean;
  onTime: (edge: ZoneEdge, part: TimePart, to: string) => void;
  onZone: (change: EventFormChange) => void;
  zoneRef?: React.RefObject<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  const words = useWords();
  const fmt = useDateFormat();
  const { timeStepMinutes } = useSettings();
  const gapId = useId();
  const dateLabel = words(shown.date_label);
  const timeLabel = words(shown.time_label);

  const dayToRead = () => {
    const day = new Date(`${time.date}T00:00:00`);
    const date = Number.isNaN(day.getTime()) ? time.date : fmt.format(day, 'PPP');
    return isAllDay ? t('dialogs.event.invitation.allDayValue', { date }) : date;
  };

  return (
    <div data-part={edge} style={{ display: 'contents' }}>
      {isToRead ? (
        <>
          <ReadOnlyField label={dateLabel} value={dayToRead()} />
          {!isAllDay && <ReadOnlyField label={timeLabel} value={time.time} />}
        </>
      ) : (
        <div className="form__row">
          <label className="form__field">
            <span className="form__label">{dateLabel}</span>
            <input
              type="date"
              max="9999-12-31"
              value={time.date}
              onChange={(e) => onTime(edge, 'date', e.target.value)}
              required
            />
          </label>
          {!isAllDay && (
            <label className="form__field">
              <span className="form__label">{timeLabel}</span>
              <input
                type="time"
                value={time.time}
                step={timeInputStep(time.time, timeStepMinutes)}
                onChange={(e) => onTime(edge, 'time', e.target.value)}
                aria-invalid={shown.gap !== null || undefined}
                aria-describedby={shown.gap !== null ? gapId : undefined}
                required
              />
            </label>
          )}
        </div>
      )}
      {shown.gap && (
        <p id={gapId} className="form__error">
          {words(shown.gap)}
        </p>
      )}
      {shown.zone && (
        <ZoneField
          zone={shown.zone}
          buttonRef={zoneRef}
          onPick={(pick) => onZone({ set: 'zone', edge, pick })}
        />
      )}
    </div>
  );
}

/** A zone to choose, or to read. */
function ZoneField({
  zone,
  buttonRef,
  onPick,
}: {
  zone: EdgeZoneShown;
  buttonRef?: React.RefObject<HTMLButtonElement>;
  onPick: (pick: Extract<EventFormChange, { set: 'zone' }>['pick']) => void;
}) {
  const words = useWords();
  const announce = useAnnouncer();
  const [isPicking, setIsPicking] = useState(false);
  if (zone.list === null) {
    return <ReadOnlyText label={words(zone.label)} value={words(zone.zone)} />;
  }
  return (
    <div className="form__field">
      <button
        ref={buttonRef}
        type="button"
        className="form__action"
        aria-haspopup="dialog"
        onClick={() => {
          if (zone.waits) announce(words(zone.waits));
          else setIsPicking(true);
        }}
      >
        {words(zone.button)}
      </button>
      {isPicking && (
        <ZonePicker
          title={words(zone.label)}
          asked={zone.list}
          onPick={(pick) => {
            setIsPicking(false);
            // What the pick asks or says comes after the focus is back on the button.
            void focusReturned().then(() => onPick(pick));
          }}
          onCancel={() => setIsPicking(false)}
        />
      )}
    </div>
  );
}

/** How it repeats, to choose or to read. */
function RepeatField({
  shown,
  onChange,
}: {
  shown: RepeatFieldShown;
  onChange: (change: EventRepeatChange) => void;
}) {
  const { t } = useTranslation();
  const words = useWords();
  if (shown.is === 'unsaid') return null;
  if (shown.is === 'to_read') {
    return <ReadOnlyText label={t('dialogs.event.recurrence.label')} value={words(shown.text)} />;
  }
  return (
    <>
      {shown.beyond && (
        <ReadOnlyField label={words(shown.beyond.label)} value={words(shown.beyond.text)} />
      )}
      {shown.note && <FocusableNote className="form__hint">{words(shown.note)}</FocusableNote>}
      <RecurrenceSelector
        repeat={shown.repeat}
        shown={shown.fields}
        untilLabel={words(shown.until_label)}
        onChange={onChange}
      />
    </>
  );
}
