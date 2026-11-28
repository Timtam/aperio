// An event that a save in place gave a new id.
//
// Exchange folds an item's ChangeKey into the id Aperio sees, so every save of
// an Exchange event mints a new one — of its series, too, when one occurrence
// is saved. The hosts carry the event's group membership across at once
// (`EventGroupsRepo::follow_saved_event`); what a surface still holds — the
// event a group dialog was opened for, a screen's route parameters — would
// otherwise look the old id up and find nothing: the group dialog said the
// event was in no group (Toni's manual round, 2026-11-28).
//
// The API clients report every save here; whoever holds an event by id
// listens and follows.

import { RECURRENCE_ID_MARKER } from './recurrence';

/** The series an event belongs to: an expanded occurrence's `series_id`, an
 *  override's id before the marker, or the id itself (as `seriesIdOf`). */
function seriesOf(event: { id: string; series_id?: unknown }): string {
  if (typeof event.series_id === 'string') return event.series_id;
  const at = event.id.indexOf(RECURRENCE_ID_MARKER);
  return at < 0 ? event.id : event.id.slice(0, at);
}

/** A series that a save gave a new id, in one calendar. */
export interface SavedEventIdChange {
  calendarId: string;
  /** The series id as it was sent. */
  from: string;
  /** The series id the provider handed back. */
  to: string;
}

type Listener = (change: SavedEventIdChange) => void;

const listeners = new Set<Listener>();

/**
 * Report a save: when the provider handed the event back in the same
 * calendar under another series id, every listener hears it. A move to
 * another calendar is not this (the hosts follow it themselves), and a save
 * that kept its id says nothing.
 */
export function noteSavedEvent(
  sent: { id: string; calendar_id: string },
  saved: { id: string; calendar_id: string } | null | undefined,
): void {
  // A save without an answer row says nothing; it must not fail the save.
  if (saved == null || typeof saved.id !== 'string') return;
  if (sent.calendar_id !== saved.calendar_id) return;
  const from = seriesOf(sent);
  const to = seriesOf(saved);
  if (from === to) return;
  const change = { calendarId: saved.calendar_id, from, to };
  for (const listener of [...listeners]) listener(change);
}

/** Listen for series that a save gave a new id; returns the unsubscribe. */
export function onSavedEventIdChange(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * The event as it is now called, where `change` renamed its series: the new
 * series id, and for one of its occurrences the new series id with the
 * occurrence's own part kept. Anything else comes back unchanged.
 */
export function followSavedEventId<
  E extends { id: string; calendar_id: string; series_id?: unknown },
>(event: E, change: SavedEventIdChange): E {
  if (event.calendar_id !== change.calendarId) return event;
  if (seriesOf(event) !== change.from) return event;
  const id = event.id.startsWith(change.from)
    ? change.to + event.id.slice(change.from.length)
    : event.id;
  return typeof event.series_id === 'string'
    ? { ...event, id, series_id: change.to }
    : { ...event, id };
}
