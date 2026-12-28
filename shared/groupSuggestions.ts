// Recognising a copy (DESIGN-event-groups.md, Stufe 3) — the shell
// around `cal_core::group_suggestion`.
//
// The design lists three ways membership could come about and picks one:
// detected and SUGGESTED, confirmed once, then remembered. Two questions live
// behind it, and they are deliberately not the same one:
//
//   - `suggestGroupMate` answers "which of these is a copy of THAT one" for a
//     user who has already opened the grouping dialog.
//   - `findGroupSuggestions` answers the question nobody asked — are there
//     copies in this day at all? — and is therefore far more careful, because
//     it speaks unprompted. Three rules keep it from becoming noise: the same
//     strict match, never about events already grouped, and never about a pair
//     the user has DECLINED.
//
// Automatic grouping was rejected for a concrete reason: an office full of
// "Team meeting" at 10:00 would have two different meetings declared one
// appointment, and a wrong group is worse than a missed one — it hides a real
// commitment behind a copy of something else. So the rule is precision over
// recall, and what it produces is never applied, only offered.
//
// Both are asked while a view is drawn. They build the question and lay the
// answer, positions, back over the caller's own rows.

import { coreRule } from './core';
import type { EventGroup } from './eventGroups';
import type { SuggestionDecline } from './types';
// What crosses, generated from `cal_core::group_suggestion`. The
// caller-side `SuggestibleEvent` below is the least a row needs to take
// part; the wire row carries the resolved series id instead of the event
// id, and the answer is positions — hence the alias.
import type { SuggestibleEvent as SuggestibleEventWire } from './generated/SuggestibleEvent';

/** The minimum a row needs to take part. */
export interface SuggestibleEvent {
  id: string;
  calendar_id: string;
  title: string;
  start: string;
  all_day?: boolean;
}

/** Two events that look like one appointment. */
export interface GroupSuggestion<E> {
  first: E;
  second: E;
}

/** The wire shape of one row, built here so no caller has to know it. */
function wireEvent(event: SuggestibleEvent, seriesId: string): SuggestibleEventWire {
  return {
    calendar_id: event.calendar_id,
    series_id: seriesId,
    title: event.title,
    start: event.start,
    all_day: event.all_day ?? false,
  };
}

/**
 * The event that most looks like a copy of `anchor`, or `null`.
 *
 * Three conditions, all required: the same title ignoring case, padding and
 * the width of the gaps between words; the same start (the same day for
 * all-day rows); and a DIFFERENT calendar. Ties go to the first candidate in
 * the order the caller supplied, which is the order the user sees.
 */
export function suggestGroupMate<E extends SuggestibleEvent>(
  anchor: SuggestibleEvent,
  candidates: readonly E[],
): E | null {
  const at = coreRule('suggest_group_mate', {
    anchor: wireEvent(anchor, anchor.id),
    candidates: candidates.map((c) => wireEvent(c, c.id)),
  });
  return at == null ? null : (candidates[at] ?? null);
}

/**
 * Copies worth offering, among the rows of ONE day.
 *
 * One day's rows, like the folding rule and for the same reason: a recurring
 * appointment renders a row per day, and across a range its own days would
 * pair up with each other.
 *
 * At most one pair per event, and the list is capped by the caller — a day
 * that somehow produces six suggestions is a day where something is wrong with
 * the matching, and six offers is not the way to find that out.
 */
export function findGroupSuggestions<E extends SuggestibleEvent>(
  events: readonly E[],
  groups: readonly EventGroup[],
  declines: readonly SuggestionDecline[],
  seriesId: (event: E) => string,
): GroupSuggestion<E>[] {
  const pairs = coreRule('find_group_suggestions', {
    events: events.map((ev) => wireEvent(ev, seriesId(ev))),
    groups,
    declines,
  });
  return pairs.map(({ first, second }) => ({
    first: events[first],
    second: events[second],
  }));
}
