import { useCallback, useEffect, useState } from 'react';
import {
  asksInvitationWay,
  effectiveInvitationWay,
  initialInvitationWay,
  invitationWayPrefKey,
  invitationWays,
  parseInvitationWay,
  savesInvitesByFile,
  settledWayNote,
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
export function useInvitationWay(input: {
  calendarId: string;
  calendar: WayCalendar | null | undefined;
  original: WayEvent | null;
  attendees: readonly string[];
}): {
  /** The ways the calendar offers, provider first. */
  ways: InvitationWay[];
  /** The way a save takes now, or `null` where none is offered. */
  way: InvitationWay | null;
  /** The user's pick, else the way the form opened with: what another
   *  calendar's notice reads before the form moves there. */
  chosen: InvitationWay | null;
  /** Whether the editor shows the choice: both ways, someone invited, and
   *  the way not settled by an earlier save. */
  asks: boolean;
  /** The i18n key of the sentence shown where the way is settled as the
   *  file, else `null`. */
  settledNote: string | null;
  /** Whether a save writes the meeting as invited by file. */
  byFile: boolean;
  choose: (way: InvitationWay) => void;
  /** Forget the user's pick, for a form opened afresh. */
  reset: () => void;
  /** Remember the way in its calendar, after a save that asked for it. */
  remember: () => Promise<void>;
} {
  const { calendarId, calendar, original, attendees } = input;
  const ways = invitationWays(calendar, original?.organized_elsewhere === true);
  const [last, setLast] = useState<Record<string, InvitationWay | null>>({});
  const [picked, setPicked] = useState<InvitationWay | null>(null);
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
  const way = effectiveInvitationWay(ways, chosen);
  const asks = asksInvitationWay(ways, attendees, original);
  const settledNote = settledWayNote(ways, chosen, attendees, original);
  const byFile = savesInvitesByFile(ways, chosen, attendees);

  const reset = useCallback(() => setPicked(null), []);
  const remember = useCallback(async () => {
    if (!asks || way == null || calendarId === '' || remembered === way) return;
    try {
      await setUserPref(invitationWayPrefKey(calendarId), way);
      setLast((prev) => ({ ...prev, [calendarId]: way }));
    } catch {
      // A preference: the next new meeting opens with the provider's way.
    }
  }, [asks, way, calendarId, remembered]);

  return { ways, way, chosen, asks, settledNote, byFile, choose: setPicked, reset, remember };
}
