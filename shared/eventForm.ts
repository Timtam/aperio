// An event while it is written in an editor (`cal_core::event_form`). A plain field an editor
// sets itself; what takes others along it asks for here. Opening the editor and saving its
// form are the host's (`aperio_host::calls::event_editor`).

import { acting, type Became } from './acting';
import { isBirthdayEventId } from './birthdays';
import { coreRule } from './core';
import { readErrorMessage } from './errors';
import type { Waits } from './eventActions';
import type { EdgeShown } from './generated/EdgeShown';
import type { EdgeZoneShown } from './generated/EdgeZoneShown';
import type { EditScope } from './generated/EditScope';
import type { EventForm } from './generated/EventForm';
import type { EventFormChange } from './generated/EventFormChange';
import type { EventFormGiven } from './generated/EventFormGiven';
import type { EventFormOn } from './generated/EventFormOn';
import type { EventFormShown } from './generated/EventFormShown';
import type { EventFormTurn } from './generated/EventFormTurn';
import type { EventSaved } from './generated/EventSaved';
import type { EventTimes } from './generated/EventTimes';
import type { EventToOpen } from './generated/EventToOpen';
import type { FormCalendar } from './generated/FormCalendar';
import type { FormChanged } from './generated/FormChanged';
import type { Held } from './generated/Held';
import type { InvitationWay } from './generated/InvitationWay';
import type { NewToOpen } from './generated/NewToOpen';
import type { RepeatFieldShown } from './generated/RepeatFieldShown';
import type { RowOfCalendar } from './generated/RowOfCalendar';
import type { Said } from './generated/Said';
import type { TimePart } from './generated/TimePart';
import type { TypedTime } from './generated/TypedTime';
import type { ZoneEdge } from './generated/ZoneEdge';
import { noteUsed } from './homes';
import { hostCall } from './hostCall';
import {
  isProviderOverride,
  isSeriesOccurrence,
  localTimeZone,
  occurrenceIsoOf,
  occurrenceOfSeries,
  seriesIdOf,
} from './recurrence';
import { say } from './say';
import { noteSavedEvent } from './savedEventIds';
import { type Asker, through } from './steps';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type {
  EdgeShown,
  EdgeZoneShown,
  EditScope,
  EventForm,
  EventFormChange,
  EventFormGiven,
  EventFormOn,
  EventFormShown,
  EventFormTurn,
  EventSaved,
  EventTimes,
  EventToOpen,
  FormCalendar,
  FormChanged,
  InvitationWay,
  NewToOpen,
  RepeatFieldShown,
  RowOfCalendar,
  TimePart,
  TypedTime,
  ZoneEdge,
};

/** A row of a view, as an editor opens it. */
export const rowToOpen = (row: CalendarEvent): EventToOpen => ({
  opens: 'row',
  id: isProviderOverride(row) ? row.id : seriesIdOf(row),
  calendar_id: row.calendar_id,
  at: isSeriesOccurrence(row)
    ? occurrenceIsoOf(row)
    : isBirthdayEventId(row.id)
      ? row.start
      : null,
});

/** The row an editor was opened on, as a view has it; `null` for what is not stored yet. */
export function openedRow(on: EventFormOn): CalendarEvent | null {
  if (on.opens !== 'stored') return null;
  const { shown, slot } = on;
  const isPlace = slot !== null && !isProviderOverride(shown);
  return isPlace ? occurrenceOfSeries(shown, new Date(slot).toISOString()) : shown;
}

/** An open editor. A birthday nobody keeps an event for is only shown. */
export type OpenEditor = { form: OpenForm } | { birthday: CalendarEvent };

/** Why the calendar of the event it was filled from does not have it. */
export const filledNote = (editor: OpenEditor): string | null =>
  'form' in editor ? editor.form.read().note : null;

