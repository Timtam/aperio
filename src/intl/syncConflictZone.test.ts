import { describe, expect, it } from 'vitest';

import { decodeConflictValue, zoneConflict } from '@aperio/shared';

/**
 * A sync conflict on an event's zone names each zone by city: on the zone of
 * its start or of its end (DESIGN-event-time-zone.md, T6); any other conflict
 * shows its values as they are.
 */
const conflict = (local: string | null, remote: string | null, extra: { row_kind?: string; field?: string } = {}) => ({
  row_kind: 'event',
  field: 'tzid',
  local_value: local,
  remote_value: remote,
  ...extra,
});

describe('decodeConflictValue', () => {
  it('reads a string as its text, a scalar as written, and nothing as a dash', () => {
    expect(decodeConflictValue(JSON.stringify('Abendrunde'))).toBe('Abendrunde');
    expect(decodeConflictValue('3')).toBe('3');
    expect(decodeConflictValue('true')).toBe('true');
    expect(decodeConflictValue('null')).toBe('—');
    expect(decodeConflictValue(null)).toBe('—');
    expect(decodeConflictValue('not json')).toBe('not json');
  });

  // Stage 14 review: the phone read every object as "[object Object]".
  it('reads an object as JSON, never as [object Object]', () => {
    const value = JSON.stringify({ rrule: 'FREQ=WEEKLY;BYDAY=MO', tzid: 'Europe/Berlin' });
    expect(decodeConflictValue(value)).toBe(value);
    expect(decodeConflictValue('[1,2]')).toBe('[1,2]');
  });
});

describe('zoneConflict', () => {
  const zone = (name: string | null) => JSON.stringify(name);

  it('names the zone of the start and of the end by city', () => {
    expect(zoneConflict(conflict(zone('Europe/Berlin'), zone('America/New_York'), { field: 'tzid' }))).toEqual({
      field: 'tzid',
      local: 'Berlin',
      remote: 'New York',
    });
    expect(zoneConflict(conflict(zone('Asia/Tokyo'), zone(null), { field: 'end_tzid' }))).toEqual({
      field: 'end_tzid',
      local: 'Tokyo',
      remote: 'UTC',
    });
    expect(zoneConflict(conflict(null, zone('Asia/Tokyo'), { field: 'tzid' }))).toEqual({
      field: 'tzid',
      local: 'UTC',
      remote: 'Tokyo',
    });
  });

  it('is none for two names of one clock', () => {
    expect(zoneConflict(conflict(zone('UTC'), zone(null), { field: 'tzid' }))).toBeNull();
    expect(zoneConflict(conflict(zone('Asia/Calcutta'), zone('Asia/Kolkata'), { field: 'end_tzid' }))).toBeNull();
  });

  it('is none for a value that is no zone, or a row that is no event', () => {
    expect(zoneConflict(conflict('3', zone('Asia/Tokyo'), { field: 'tzid' }))).toBeNull();
    expect(zoneConflict(conflict('not json', zone('Asia/Tokyo'), { field: 'tzid' }))).toBeNull();
    expect(
      zoneConflict(conflict(zone('Europe/Berlin'), zone('Asia/Tokyo'), { field: 'tzid', row_kind: 'task' })),
    ).toBeNull();
  });

  it('is none for any other field, a repeat included', () => {
    expect(zoneConflict(conflict(zone('Europe/Berlin'), zone('America/New_York'), { field: 'start' }))).toBeNull();
    // A repeat shows its values as they are: no build since 0.3.0 keeps a
    // series' zone in its rule.
    const repeat = (tzid: string) => JSON.stringify({ rrule: 'FREQ=WEEKLY;BYDAY=MO', tzid });
    expect(
      zoneConflict(conflict(repeat('Europe/Berlin'), repeat('America/New_York'), { field: 'recurrence' })),
    ).toBeNull();
  });
});
