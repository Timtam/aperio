// An event while it is written in an editor (`cal_core::event_form`). A plain field an editor
// sets itself; what takes others along it asks for here. Opening the editor and saving its
// form are the host's (`aperio_host::calls::event_editor`).

import { acting, type Became } from './acting';
import { coreRule } from './core';
import { errorMessage } from './errors';
import type { Waits } from './eventActions';
import type { EventEditor } from './generated/EventEditor';
import type { EventForm } from './generated/EventForm';
import type { EventFormChange } from './generated/EventFormChange';
import type { EventFormGiven } from './generated/EventFormGiven';
import type { EventFormOn } from './generated/EventFormOn';
import type { EventFormShown } from './generated/EventFormShown';
import type { EventFormTurn } from './generated/EventFormTurn';
import type { EventSaved } from './generated/EventSaved';
import type { EventToOpen } from './generated/EventToOpen';
import type { FormCalendar } from './generated/FormCalendar';
import type { FormChanged } from './generated/FormChanged';
import type { Held } from './generated/Held';
import type { NewToOpen } from './generated/NewToOpen';
import type { RowOfCalendar } from './generated/RowOfCalendar';
import type { Said } from './generated/Said';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import {
  isProviderOverride,
  isSeriesOccurrence,
  localTimeZone,
  occurrenceIsoOf,
  seriesIdOf,
} from './recurrence';
import { say } from './say';
import { noteSavedEvent } from './savedEventIds';
import { type Asker, through } from './steps';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type {
  EventEditor,
  EventForm,
  EventFormChange,
  EventFormGiven,
  EventFormOn,
  EventFormShown,
  EventFormTurn,
  EventToOpen,
  FormCalendar,
  FormChanged,
  NewToOpen,
  RowOfCalendar,
};

/** A row of a view, as an editor opens it. */
export const rowToOpen = (row: CalendarEvent): EventToOpen => ({
  opens: 'row',
  id: isProviderOverride(row) ? row.id : seriesIdOf(row),
  calendar_id: row.calendar_id,
  at: isSeriesOccurrence(row) ? occurrenceIsoOf(row) : row.start,
});

/** What an editor opens with, or why there is none. */
export type Opens = { editor: EventEditor } | { why: string };

/** Open an editor; `null` where you did not say how much of a series you mean. */
export async function openEvent(
  open: EventToOpen,
  t: Translate,
  language: string,
  asker: Asker,
): Promise<Opens | null> {
  const device = localTimeZone();
  try {
    const step = await through(
      (answers, go) => hostCall('open_event', { open, said: { answers, go }, device, language }),
      asker,
    );
    if (step === null) return null;
    return step.step === 'done' ? { editor: step } : { why: say(step.why, t, language) };
  } catch (err) {
    return { why: errorMessage(err, t) };
  }
}

/** What an editor shows of its form. */
export const eventFormShown = (form: EventForm, given: EventFormGiven): EventFormShown =>
  coreRule('event_form_shown', form, given);

/** The fields an editor sets itself. */
export type PlainFields = Partial<
  Pick<EventForm, 'title' | 'location' | 'description' | 'color_label' | 'notify'>
>;

/** A form while its editor is open. */
export interface FormNow {
  form: EventForm;
  given: EventFormGiven;
  shown: EventFormShown;
  /** Why the calendar of the event it was filled from does not have it. */
  note: string | null;
}

/** Holds the form of one open editor. */
export interface OpenForm {
  read(): FormNow;
  onChange(listener: () => void): () => void;
  set(fields: PlainFields): void;
  /** A change that takes other fields along, at once unless it has to ask. What is said of
   *  it, or why it cannot be, goes to `tell`. */
  turn(change: EventFormChange): void;
  /** Fill it from an earlier event; what is said beside that. */
  fill(earlier: CalendarEvent): string | null;
  /** A meeting was made or removed beside it, and `saved` came back. */
  link(saved: CalendarEvent, ofSeries: boolean): void;
  /** Whether something was changed since it was opened. */
  changed(): FormChanged;
  /** The form as answers left it. */
  settle(form: EventForm): void;
}

/** What an editor does for its form. */
export interface FormHost {
  t: Translate;
  language: string;
  /** Asks what a change has to know; `null` while something else is asked. */
  begin(): Asker | null;
  tell(words: string): void;
}