/** What an editor opens with, or why there is none. */
export type Opens = { editor: OpenEditor } | { why: string };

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
    if (step.step === 'refused') return { why: say(step.why, t, language) };
    if (step.is === 'birthday') return { editor: { birthday: step.event } };
    const { form, given, note } = step;
    return { editor: { form: holdForm({ form, given, note: note && say(note, t, language) }) } };
  } catch (err) {
    return { why: readErrorMessage(err, t) };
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
  turn(change: EventFormChange, by: FormHost): void;
  /** Fill it from an earlier event; what is said beside that. */
  fill(earlier: CalendarEvent, by: Pick<FormHost, 't' | 'language'>): string | null;
  /** A meeting was made or removed beside it, and `saved` came back. */
  link(saved: CalendarEvent, ofSeries: boolean): void;
  /** Whether something was changed since it was opened. A guest who `isTyped` and not
   *  entered counts too. */
  changed(isGuestTyped: boolean): FormChanged;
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

/** Hold the form an editor opened with. */
export function holdForm(opened: Omit<FormNow, 'shown'>): OpenForm {
  const listeners = new Set<() => void>();
  let now: FormNow = { ...opened, shown: eventFormShown(opened.form, opened.given) };
  /** The form nobody changed yet. */
  let untouched = opened.form;
  /** The last answer to `changed`, and what it was asked about: a screen asks at every
   *  drawing. */
  let answered: { of: unknown[]; is: FormChanged } | null = null;
  const put = (next: Partial<FormNow>) => {
    now = { ...now, ...next };
    if (next.form || next.given) now.shown = eventFormShown(now.form, now.given);
    for (const listener of [...listeners]) listener();
  };
  const turned = ({ form, said }: EventFormTurn, { t, language, tell }: FormHost) => {
    put({ form });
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
    turn(change, by) {
      if (change.set === 'calendar') put({ note: null });
      const nobodyAsked: Said = { answers: {}, go: false };
      // What a file's event is in its calendar comes by itself, and nobody has to save it.
      if (change.set === 'becomes') {
        const same = coreRule('event_form_with', untouched, change, now.given, nobodyAsked);
        if (same.step === 'done') untouched = same.form;
      }
      // At once: a field that is drawn with its old value first loses what is typed in it.
      const first = ask(change, nobodyAsked);
      if (first.step === 'done') {
        turned(first, by);
        return;
      }
      const { t, language, begin, tell } = by;
      if (first.step === 'refused') {
        tell(say(first.why, t, language));
        return;
      }
      const run = begin();
      if (run === null) return;
      let left = '';
      const asker: Asker = {
        ...run,
        async ask(question) {
          const taken = await run.ask(question);
          if (taken === null && question.left) left = say(question.left, t, language);
          return taken;
        },
      };
      void through((answers, go) => Promise.resolve(ask(change, { answers, go })), asker).then(
        (step) => {
          if (step?.step === 'done') turned(step, by);
          else if (step?.step === 'refused') tell(say(step.why, t, language));
          else if (left !== '') tell(left);
        },
      );
    },
    fill(earlier, { t, language }) {
      const filled = coreRule('event_form_filled', now.form, earlier, false, now.given);
      const note = filled.note && say(filled.note, t, language);
      put({ form: filled.form, note });
      return note;
    },
    link(saved, ofSeries) {
      const linked = (form: EventForm) =>
        coreRule('event_form_linked', form, saved, ofSeries, now.given);
      // The link is stored, and nothing you still have to save.
      untouched = linked(untouched).form;
      const { form, on } = linked(now.form);
      put({ form, given: { ...now.given, on } });
    },
    changed(isGuestTyped) {
      const { form, given } = now;
      const of = [form, untouched, given, isGuestTyped];
      if (!answered?.of.every((one, at) => one === of[at])) {
        const is = coreRule('event_form_changed', form, untouched, given, isGuestTyped);
        answered = { of, is };
      }
      return answered.is;
    },
    settle: (form) => put({ form }),
  };
}

/** The question before a save, which names all it loses. */
export const SAVE_QUESTION = 'save';

/** Save an open form; `null` where you did not agree to what that loses. `held`: what its
 *  calendar was found to have of a file's event already. */
export async function saveEventForm(
  open: OpenForm,
  held: Held | null,
  { t, language, asker }: { t: Translate; language: string; asker: Asker },
  waits: Waits<EventSaved>,
): Promise<Became<EventSaved> | null> {
  const { form, given } = open.read();
  const checked = await through(
    (answers, go) =>
      Promise.resolve(coreRule('event_form_checked', form, given, { answers, go })),
    asker,
  );
  if (checked === null) return null;
  if (checked.step === 'refused') {
    return { said: say(checked.why, t, language), stands: 'nothing', answer: null };
  }
  const { step: _, ...settled } = checked;
  // An editor that stays open has the answers in its fields.
  open.settle(settled);
  const { on, device } = given;
  const shown = on.opens === 'stored' ? on.shown : null;
  const isElsewhere = shown !== null && shown.calendar_id !== settled.calendar_id;
  const readsSeries = isElsewhere || (shown !== null && settled.scope === 'this_and_future');
  const into = given.calendars.find(({ id }) => id === settled.calendar_id);
  const invited_last = into?.invitation_way ?? null;
  const save = { form: settled, on, device, held, invited_last };
  const told = await acting(t, language).asked((said, inSteps) => {
    const call = () => hostCall('save_event', { save, said, language });
    if (said.go) return waits.write(inSteps, call);
    return readsSeries ? waits.read(call) : call();
  }, asker);
  const written = told?.answer?.written;
  if (written?.part === 'new') noteUsed('calendars', settled.calendar_id);
  if (shown !== null) {
    const isWhole = written?.part === 'whole' || written?.part === 'from_first';
    const { calendar_id } = shown;
    noteSavedEvent({ id: seriesIdOf(shown), calendar_id }, isWhole ? written.saved : written?.head);
  }
  return told;
}
