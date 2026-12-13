// The repeat under "Nur diesen Termin" (DESIGN-event-time-zone.md, H14,
// H17-H19), the same on both editors: a line to read, never controls — that
// scope saves the occurrence alone, which owns no rule —, and what a switch
// to that scope says of a rule the form carries that the series does not
// have.

import {
  isProviderOverride,
  lastOccurrenceDayKey,
  seriesDayKey,
  seriesZoneOf,
  type RecurringEventLike,
} from './recurrence';
import {
  describeRecurrence,
  recurrenceSummaryText,
  type SummaryRenderContext,
} from './recurrenceSummary';

/** The series as an editor holds it for one of its occurrences: the
 *  occurrence's row on the desktop, which carries its series' rule, zone and
 *  kind, the series itself on the phone; or a row its provider changed,
 *  which carries no rule. */
export type OccurrenceRepeatRow = RecurringEventLike;

/**
 * The line under "Nur diesen Termin": the series' rule as stored, in words,
 * read on the series' own clock and kind — the one that scope's save keeps,
 * whatever the form carries from another scope (H17) —, and where it can be
 * changed (H19): „jeden Mittwoch. Ändern lässt sie sich unter „Ganze Serie“
 * oder „Diesen und alle folgenden“.“ „Keine“ where the series no longer
 * repeats, with nothing to change. `null` where no line stands: a row its
 * provider changed carries no rule, and the series is not read for it (H18).
 */
export function occurrenceRepeatLine(
  row: OccurrenceRepeatRow,
  context: SummaryRenderContext,
): string | null {
  if (isProviderOverride(row)) return null;
  const { t } = context;
  const rrule = row.recurrence?.rrule?.trim();
  if (!rrule) return t('dialogs.event.recurrence.none');
  const summary = describeRecurrence({
    rrule,
    start: seriesDayKey(row.start, seriesZoneOf(row), row.all_day ?? false),
    last_day: lastOccurrenceDayKey(row),
  });
  const words = recurrenceSummaryText(summary, context);
  if (words === '') return t('dialogs.event.recurrence.none');
  // The words for a rule the core describes are no sentence of their own;
  // the one for a rule it cannot describe is. Words that end on a period
  // already — a German day of the month, „am 2.“ — end the sentence with it.
  const rule = /[.!?]$/.test(words) ? words : t('dialogs.event.recurrence.ruleEnds', { rule: words });
  return t('dialogs.event.recurrence.onlyOccurrence', { rule });
}

/**
 * Whether a switch to "Nur diesen Termin" leaves a rule behind (H17): the
 * form carries one the series does not have — changed under another scope,
 * where it stays for a switch back —, which this scope's save never writes.
 * As the rule was written, as everywhere the editors ask whether the rule
 * changed. Never for a row its provider changed: no line names a rule there
 * (H18).
 */
export function repeatLeftBehind(row: OccurrenceRepeatRow, rrule: string | null): boolean {
  if (isProviderOverride(row)) return false;
  return (rrule?.trim() || null) !== (row.recurrence?.rrule?.trim() || null);
}

/**
 * What a switch of the scope says, as ONE string — of two announcements in a
 * row only the last is heard: the zones' sentence (H12,
 * `zoneScopeAnnouncement`) and, where the switch leaves a rule behind, that
 * it does not apply here (H17). `null` where neither has anything to say.
 */
export function scopeSwitchAnnouncement(
  zones: string | null,
  repeatLeft: boolean,
  t: SummaryRenderContext['t'],
): string | null {
  const parts = [zones ?? '', repeatLeft ? t('dialogs.event.recurrence.notHere') : ''].filter(
    (part) => part !== '',
  );
  return parts.length === 0 ? null : parts.join(' ');
}
