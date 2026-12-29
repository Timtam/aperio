// How a rule repeats, in words: the core says it (`cal_core::recurrence_summary`).

import { coreRule } from './core';
import type { RecurrenceSummaryQuestion } from './generated/RecurrenceSummaryQuestion';
import { say } from './say';

export type { RecurrenceSummaryQuestion };

/** Whom it is said to. */
export interface Reader {
  t: (key: string, values?: Record<string, unknown>) => string;
  language: string;
}

/** How a series repeats: „jeden Montag, bis zum 31. Dezember 2026“. '' where it does not.
 *  `start` is the day it starts, `last_day` the day its last occurrence falls on
 *  (`lastOccurrenceDayKey`); without that an end is only said to be there. */
export const repeatText = (of: RecurrenceSummaryQuestion, { t, language }: Reader): string =>
  say(coreRule('repeat_words', of), t, language);

/** The days alone that a rule repeats on, without its end; `null` where it has no words for
 *  them. */
export function repeatDaysText(rrule: string, start: string, reader: Reader): string | null {
  const days = coreRule('repeat_days', rrule, start);
  return days && say(days, reader.t, reader.language);
}
