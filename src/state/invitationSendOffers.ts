import {
  goneFields,
  isProviderOverride,
  occurrenceOfSeries,
  readGoneOccurrences,
  type InvitationSendOffer,
} from '@aperio/shared';

import {
  addEventExdate,
  deleteEventById,
  getEventById,
  invitationSeriesRows,
} from '../api/client';
import type { CalendarEvent } from '../api/types';

/**
 * The sends a delete of a meeting invited by file offers once it landed
 * (DESIGN-invitation-file.md, stage 7): the cancellation of a deleted
 * meeting, or of the one occurrence taken out of a series. A delete
 * starts in the editor, the views' context menus and the chips; each calls
 * the wrappers below, and the dialog stack listens here once.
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

/** Offer a send once whatever the action closes has closed: the editor a
 *  delete started from closes right after it, and the stack closes its top
 *  frame — which would otherwise be this offer. */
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
    console.warn('reading a meeting before its delete failed', err);
    return null;
  }
}

/** A series' changed occurrences with guests of their own, read before a
 *  delete takes them as a send reads them; where they cannot be read, the
 *  cancellation of the series still goes out and says so. */
const changedOccurrences = (meeting: CalendarEvent) =>
  readGoneOccurrences(
    meeting,
    null,
    () => invitationSeriesRows(meeting),
    (err) => {
      console.warn("reading a series' occurrences before its delete failed", err);
    },
  );

/**
 * A delete the user asked for. A meeting invited by file is read first — the
 * cancellation needs its UID and guests, which the delete takes away — and
 * once it is deleted, its cancellation is offered. A series' changed
 * occurrences are read too: their own guests, who never had the series'
 * file, get their cancellation in the same send (TODO: „Die Absage einer
 * gelöschten Serie erreicht Gäste nur einzelner Vorkommen nicht“).
 *
 * With `mayWait` the event comes back where its deletion waits for the
 * provider, for the caller to say (`deletedOrWaiting`); nothing is offered
 * then, as it still stands.
 */
export async function deleteEventByUser(
  id: string,
  calendarId: string,
  sendCancellations?: boolean,
  options: { mayWait?: boolean; withMeeting?: boolean } = {},
): Promise<CalendarEvent | null> {
  const meeting = await byFileMeeting(id, calendarId);
  const gone = meeting ? await changedOccurrences(meeting) : null;
  const shown = await deleteEventById(id, calendarId, sendCancellations, options);
  if (meeting && shown == null) {
    offerInvitationSend({
      event: meeting,
      offer: 'cancel',
      ...(gone ? goneFields(gone) : {}),
    });
  }
  return shown;
}

/**
 * One occurrence the user took out of a series. A series invited by file is
 * offered the cancellation of that occurrence alone once the gap is written
 * (Toni, 2026-11-29: "Absage nur dieses Vorkommens"), to its guests: `row` is
 * the occurrence as the user saw it — a changed occurrence's own row, with
 * its own guests — else the series at that slot. `mayWait` and what comes back as
 * for {@link deleteEventByUser}.
 */
export async function skipOccurrenceByUser(
  seriesId: string,
  occurrence: string,
  calendarId: string,
  sendCancellations: boolean | undefined,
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
