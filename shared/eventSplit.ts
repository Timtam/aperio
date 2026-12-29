// A series split at an occurrence ("this and all following"), as both hosts take it, and
// what the surfaces say of what became of it.

import { eventWriteFailureReason, eventWriteLeftover } from './eventWriteError';
import type { CalendarEvent } from './generated/CalendarEvent';
import type { SeriesSplitOutcome } from './generated/SeriesSplitOutcome';
import { cutoffDay } from './seriesSplit';

export type { SeriesSplit } from './generated/SeriesSplit';
export type { SeriesSplitOutcome } from './generated/SeriesSplitOutcome';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The part of a split that waits: the new series, and the old one's end with it, or only
 *  that end. `null` where none does. */
export function waitsIn(outcome: SeriesSplitOutcome): CalendarEvent | null {
  if (outcome.cut !== 'done') return null;
  return [outcome.tail, outcome.head].find((part) => part.pending) ?? null;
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
