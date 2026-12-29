// What a save makes the provider drop of a series' own changes, and the deleted occurrences
// that came back with it (decisions 243-253), for the copies of a group; the core asks and
// says it everywhere else (`cal_core::failure_words::ask_loss`).

import { coreRule } from './core';
import { localDateKey } from './dateKey';
import type { SeriesLoss } from './generated/SeriesLoss';
import { formatLongDay } from './intlNames';
import { joinNames } from './listWords';
import { say } from './say';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** What a save would rewrite, and how many occurrences it would lose
 *  (`cal_core::SeriesLoss`): the changed ones take the series' details again,
 *  the deleted ones Aperio cannot delete again come back. */
export type ExceptionsLoss = SeriesLoss;

/** What the save rewrites and what that loses, as two sentences. */
export function exceptionsLossSentences(
  loss: ExceptionsLoss,
  t: Translate,
): { what: string; lost: string } {
  const { what, lost } = coreRule('loss_words', loss);
  return { what: say(what, t), lost: say(lost, t) };
}

/** The deleted occurrences the save of a series brought back, on the row it
 *  returns. */
export interface DeletionsBack {
  /** Those that could not be deleted again (decision 253). */
  deletions_not_restored?: readonly string[];
  /** Those Aperio deletes later: their provider had no time for it. */
  deletions_left?: readonly string[];
  /** Whether `attendees` were told of the save. */
  send_invitations?: boolean;
  attendees?: readonly unknown[];
}

/** What came back with `saved`, by its days; `null` where nothing did. */
function cameBack(
  saved: DeletionsBack | null | undefined,
  language: string,
  t: Translate,
): string | null {
  const named = (instants: readonly string[]) => ({
    count: instants.length,
    days: namedDays(instants, language, t),
  });
  const { deletions_not_restored: stay = [], deletions_left: later = [] } = saved ?? {};
  const said: string[] = [];
  if (stay.length > 0) said.push(t('dialogs.event.deletionsNotRestored', named(stay)));
  if (later.length > 0) {
    // Guests who were told of the save hear of the deletion too, and that asks first.
    const asks = saved?.send_invitations && (saved.attendees?.length ?? 0) > 0;
    const key = asks ? 'deletionsLeftAsk' : 'deletionsLeft';
    said.push(t(`dialogs.event.${key}`, named(later)));
  }
  return said.length > 0 ? said.join(' ') : null;
}

/**
 * The sentence naming the deleted occurrences that came back with a save of the
 * series `title`, by their days; `null` when there are none. The save itself
 * landed, so it says so first.
 */
export function deletionsBackSentence(
  saved: DeletionsBack | null | undefined,
  title: string,
  language: string,
  t: Translate,
): string | null {
  const back = cameBack(saved, language, t);
  return back && `${t('dialogs.event.isSaved', { title })} ${back}`;
}

/** The days of `instants` as the user reads them, joined. */
function namedDays(instants: readonly string[], language: string, t: Translate): string {
  const days = instants.map((iso) => {
    const at = new Date(iso);
    return Number.isNaN(at.getTime()) ? iso : formatLongDay(localDateKey(at), language);
  });
  return joinNames(days, t);
}