/** Hold the form an editor opened with. `host` is read anew each time. */
export function holdForm(
  opened: { form: EventForm; given: EventFormGiven; note: string | null },
  host: () => FormHost,
): OpenForm {
  const listeners = new Set<() => void>();
  let now: FormNow = { ...opened, shown: eventFormShown(opened.form, opened.given) };
  const put = (next: Partial<FormNow>) => {
    now = { ...now, ...next };
    if (next.form || next.given) now.shown = eventFormShown(now.form, now.given);
    for (const listener of [...listeners]) listener();
  };
  const turned = ({ form, said }: EventFormTurn) => {
    put({ form });
    const { t, language, tell } = host();
    const words = say(said, t, language);
    if (words !== '') tell(words);
  };
  const ask = (change: EventFormChange, said: Said) =>
    coreRule('event_form_with', now.form, change, now.given, said);
  return {
    read: () => now,
    onChange(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    set(fields) {
      // Nothing that is shown beside them follows from these.
      now = { ...now, form: { ...now.form, ...fields } };
      for (const listener of [...listeners]) listener();
    },
    turn(change) {
      if (change.set === 'calendar') put({ note: null });
      // At once: a field that is drawn with its old value first loses what is typed in it.
      const first = ask(change, { answers: {}, go: false });
      if (first.step === 'done') {
        turned(first);
        return;
      }
      const { t, language, begin, tell } = host();
      if (first.step === 'refused') {
        tell(say(first.why, t, language));
        return;
      }
      const asker = begin();
      if (asker === null) return;
      void through((answers, go) => Promise.resolve(ask(change, { answers, go })), asker).then(
        (step) => {
          if (step?.step === 'done') turned(step);
          else if (step?.step === 'refused') tell(say(step.why, t, language));
        },
      );
    },
    fill(earlier) {
      const { t, language } = host();
      const filled = coreRule('event_form_filled', now.form, earlier, false, now.given);
      const note = filled.note && say(filled.note, t, language);
      put({ form: filled.form, note });
      return note;
    },
    link(saved, ofSeries) {
      const { form, on } = coreRule('event_form_linked', now.form, saved, ofSeries, now.given);
      put({ form, given: { ...now.given, on } });
    },
    changed: () => coreRule('event_form_changed', now.form, opened.form, now.given),
    settle: (form) => put({ form }),
  };
}

/** The question before a save, which names all it loses. */
export const SAVE_QUESTION = 'save';

/** What became of a form that was to be saved. */
export interface FormSaved {
  /** The form as your answers left it, for an editor that stays open. */
  form: EventForm;
  /** Why it was not even sent. */
  why?: string;
  told?: Became<EventSaved>;
}

/** Save a form; `null` where you did not agree to what that loses. `held`: what its calendar
 *  was found to have of a file's event already. */
export async function saveEventForm(
  form: EventForm,
  given: EventFormGiven,
  held: Held | null,
  t: Translate,
  language: string,
  asker: Asker,
  waits: Waits<EventSaved>,
): Promise<FormSaved | null> {
  const checked = await through(
    (answers, go) =>
      Promise.resolve(coreRule('event_form_checked', form, given, { answers, go })),
    asker,
  );
  if (checked === null) return null;
  if (checked.step === 'refused') return { form, why: say(checked.why, t, language) };
  const { step: _, ...settled } = checked;
  const { on, device } = given;
  const shown = on.opens === 'stored' ? on.shown : null;
  const isElsewhere = shown !== null && shown.calendar_id !== settled.calendar_id;
  const readsSeries = isElsewhere || (shown !== null && settled.scope === 'this_and_future');
  const save = { form: settled, on, device, held };
  const told = await acting(t, language).asked((said, inSteps) => {
    const call = () => hostCall('save_event', { save, said, language });
    if (said.go) return waits.write(inSteps, call);
    return readsSeries ? waits.read(call) : call();
  }, asker);
  if (told === null) return null;
  const written = told.answer?.written;
  if (written?.part === 'new') noteUsed('calendars', settled.calendar_id);
  if (shown !== null) {
    const isWhole = written?.part === 'whole' || written?.part === 'from_first';
    const { calendar_id } = shown;
    noteSavedEvent({ id: seriesIdOf(shown), calendar_id }, isWhole ? written.saved : written?.head);
  }
  return { form: settled, told };
}
