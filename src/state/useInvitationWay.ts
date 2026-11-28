import { useCallback, useEffect, useState } from 'react';
import {
  asksInvitationWay,
  initialInvitationWay,
  invitationWayNow,
  invitationWayPrefKey,
  invitationWays,
  occurrenceWays,
  parseInvitationWay,
  savesInvitesByFile,
  settledInvitationWay,
  switchConfirmation,
  type InvitationWay,
  type WayCalendar,
  type WayEvent,
} from '@aperio/shared';

import { getUserPref, setUserPref } from '../api/client';

/**
 * The editor's choice of who sends a meeting's invitations — the provider,
 * or the user as a file (DESIGN-invitation-file.md, E1, E5, E6) — by the
 * rules the mobile editor shares (`invitationWay` in `@aperio/shared`).
 *
 * The way last chosen in a calendar is a synced preference, read once per
 * calendar the form visits. A way the user picks holds across a calendar
 * change wherever the new calendar offers it.
 */
/** The calendar capabilities the hook reads. */
type HookCalendar = WayCalendar & { always_notifies_attendees?: boolean };

export function useInvitationWay(input: {
  calendarId: string;
  calendar: HookCalendar | null | undefined;
  original: WayEvent | null;
  attendees: readonly string[];
  /** The edit changes one occurrence of its series (see `invitationWays`). */
  onlyAnOccurrence?: boolean;
}): {
  /** The ways the calendar offers, provider first. */
  ways: InvitationWay[];
  /** The way a save takes now, or `null` where none is offered. */
  way: InvitationWay | null;
  /** The user's pick, else the way the form opened with: what another
   *  calendar's notice reads before the form moves there. */
  chosen: InvitationWay | null;
  /** Whether the editor shows the choice: both ways, and someone invited. */
  asks: boolean;
  /** Whether a save writes the meeting as invited by file. */
  byFile: boolean;
  choose: (way: InvitationWay) => void;
  /** Forget the user's pick, for a form opened afresh. */
  reset: () => void;
  /** Remember the way in its calendar, after a save that asked for it. */
  remember: () => Promise<void>;
  /** The way a save into `calendar` (`id`) would take: what another
   *  calendar's notice reads before the form moves there. */
  wayFor: (calendar: HookCalendar | null | undefined, id: string) => InvitationWay | null;
} {
  const { calendarId, calendar, original, attendees, onlyAnOccurrence = false } = input;
  // One occurrence of a series keeps the series' way.
  const waysIn = (other: WayCalendar | null | undefined) => {
    const all = invitationWays(other, original?.organized_elsewhere === true);
    return onlyAnOccurrence ? occurrenceWays(all, original) : all;
  };
  const ways = waysIn(calendar);
  const [last, setLast] = useState<Record<string, InvitationWay | null>>({});
  // The way the user picked, and the calendar the form showed then: a
  // pick that needed a question holds only where it was asked (review round
  // 2, finding 10).
  const [pickedIn, setPickedIn] = useState<{ way: InvitationWay; calendarId: string } | null>(
    null,
  );
  const pickFor = (other: HookCalendar | null | undefined, id: string) =>
    pickedIn != null &&
    (pickedIn.calendarId === id || switchConfirmation(other, original, pickedIn.way) == null)
      ? pickedIn.way
      : null;
  const picked = pickFor(calendar, calendarId);
  const known = calendarId !== '' && calendarId in last;
  useEffect(() => {
    if (calendarId === '' || known) return;
    let live = true;
    const keep = (way: InvitationWay | null) => {
      if (live) setLast((prev) => ({ ...prev, [calendarId]: way }));
    };
    getUserPref(invitationWayPrefKey(calendarId)).then(
      (raw) => keep(parseInvitationWay(raw)),
      () => keep(null),
    );
    return () => {
      live = false;
    };
  }, [calendarId, known]);

  const remembered = last[calendarId] ?? null;
  const opened = initialInvitationWay({ ways, original, last: remembered });
  const chosen = picked ?? opened;
  const way = invitationWayNow({ ways, original, calendarId, picked, last: remembered });
  const asks = asksInvitationWay(ways, attendees);
  const byFile = savesInvitesByFile(way, attendees, original);
  const wayFor = (other: HookCalendar | null | undefined, id: string) =>
    invitationWayNow({
      ways: waysIn(other),
      original,
      calendarId: id,
      picked: pickFor(other, id),
      last: last[id] ?? null,
    });

  const reset = useCallback(() => setPickedIn(null), []);
  const choose = useCallback(
    (next: InvitationWay) => setPickedIn({ way: next, calendarId }),
    [calendarId],
  );
  // Only a way the user chose is remembered (E6): one picked here, or the
  // first of a meeting that had no guests. A saved meeting keeping its own
  // way says nothing about the calendar (review round 2, finding 11).
  const chosenByUser = picked != null || settledInvitationWay(original) == null;
  const remember = useCallback(async () => {
    if (!asks || !chosenByUser || way == null || calendarId === '' || remembered === way) return;
    try {
      await setUserPref(invitationWayPrefKey(calendarId), way);
      setLast((prev) => ({ ...prev, [calendarId]: way }));
    } catch {
      // A preference: the next new meeting opens with the provider's way.
    }
  }, [asks, chosenByUser, way, calendarId, remembered]);

  return {
    ways,
    way,
    chosen,
    asks,
    byFile,
    choose,
    reset,
    remember,
    wayFor,
  };
}
