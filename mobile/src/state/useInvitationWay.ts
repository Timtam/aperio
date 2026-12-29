import { useCallback, useState } from 'react';
import {
  asksInvitationWay,
  initialInvitationWay,
  invitationWayNow,
  invitationWays,
  occurrenceWays,
  savesInvitesByFile,
  setForCalendar,
  settledInvitationWay,
  type InvitationWay,
  type WayCalendar,
  type WayEvent,
} from '@aperio/shared';

import { sent, useSettingsOfCalendars } from './useCalendarSettings';

/**
 * The editor's choice of who sends a meeting's invitations — the provider,
 * or the user as a file (DESIGN-invitation-file.md, E1, E5, E6) — by the
 * rules the desktop editor shares (`invitationWay` in `@aperio/shared`).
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
  // Of every calendar the form was in: going back to one opens with its way again.
  const [visited, setVisited] = useState<readonly string[]>([]);
  if (calendarId !== '' && !visited.includes(calendarId)) setVisited([...visited, calendarId]);
  const settingsOf = useSettingsOfCalendars(visited);
  const storedIn = (id: string) => settingsOf(id).value?.invitation_way ?? null;
  // As it was when the form came there: one chosen on another device meanwhile must not
  // change what this form was read out as.
  const [held, setHeld] = useState<Readonly<Record<string, InvitationWay | null>>>({});
  const readNow = visited.filter((id) => !(id in held) && !settingsOf(id).loading);
  if (readNow.length > 0) {
    setHeld({ ...held, ...Object.fromEntries(readNow.map((id) => [id, storedIn(id)])) });
  }
  const lastIn = (id: string) => (id in held ? held[id] : storedIn(id));
  // The way the user picked. It holds in every calendar the form visits:
  // the question a pick may need is about the calendar the meeting is
  // stored in, asked when it is made (`switchConfirmation`; review round 3,
  // finding 13).
  const [picked, setPicked] = useState<InvitationWay | null>(null);
  const last = lastIn(calendarId);
  const remembered = storedIn(calendarId);
  const opened = initialInvitationWay({ ways, original, last });
  const chosen = picked ?? opened;
  const way = invitationWayNow({ ways, original, calendarId, picked, last });
  const asks = asksInvitationWay(ways, attendees);
  const byFile = savesInvitesByFile(way, attendees, original);
  const wayFor = (other: HookCalendar | null | undefined, id: string) =>
    invitationWayNow({
      ways: waysIn(other),
      original,
      calendarId: id,
      picked,
      last: lastIn(id),
    });

  const reset = useCallback(() => {
    setPicked(null);
    setHeld({});
  }, []);
  const choose = setPicked;
  // Only a way the user chose is remembered (E6): one picked here, or the
  // first of a meeting that had no guests. A saved meeting keeping its own
  // way says nothing about the calendar (review round 2, finding 11).
  const chosenByUser = picked != null || settledInvitationWay(original) == null;
  const remember = useCallback(async () => {
    if (!asks || !chosenByUser || way == null || calendarId === '' || remembered === way) return;
    try {
      await sent(setForCalendar(calendarId, { set: 'invitation_way', to: way }));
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
