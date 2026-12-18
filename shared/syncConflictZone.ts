// A sync conflict on an event's zone (DESIGN-event-time-zone.md, T5): on the
// zone of its start or of its end. The conflict dialog shows a field's two
// values as stored, which for a zone is its tz name. Such a conflict names
// each zone by city, on both surfaces and in the copied text.

import { zoneCityName } from './zoneFormText';

/** The subset of a conflict record this module needs; the platforms' full
 *  `SyncConflict` types satisfy it. */
export interface ZoneConflictLike {
  row_kind: string;
  field: string;
  local_value: string | null;
  remote_value: string | null;
}

/**
 * A conflict's stored value as the dialog shows it: a JSON string as its
 * text, a number or truth value as written, an object or a list as JSON,
 * and nothing as an em dash. One decode for both surfaces: the phone read
 * an object as "[object Object]" on both sides, so a screen reader user
 * could not tell the two versions apart.
 */
export function decodeConflictValue(raw: string | null): string {
  if (raw === null) return '—';
  try {
    const parsed: unknown = JSON.parse(raw);
    if (parsed === null || parsed === undefined) return '—';
    if (typeof parsed === 'string') return parsed;
    if (typeof parsed === 'number' || typeof parsed === 'boolean') return String(parsed);
    return JSON.stringify(parsed);
  } catch {
    return raw;
  }
}

/** A zone field as the conflict stores it: a JSON string, or nothing;
 *  `undefined` for a value that is neither. */
function storedZone(raw: string | null): string | null | undefined {
  if (raw === null) return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (value === null) return null;
    return typeof value === 'string' ? value : undefined;
  } catch {
    return undefined;
  }
}

/** The name a zone conflict goes by, as a key under
 *  `dialogs.syncConflicts.fieldName`: the zone of the start or of the end. */
export type ZoneConflictField = 'tzid' | 'end_tzid';

/** The two zones of a zone conflict, by city, and the name of its field. */
export interface ZoneConflict {
  field: ZoneConflictField;
  local: string;
  remote: string;
}

function namedZones(
  field: ZoneConflictField,
  local: string | null | undefined,
  remote: string | null | undefined,
): ZoneConflict | null {
  const localName = zoneCityName(local ?? null);
  const remoteName = zoneCityName(remote ?? null);
  return localName === remoteName ? null : { field, local: localName, remote: remoteName };
}

/**
 * The zone on each side, by city ("Berlin", "New York", "UTC"), where a
 * conflict is on an event's zone: on the zone of its start or of its end.
 * `null` for any other conflict, which shows its values as they are. Two
 * names of one clock (UTC and none, an alias and its zone) are no
 * difference: the sync engine raises no such conflict. None is UTC.
 */
export function zoneConflict(conflict: ZoneConflictLike): ZoneConflict | null {
  if (conflict.row_kind !== 'event') return null;
  if (conflict.field !== 'tzid' && conflict.field !== 'end_tzid') return null;
  const local = storedZone(conflict.local_value);
  const remote = storedZone(conflict.remote_value);
  if (local === undefined || remote === undefined) return null;
  return namedZones(conflict.field, local, remote);
}
