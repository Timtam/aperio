// An event that a save gave a new id.
//
// Exchange folds an item's ChangeKey into the id Aperio sees, so every save of
// an Exchange series or single mints a new one; a move to another calendar
// re-creates the event there under a new id on most providers. The hosts carry
// the event's group membership across at once
// (`EventGroupsRepo::follow_saved_event`, `relocate`); what a surface still
// holds — the event a group dialog was opened for, a screen's route
// parameters, the series an editor is about to offer to carry — would
// otherwise look the old id up and find nothing: the group dialog said the
// event was in no group (Toni's manual round, 2026-11-28).
//
// The API clients report every save here; whoever holds an event by id
// listens and follows.

import type { EventGroup } from './generated/EventGroup';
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

/** What a save says beside the event. */
export interface EventSaveOptions<E> {
  /** The changed occurrences a series brings into a calendar that takes them. */
  changed?: readonly E[];
  /** The event as the surface opened it, where it held it for a while. */
  before?: E;
  /** The surface can show a save that waits: where the provider cannot take it
   *  now, it is kept on this device and the event comes back with `pending`.
   *  Without it such a save fails, as it must where a later step needs it. */
  mayWait?: boolean;
}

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

/**
 * The series id a surface holding `event` should ask under now: the id the
 * host's by-id lookup answers with. That lookup finds a row under an older id
 * of the same item, and providers re-mint ids behind a surface's back —
 * Exchange on an answer to an invitation, a deleted occurrence, an edit in
 * Outlook or on another device — while the host's healing moves the group
 * member onto the new one. Asked under the id it was opened with, a group
 * dialog found no group and called the event ungrouped (TODO A9,
 * 2026-11-28).
 *
 * A newer id is reported as a save's is ([`noteSavedEvent`]), so whatever
 * holds the event by id follows; a failed lookup, or one that finds nothing,
 * keeps the id held.
 */
export async function currentSeriesId(
  event: { id: string; calendar_id: string; series_id?: unknown },
  lookup: (
    id: string,
    calendarId: string,
  ) => Promise<{ id: string; calendar_id: string; series_id?: unknown } | null>,
): Promise<string> {
  const held = seriesOf(event);
  let now: { id: string; calendar_id: string; series_id?: unknown } | null;
  try {
    now = await lookup(held, event.calendar_id);
  } catch {
    return held;
  }
  if (now == null || typeof now.id !== 'string' || now.calendar_id !== event.calendar_id) {
    return held;
  }
  const id = seriesOf(now);
  if (id !== held) noteSavedEvent({ id: held, calendar_id: event.calendar_id }, now);
  return id;
}

/** A series or single, by calendar and id, as group membership names it. */
export interface SeriesKey {
  calendar_id: string;
  event_id: string;
}

/**
 * Where a saved series may be held in its group now, most likely first: as
 * the saves in `changes` renamed or moved it, each in turn, then as it was
 * sent — a host keeps a member on the old id when the new one is already
 * taken. The editors collect `changes` while they save, and look the group up
 * under these, so the offer to carry an edit to the other copies does not ask
 * under an id the save just retired.
 */
export function savedSeriesKeys(
  saved: { id: string; calendar_id: string; series_id?: unknown },
  changes: readonly SavedEventIdChange[],
): SeriesKey[] {
  const now = changes.reduce((event, change) => followSavedEventId(event, change), saved);
  const keys = [
    { calendar_id: now.calendar_id, event_id: seriesOf(now) },
    { calendar_id: saved.calendar_id, event_id: seriesOf(saved) },
  ];
  return keys[0].calendar_id === keys[1].calendar_id && keys[0].event_id === keys[1].event_id
    ? [keys[0]]
    : keys;
}

/**
 * The id group membership names `target` by after a save of it returned
 * `saved`: the returned row's series where it came back in the same calendar
 * (a provider may hand it back under a new id, and the hosts move the
 * membership there), else the target's own. What the carry uses to take a
 * copy out of its group and into the new one after writing it; asked under
 * the old id, it found nothing and grouped an id that no longer exists.
 */
export function seriesIdAfterSave(
  target: SeriesKey,
  saved: { id: string; calendar_id: string; series_id?: unknown } | null | undefined,
): string {
  if (saved == null || typeof saved.id !== 'string') return target.event_id;
  if (saved.calendar_id !== target.calendar_id) return target.event_id;
  return seriesOf(saved);
}

/** The first of `keys` one of `groups` holds, with that group; `null` when
 *  none does. */
export function groupHolding(
  groups: readonly EventGroup[],
  keys: readonly SeriesKey[],
): { group: EventGroup; anchor: SeriesKey } | null {
  for (const key of keys) {
    const group = groups.find((g) =>
      g.members.some((m) => m.calendar_id === key.calendar_id && m.event_id === key.event_id),
    );
    if (group) return { group, anchor: key };
  }
  return null;
}

/**
 * Whether an editor's save of `event` can wait for its provider: not where a
 * group holds the event, since the other copies are asked about right after the
 * save, which must have arrived then. Nor where the group cannot be read
 * (`read` is the API's `eventGroupsForEvents`).
 */
export async function isUngrouped(
  event: { id: string; calendar_id: string; series_id?: unknown },
  read: (keys: SeriesKey[]) => Promise<readonly EventGroup[]>,
): Promise<boolean> {
  const keys = savedSeriesKeys(event, []);
  try {
    return groupHolding(await read(keys), keys) === null;
  } catch {
    return false;
  }
}
