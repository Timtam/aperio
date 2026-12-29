// A group of events that are one appointment, as the one row it is drawn as
// (DESIGN-event-groups.md, stage 1). Which rows become one is the core's to say
// (`cal_core::event_group_fold`).

import type { EventGroup } from './eventGroups';

/** One rendered row after folding. */
export interface CollapsedRow<E> {
  /** The row to draw. For a group, the member chosen to stand for it. */
  event: E;
  /** The group this row stands for, when it stands for one. */
  group?: EventGroup;
  /**
   * How many OTHER events the group holds — from the group itself, not from
   * what happened to be on screen. A copy in a calendar the user has switched
   * off is still a copy, and saying "with 2 others" is what makes the count
   * match their own memory of how many they keep.
   */
  otherMembers: number;
  /** The calendars the group spans, this row's own first. */
  calendarIds: string[];
  /**
   * The members in view disagree about when the appointment is.
   *
   * Then the group is a claim that has stopped being true — one copy was moved
   * and the others were not. Folding it silently would hide exactly the
   * problem the user needs to see, so the row says so and the divergent
   * members are NOT folded away.
   */
  diverged: boolean;
}

/**
 * The mark a SIGHTED user sees on a row that stands for more than itself.
 *
 * Folding was audible and invisible: a screen reader heard "an appointment
 * with 2 others, in Work and Private", and the screen showed an ordinary row
 * — so a sighted user could not tell a folded row from a plain one, and had
 * no way of knowing that a group had drifted apart either. The count reads
 * "3×" (this copy and its two others), and a group whose copies no longer
 * agree about the time adds "≠", the one glyph that says disagreement without
 * a word of any language.
 *
 * Returns `null` for a row that stands only for itself, so a caller can drop
 * the element entirely rather than draw an empty one. The string is decoration
 * for the eye alone — every caller marks it `aria-hidden`, because the row's
 * label already says all of this in words.
 */
export function groupBadge<E>(row: Pick<CollapsedRow<E>, 'group' | 'otherMembers' | 'diverged'>): string | null {
  if (!row.group) return null;
  const copies = row.otherMembers + 1;
  return row.diverged ? `${copies}× ≠` : `${copies}×`;
}
