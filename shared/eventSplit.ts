// A series split at an occurrence ("this and all following"), as both hosts take it, and
// what the surfaces say of what became of it.

import {
  eventWriteErrorMessage,
  eventWriteFailureReason,
  eventWriteLeftover,
} from './eventWriteError';
import { deletionsBackSentence, lastLookMissedSentence } from './exceptionsLoss';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { NewEvent } from './generated/NewEvent';
import type { Reminder } from './generated/Reminder';
import type { SeriesSplitOutcome } from './generated/SeriesSplitOutcome';
import type { WriteError } from './generated/WriteError';
import { cutoffDay, type KeptSeries } from './seriesSplit';

export type { SeriesSplitOutcome } from './generated/SeriesSplitOutcome';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** `host_core::event_save::SeriesSplit`. */
export interface SeriesSplit {
  /** The series as it was opened, with the link of a meeting made there since. */
  opened: CalendarEvent;
  /** What it repeats by from now on: it ends ahead of the cut. */
  head_rule: string;
  /** The occurrence the new series begins with, as the old one has it. */
  cut_at: string;
  /** Whether its guests are to be told that it ends early. */
  tells?: boolean;
  /** The new series, in the same calendar or in another one. With `may_wait` both parts
   *  wait where their provider cannot take them now. */
  tail: NewEvent & { calendar_id: string; may_wait?: boolean };
  /** The reminders only Aperio has for the new series; without them, those the old one
   *  has. */
  private_reminders?: Reminder[] | null;
  /** The series as Aperio last read it, where its provider could not be asked
   *  (`WholeSeries.kept`): it is read again before the new one is created, so that waits. */
  kept?: KeptSeries<CalendarEvent>;
}

/** What an editor does after a split. */
export type SplitSaid =
  /** The new series stands, or waits. `notice` is to be read before the editor goes on, and
   *  `saved` is the part that says what the split waits for, where it does. */
  | { kind: 'written'; tail: CalendarEvent; saved: CalendarEvent; notice: string | null }
  /** A new series may stand beside the old one. This is said, and the editor only closes:
   *  saving again would create another. */
  | { kind: 'close'; notice: string }
  /** To be handled as a failed save is: nothing has changed, or the answer to the new
   *  series was lost, which `failure` says. Where a sentence comes with it, that is what
   *  to say. */
  | { kind: 'failed'; failure: WriteError; sentence: string | null };

/** The part of a split that waits: the new series, and the old one's end with it, or only
 *  that end. `null` where none does. */
export function waitsIn(outcome: SeriesSplitOutcome): CalendarEvent | null {
  if (outcome.cut !== 'done') return null;
  return [outcome.tail, outcome.head].find((part) => part.pending) ?? null;
}

/**
 * What an editor says of the split of the series `title` at `cutoffIso`; `invited`: the
 * new series was created with its invitation.
 *
 * Decisions 144-146 (the cut may have arrived), 203 and 210 (the new series can neither
 * be completed nor deleted), 212 (guests heard of both), 253 (deleted occurrences that a
 * provider brought back with the cut).
 */
export function splitSaid(
  outcome: SeriesSplitOutcome,
  split: { title: string; cutoffIso: string; invited: boolean; language: string },
  t: Translate,
): SplitSaid {
  const { title, invited, language } = split;
  const date = cutoffDay(split.cutoffIso, language);
  const close = (sentence: string, mailed: boolean): SplitSaid => ({
    kind: 'close',
    notice: mailed
      ? `${sentence} ${t('dialogs.event.writeError.invitationsMayHaveGone')}`
      : sentence,
  });
  switch (outcome.cut) {
    case 'done':
    case 'unsure': {
      const cut =
        outcome.cut === 'unsure'
          ? t('dialogs.event.thisAndFutureUpdatedMaybeTwice', {
              title,
              date,
              detail: eventWriteFailureReason(outcome.failure, t),
            })
          : deletionsBackSentence(outcome.head, title, language, t);
      const missed = lastLookMissedSentence(outcome.tail, title, t);
      const notice = [cut, missed].filter(Boolean).join(' ');
      return {
        kind: 'written',
        tail: outcome.tail,
        saved: waitsIn(outcome) ?? outcome.tail,
        notice: notice || null,
      };
    }
    case 'tail_unsure': {
      const { failure } = outcome;
      const leftover = eventWriteLeftover(failure);
      if (!leftover) return { kind: 'failed', failure, sentence: null };
      return close(t('dialogs.event.thisAndFutureNewMayStand', { title, date }), leftover.invited);
    }
    case 'twice': {
      const detail = eventWriteFailureReason(outcome.failure, t);
      return close(t('dialogs.event.thisAndFutureMaybeTwice', { title, date, detail }), invited);
    }
    case 'taken_back': {
      const { failure } = outcome;
      const sentence = invited
        ? `${eventWriteErrorMessage(failure, t)} ${t('dialogs.event.writeError.invitationsCancelledToo')}`
        : null;
      return { kind: 'failed', failure, sentence };
    }
  }
}

/**
 * What is not certain after a group's copy in `calendar` was split at `cutoffIso`, for
 * the report of the carry; `null` where nothing is.
 */
export function carriedSplitDoubt(
  outcome: SeriesSplitOutcome,
  copy: { calendar: string; cutoffIso: string; language: string },
  t: Translate,
): string | null {
  const { calendar } = copy;
  const date = cutoffDay(copy.cutoffIso, copy.language);
  switch (outcome.cut) {
    case 'done':
    case 'taken_back':
      return null;
    case 'unsure':
      return t('dialogs.eventGroupCarry.unsureCut', { calendar, date });
    case 'twice':
      return t('dialogs.eventGroupCarry.maybeShownTwice', { calendar, date });
    case 'tail_unsure': {
      if (eventWriteLeftover(outcome.failure)) {
        return t('dialogs.eventGroupCarry.newPartMayStand', { calendar, date });
      }
      const reason = eventWriteFailureReason(outcome.failure, t);
      return t('dialogs.eventGroupCarry.tailMayStand', { calendar, date, reason });
    }
  }
}
