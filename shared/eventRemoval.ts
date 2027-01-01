// Deleting an event: the core asks and deletes (`host_core::event_removal`), a
// frontend shows its questions and says what became of it.

import { eventWriteErrorMessage } from './eventWriteError';
import type { EventRemoved } from './generated/EventRemoved';
import type { RemovalReach } from './generated/RemovalReach';
import { hostCall } from './hostCall';
import type { InvitationOffered } from './invitationSend';
import { occurrenceIsoOf, seriesIdOf } from './recurrence';
import { noteSavedEvent } from './savedEventIds';
import { say } from './say';
import { type Asker, through } from './steps';
import type { CalendarEvent } from './types';

export type { EventRemoved, RemovalReach };

type Translate = (key: string, values?: Record<string, unknown>) => string;
type Listener = (offers: InvitationOffered[]) => void;

const listeners = new Set<Listener>();

/** Hear of the mails a deletion, or a move to another time, offers to send to the guests
 *  of a meeting invited by file (DESIGN-invitation-file.md, stage 7); the function given
 *  back stops it. */
export function onInvitationSendOffer(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Offer them a moment later: whatever the caller closes has closed by then, an editor for
 *  one, which would take the offer along. */
export function offerToSend(offers: InvitationOffered[]): void {
  if (offers.length > 0) setTimeout(() => listeners.forEach((tell) => tell(offers)), 0);
}

/** What became of a deletion, in words. `null` where it was called off. */
export type Removal = { removed: boolean; said: string } | null;

/**
 * Delete `event`, with every question the core has about it put to `asker`.
 *
 * `reach` is how much of the series an editor was opened for, `tellsGuests` what a menu
 * entry said of its guests: neither is asked again.
 */
export async function askAndRemoveEvent(
  event: CalendarEvent,
  {
    asker,
    t,
    language,
    reach,
    tellsGuests,
  }: {
    asker: Asker;
    t: Translate;
    language: string;
    reach?: RemovalReach;
    tellsGuests?: boolean;
  },
): Promise<Removal> {
  const removal = {
    event_id: seriesIdOf(event),
    calendar_id: event.calendar_id,
    title: event.title,
    occurrence: occurrenceIsoOf(event),
    reach,
    tells_guests: tellsGuests,
    language,
  };
  try {
    const step = await through(
      (answers, go) => hostCall('remove_event', { removal: { ...removal, answers, go } }),
      asker,
    );
    if (step == null) return null;
    if (step.step === 'refused') return { removed: false, said: say(step.why, t, language) };
    const { to_send: offers, series_id: series } = step;
    const { event_id: id, calendar_id } = removal;
    if (series != null) noteSavedEvent({ id, calendar_id }, { id: series, calendar_id });
    offerToSend(offers);
    return { removed: true, said: say(step.said, t, language) };
  } catch (err) {
    return { removed: false, said: eventWriteErrorMessage(err, t) };
  }
}
