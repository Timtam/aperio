// A sync conflict on an event's zone (DESIGN-event-time-zone.md, T5): on the
// zone of its start or of its end, or, from a build before 0.3.0 that kept a
// series' zone in its rule, on a repeat that differs only in that zone (stage
// 14 of DESIGN-series-time-zone.md). The conflict dialog shows a field's two
// values as stored, which for a repeat is a block of JSON a screen reader
// reads character by character, and for a zone its tz name. Such a conflict
// names each zone by city, on both surfaces and in the copied text.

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

/** A repeat as the conflict stores it: JSON with a rule, and from a build
 *  before 0.3.0 maybe a zone. */
type StoredRepeat = Record<string, unknown> & { rrule: string; tzid?: string | null };

function storedRepeat(raw: string | null): StoredRepeat | null {
  if (raw === null) return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (value === null || typeof value !== 'object' || Array.isArray(value)) return null;
    return typeof (value as { rrule?: unknown }).rrule === 'string' ? (value as StoredRepeat) : null;
  } catch {
    return null;
  }
}

/** The value as text with its keys sorted and its empty parts left out, so
 *  two spellings of one repeat read the same: a key one side writes as
 *  `null` or `[]` and the other leaves out says nothing either way. */
function canonicalText(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalText).join(',')}]`;
  if (value !== null && typeof value === 'object') {
    const entries = Object.entries(value as Record<string, unknown>)
      .filter(([, part]) => part !== null && part !== undefined && !(Array.isArray(part) && part.length === 0))
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    return `{${entries.map(([key, part]) => `${JSON.stringify(key)}:${canonicalText(part)}`).join(',')}}`;
  }
  return JSON.stringify(value);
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
 *  `dialogs.syncConflicts.fieldName`: the zone of the start, of the end, or
 *  the series' zone a repeat from an older build carried. */
export type ZoneConflictField = 'tzid' | 'end_tzid' | 'seriesZone';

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
 * conflict is on an event's zone: on the zone of its start or of its end, or
 * on a repeat that differs in the series' zone and in nothing else. `null`
 * for any other conflict, which shows its values as they are. Two names of
 * one clock (UTC and none, an alias and its zone) are no difference: the sync
 * engine raises no such conflict. Until an event that does not repeat carries
 * a zone, a zone on either side is a series' zone, and none is UTC.
 */
export function zoneConflict(conflict: ZoneConflictLike): ZoneConflict | null {
  if (conflict.row_kind !== 'event') return null;
  if (conflict.field === 'tzid' || conflict.field === 'end_tzid') {
    const local = storedZone(conflict.local_value);
    const remote = storedZone(conflict.remote_value);
    if (local === undefined || remote === undefined) return null;
    return namedZones(conflict.field, local, remote);
  }
  if (conflict.field !== 'recurrence') return null;
  const local = storedRepeat(conflict.local_value);
  const remote = storedRepeat(conflict.remote_value);
  if (local === null || remote === null) return null;
  const { tzid: localZone, ...localRest } = local;
  const { tzid: remoteZone, ...remoteRest } = remote;
  if (canonicalText(localRest) !== canonicalText(remoteRest)) return null;
  return namedZones('seriesZone', localZone, remoteZone);
}
