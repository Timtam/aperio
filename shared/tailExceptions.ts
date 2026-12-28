// The deleted occurrences a series keeps when "this and all following" writes
// it from the cut on — the shell around `cal_core::tail_exceptions`.
//
// A deleted occurrence stays deleted only while an exception names its
// instant, and an edit from the cut on can move every instant: a new date, a
// switch between all-day and a time of day, a new repeat rule. Which deletion
// goes where — by its place in the series (decision 152) or by its day
// (decision 188), and which is dropped — is a rule and lives in the core. The
// shell expands both series and hands each occurrence over with its day,
// because the device's zone is the shell's to know (`tailSeriesFor` in
// `seriesSplit.ts`).

import { coreRule } from './core';
import type { TailExceptions, TailExceptionsQuestion } from './types';

export type { TailExceptions, TailExceptionsQuestion };

/** The new series' exceptions for this question. */
export function tailExceptions(question: TailExceptionsQuestion): TailExceptions {
  return coreRule('tail_exceptions', question);
}
