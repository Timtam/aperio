import {
  goneFields,
  isProviderOverride,
  occurrenceOfSeries,
  readGoneOccurrences,
  type InvitationSendOffer,
} from '@aperio/shared';

import {
  addEventExdate,
  deleteEvent,
  getEventById,
  invitationSeriesRows,
  type CalendarEvent,
} from '../api/calendar';
import { logLine } from '../api/logs';

/**
 * The sends a delete of a meeting invited by file offers once it landed
 * (DESIGN-invitation-file.md, stage 7): the cancellation of a deleted
 * meeting, or of the one occurrence taken out of a series. Every
 * delete on the phone goes through `confirmDeleteEvent` and
 * `deleteThisAndFuture`, which call the wrappers below; `InvitationSendOfferHost`
 * listens once and opens the send screen. The desktop's twin is
 * `src/state/invitationSendOffers.ts`.
 */

type Offer = InvitationSendOffer<CalendarEvent>;
type Listener = (offer: Offer) => void;

const listeners = new Set<Listener>();

/** Listen for offers; the returned function stops it. */
export function onInvitationSendOffer(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Offer a send once the screen the delete started from has gone back. */
export function offerInvitationSend(offer: Offer): void {
  setTimeout(() => {
    for (const listener of listeners) listener(offer);
  }, 0);
}

/** The stored meeting `id` names, where a send could be offered for it:
 *  invited by file, with guests, the account's own. A failed read offers
 *  nothing; the delete goes on. */
async function byFileMeeting(id: string, calendarId: string): Promise<CalendarEvent | null> {
  try {
    const event = await getEventById(id, calendarId);
    return event &&
      event.invites_by_file === true &&
      event.attendees.length > 0 &&
      event.organized_elsewhere !== true
      ? event
      : null;
  } catch (err) {
    void logLine('warn', `reading a meeting before its delete failed: ${String(err)}`);
    return null;
  }
}

/** A series' changed occurrences with guests of their own, read before a
 *  delete takes them as a send reads them; where they cannot be read, the
 *  cancellation of the series still goes out and says so. Mirrors the
 *  desktop. */
const changedOccurrences = (meeting: CalendarEvent) =>
  readGoneOccurrences(
    meeting,
    null,
    () => invitationSeriesRows(meeting),
    (err) => {
      void logLine('warn', `reading a series' occurrences before its delete failed: ${String(err)}`);
    },
  );

/** A delete the user asked for. A meeting invited by file is read first —
 *  the cancellation needs its UID and guests — and once it is deleted, its
 *  cancellation is offered, to the guests of its changed occurrences too.
 *  With `mayWait` the event comes back where its deletion waits for the
 *  provider, for the caller to say (`deletedOrWaiting`); nothing is offered
 *  then, as it still stands. Mirrors the desktop. */
export async function deleteEventByUser(
  id: string,
  calendarId: string,
  sendCancellations: boolean,
  options: { mayWait?: boolean; withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> {
  const meeting = await byFileMeeting(id, calendarId);
  const gone = meeting ? await changedOccurrences(meeting) : null;
  const shown = await deleteEvent(id, calendarId, sendCancellations, options);
  if (meeting && shown == null) {
    offerInvitationSend({
      event: meeting,
      offer: 'cancel',
      ...(gone ? goneFields(gone) : {}),
    });
  }
  return shown;
}

/** One occurrence the user took out of a series. A series invited by file
 *  is offered the cancellation of that occurrence alone once the gap is
 *  written (Toni, 2026-11-29), to its guests: `row` is the occurrence as the
 *  user saw it, else the series at that slot. `mayWait` and what comes back as for
 *  `deleteEventByUser`. Mirrors the desktop. */
export async function skipOccurrenceByUser(
  seriesId: string,
  occurrence: string,
  calendarId: string,
  sendCancellations: boolean,
  row: CalendarEvent | undefined,
  options: { mayWait?: boolean; withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> {
  const meeting = await byFileMeeting(seriesId, calendarId);
  const shown = await addEventExdate(
    seriesId,
    occurrence,
    calendarId,
    sendCancellations,
    options,
  );
  if (!meeting || shown != null) return shown;
  // A changed occurrence's own row, with its own guests and times; any other
  // row the user acted on may be the series itself (the phone's editor
  // holds it), whose start is not this occurrence's (review round 1).
  const cancelled =
    row != null && isProviderOverride(row) ? row : occurrenceOfSeries(meeting, occurrence);
  // Nobody with an address to tell: nothing to offer (review round 1).
  if (!cancelled.attendees.some((entry) => entry.includes('@'))) return null;
  offerInvitationSend({
    event: meeting,
    offer: 'cancel',
    occurrence: { slot: occurrence, row: cancelled },
  });
  return null;
}
