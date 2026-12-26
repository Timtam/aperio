// "Duplicate" on an appointment: a copy in its own calendar, with no dialog.
//
// Any row of a series duplicates the whole series from its own start (decision
// 260), as a copy into the same calendar does. What the copy loses of the
// original is asked first, and what was asked about is what is written. Both
// frontends run this one flow with their own calls, question and announcer.

import { eventWriteErrorMessage, eventWriteLeftover } from './eventWriteError';
import { writeFailureSentence } from './errors';
import { intoCalendarFailureText, IntoCalendarRefusedError } from './intoCalendar';
import { eventMoveQuestion } from './saveAnyway';
import { shownInNotice } from './stepWrite';
import {
  type AnewEvent,
  type AnewSource,
  type AnewTarget,
  type AnewWrite,
  type PreparedAnew,
  SeriesNotLoadedError,
} from './writtenAnew';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The question before a duplicate that loses something of the original. */
export type DuplicateQuestion = NonNullable<ReturnType<typeof eventMoveQuestion>>;

/** The calendar the appointment is in, by its row. */
export type DuplicateCalendar = AnewSource &
  AnewTarget &
  NonNullable<Parameters<typeof eventMoveQuestion>[0]['target']> & { read_only?: boolean };

/** An appointment as a view shows it. */
export type DuplicateEvent = AnewEvent &
  Parameters<typeof eventMoveQuestion>[0]['prepared']['row'] & { title: string };

/** What the flow needs from the surface it runs in. */
export interface DuplicateSurface<E> {
  t: Translate;
  /** Read the appointment as it is written (`prepareAnew`), behind "please
   *  wait" where that takes long. */
  prepare(event: E, as: AnewWrite): Promise<PreparedAnew<E>>;
  /** `null` where the surface is gone by now and nobody can be asked. */
  ask(question: DuplicateQuestion): Promise<boolean | null>;
  /** Write the copy: exactly the row that was prepared. */
  copy(event: E, prepared: PreparedAnew<E>): Promise<E>;
  /** The view reads again: written outside its own dialogs. */
  reload(): void;
  landed(sentence: string, created: E): void | Promise<void>;
  /** `stands`: something was written all the same, and doing it again would
   *  write it twice. */
  failed(sentence: string, stands?: boolean): void;
}

/**
 * Duplicate `event` into `calendar`, its own one, and say how it went: never an
 * unhandled rejection, and never nothing (decisions 261, 273).
 */
export async function duplicateAnew<E extends DuplicateEvent>(
  event: E,
  calendar: DuplicateCalendar | null | undefined,
  surface: DuplicateSurface<E>,
): Promise<void> {
  const { t } = surface;
  const { title } = event;
  // A calendar Aperio cannot write to takes no copy of its own appointment
  // either: said, and nothing read or written.
  if (calendar?.read_only === true) {
    surface.failed(t('views.readOnlyCalendar.duplicateRefused', { title }));
    return;
  }
  try {
    const place = { source: calendar, target: calendar };
    const prepared = await surface.prepare(event, { mode: 'duplicate', ...place });
    // What its calendar cannot store is said before a question about it.
    if (prepared.refusal) throw new IntoCalendarRefusedError(prepared.refusal);
    if (prepared.seriesRefused) {
      surface.failed(t('dialogs.event.writeError.seriesNotStorable'));
      return;
    }
    const question = eventMoveQuestion(
      { ...place, target: calendar ?? undefined, prepared, mode: 'duplicate', invitation: null },
      t,
    );
    const yes = question === null || (await surface.ask(question));
    if (yes === null) {
      // Said, so the press is never dropped in silence.
      surface.failed(t('actions.duplicateDropped', { title }));
      return;
    }
    if (!yes) return;
    const created = await surface.copy(event, prepared);
    surface.reload();
    await surface.landed(duplicatedSentence(prepared.row, t), created);
  } catch (err) {
    // A failure may have written: what may stand shows on the next read.
    surface.reload();
    // Said in the dialog already where it waited (210).
    if (shownInNotice(err)) return;
    surface.failed(duplicateFailedSentence(err, title, t), eventWriteLeftover(err) !== null);
  }
}

/**
 * What a duplicate says: the appointment written, by its own title — a
 * changed occurrence's row may carry another — and, for a series, that the
 * whole series was duplicated (decision 260).
 */
export function duplicatedSentence(
  source: { title: string; recurrence?: { rrule?: string | null } | null },
  t: Translate,
): string {
  return t(source.recurrence?.rrule ? 'actions.duplicatedSeries' : 'actions.duplicated', {
    title: source.title,
  });
}

/**
 * What a failed duplicate says (decision 261): the series that could not be
 * loaded, as a move says it, a zone its calendar cannot store with the way
 * out in the event (K2), or the reason in words.
 */
export function duplicateFailedSentence(err: unknown, title: string, t: Translate): string {
  if (err instanceof SeriesNotLoadedError) {
    return t('dialogs.event.seriesLoadFailed', { title });
  }
  const refused = intoCalendarFailureText(err, 'duplicate', t);
  if (refused) return refused;
  // A new series that may stand: said so, and not to be done again (210).
  // Any other leftover says its own sentence.
  const leftover = eventWriteLeftover(err);
  if (leftover?.leftover === 'created-may-stand') return t('actions.copyMayStand', { title });
  if (leftover) return eventWriteErrorMessage(err, t);
  return writeFailureSentence('actions.duplicateFailed', err, t, 'reason', { title });
}
