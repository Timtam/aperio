// An event that a save gave a new id.
//
// Exchange folds an item's ChangeKey into the id Aperio sees, so every save of
// an Exchange series or single mints a new one; a move to another calendar
// re-creates the event there under a new id on most providers. The hosts carry
// the event's group membership across at once
// (`EventGroupsRepo::follow_saved_event`, `relocate`); what a surface still
// holds — the event a group dialog was opened for, a screen's route
// parameters — would otherwise look the old id up and find nothing: the group
// dialog said the event was in no group (Toni's manual round, 2026-11-28).
//
// Whatever saves, moves or deletes an event reports it here; whoever holds one by
// id listens and follows.

import { RECURRENCE_ID_MARKER } from './recurrence';

/** The series an event belongs to: an expanded occurrence's `series_id`, an
 *  override's id before the marker, or the id itself (as `seriesIdOf`). */
function seriesOf(event: { id: string; series_id?: unknown }): string {
  if (typeof event.series_id === 'string') return event.series_id;
  const at = event.id.indexOf(RECURRENCE_ID_MARKER);
  return at < 0 ? event.id : event.id.slice(0, at);
}

/** A series that a save gave a new id, a new calendar, or both. */
export interface SavedEventIdChange {
  /** The calendar the series was in. */
  fromCalendar: string;
  /** The series id as it was sent. */
  from: string;
  /** The calendar it came back in. */
  toCalendar: string;
  /** The series id the provider handed back. */
  to: string;
}

type Listener = (change: SavedEventIdChange) => void;

const listeners = new Set<Listener>();

/**
 * Report a save: when the provider handed the series back under another id
 * or in another calendar, every listener hears it. A save that kept both
 * says nothing.
 *
 * `previousCalendarId` is the calendar the event was loaded from, where the
 * save moved it (as the API clients take it); the event as sent names the
 * calendar it went to.
 *
 * One occurrence that came back as an event of its own is not its series
 * under a new name: Exchange detaches an exception it will not move past a
 * neighbour (`ErrorOccurrenceCrossingBoundary`), and a move of one occurrence
 * to another calendar creates a single there. The series stays where it was,
 * as the hosts keep its membership.
 */
export function noteSavedEvent(
  sent: { id: string; calendar_id: string },
  saved: { id: string; calendar_id: string } | null | undefined,
  previousCalendarId?: string | null,
): void {
  // A save without an answer row says nothing; it must not fail the save.
  if (saved == null || typeof saved.id !== 'string') return;
  if (sent.id.includes(RECURRENCE_ID_MARKER) && !saved.id.includes(RECURRENCE_ID_MARKER)) return;
  const change: SavedEventIdChange = {
    fromCalendar: previousCalendarId ?? sent.calendar_id,
    from: seriesOf(sent),
    toCalendar: saved.calendar_id,
    to: seriesOf(saved),
  };
  if (change.fromCalendar === change.toCalendar && change.from === change.to) return;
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
 * The event as it is now called, where `change` renamed or moved its series:
 * the new calendar and series id, and for one of its occurrences the new
 * series id with the occurrence's own part kept. Anything else comes back
 * unchanged, the same object.
 */
export function followSavedEventId<
  E extends { id: string; calendar_id: string; series_id?: unknown },
>(event: E, change: SavedEventIdChange): E {
  if (event.calendar_id !== change.fromCalendar) return event;
  if (seriesOf(event) !== change.from) return event;
  const id = event.id.startsWith(change.from)
    ? change.to + event.id.slice(change.from.length)
    : event.id;
  const calendar_id = change.toCalendar;
  return typeof event.series_id === 'string'
    ? { ...event, id, calendar_id, series_id: change.to }
    : { ...event, id, calendar_id };
}
