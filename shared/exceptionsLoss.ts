// Asking before a save makes the provider drop occurrences of a series the
// user changed or deleted on their own (decisions 243-253), and naming the
// deleted ones that came back when Aperio could not delete them again, or
// does so later.
//
// Only the adapter knows, from the provider's fresh copy, what an update
// rewrites and how many occurrences that loses. Without the user's consent it
// sends nothing and refuses with `exceptions-would-be-lost`, the loss a fact of
// the error (`WriteError.loss`, `cal_core::SeriesLoss`, stage 2-3f). Both
// editors, a drag of a series
// (decision 250) and the carry dialogs (251) ask with the sentence built here,
// on the series' own write, and send that write again with
// `accepts_exception_loss`. A split's cut does not ask — a yes would write the
// new series twice — and says the same sentence as a refusal.

import type { SeriesLoss } from './generated/SeriesLoss';
import { localDateKey } from './dateKey';
import { formatLongDay } from './intlNames';
import { joinNames } from './listWords';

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
  const what = t(`dialogs.event.exceptionsLoss.rewrite.${loss.rewrite}`);
  const lost =
    loss.changed > 0 && loss.deleted > 0
      ? t('dialogs.event.exceptionsLoss.lost.both', {
          changed: t('dialogs.event.exceptionsLoss.count.changed', { count: loss.changed }),
          deleted: t('dialogs.event.exceptionsLoss.count.deleted', { count: loss.deleted }),
        })
      : loss.deleted > 0
        ? t('dialogs.event.exceptionsLoss.lost.deleted', { count: loss.deleted })
        : t('dialogs.event.exceptionsLoss.lost.changed', { count: loss.changed });
  return { what, lost };
}

/** The question both editors ask before saving anyway, and a drag of a
 *  series before moving it again (decision 250). */
export function exceptionsLossQuestion(
  loss: ExceptionsLoss,
  title: string,
  t: Translate,
): { title: string; message: string; confirm: string } {
  const { what, lost } = exceptionsLossSentences(loss, t);
  return {
    title: t('dialogs.event.exceptionsLoss.title'),
    message: t('dialogs.event.exceptionsLoss.message', { title, what, lost }),
    confirm: t('dialogs.event.exceptionsLoss.confirm'),
  };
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

/**
 * The sentence for a new series that stands with its invitations out, where
 * the last look at it brought no answer (`last_look_error` of the row a create
 * returns); `null` for any other row.
 */
export function lastLookMissedSentence(
  created: { last_look_error?: unknown } | null | undefined,
  title: string,
  t: Translate,
): string | null {
  return created?.last_look_error ? t('dialogs.event.lastLookMissed', { title }) : null;
}

/**
 * `said` — what a delete from one occurrence on did — followed by the deleted
 * occurrences its cut `saved` brought back, as one announcement (two in the
 * same frame, only the last is heard).
 */
export function withDeletionsBack(
  said: string,
  saved: DeletionsBack | null | undefined,
  language: string,
  t: Translate,
): string {
  const back = cameBack(saved, language, t);
  return back ? `${said} ${back}` : said;
}

/** The days of `instants` as the user reads them, joined. */
function namedDays(instants: readonly string[], language: string, t: Translate): string {
  const days = instants.map((iso) => {
    const at = new Date(iso);
    return Number.isNaN(at.getTime()) ? iso : formatLongDay(localDateKey(at), language);
  });
  return joinNames(days, t);
}
