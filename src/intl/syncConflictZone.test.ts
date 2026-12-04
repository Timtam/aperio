import { describe, expect, it } from 'vitest';

import { decodeConflictValue, zoneConflict } from '@aperio/shared';

/**
 * A sync conflict on an event's zone names each zone by city: on the zone of
 * its start or of its end (DESIGN-event-time-zone.md, T5), or on a repeat
 * from a build before 0.3.0 that differs only in its zone (stage 14 of
 * DESIGN-series-time-zone.md); any other conflict shows its values as they
 * are.
 */
const repeat = (fields: Record<string, unknown>) => JSON.stringify({ rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [], ...fields });
const conflict = (local: string | null, remote: string | null, extra: { row_kind?: string; field?: string } = {}) => ({
  row_kind: 'event',
  field: 'recurrence',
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
  it('names the two zones by city where only the zone differs', () => {
    expect(
      zoneConflict(conflict(repeat({ tzid: 'Europe/Berlin' }), repeat({ tzid: 'America/New_York' }))),
    ).toEqual({ field: 'seriesZone', local: 'Berlin', remote: 'New York' });
  });

  it('names a repeat without a zone as UTC', () => {
    expect(zoneConflict(conflict(repeat({}), repeat({ tzid: 'Asia/Tokyo' })))).toEqual({
      field: 'seriesZone',
      local: 'UTC',
      remote: 'Tokyo',
    });
  });

  it('reads two spellings of one repeat as one: key order, null and empty parts', () => {
    const local = JSON.stringify({ tzid: 'Europe/Berlin', exceptions: [], rrule: 'FREQ=WEEKLY;BYDAY=MO' });
    const remote = JSON.stringify({ rrule: 'FREQ=WEEKLY;BYDAY=MO', tzid: 'America/New_York', anchor: null });
    expect(zoneConflict(conflict(local, remote))).toEqual({ field: 'seriesZone', local: 'Berlin', remote: 'New York' });
  });

  it('is none where anything besides the zone differs', () => {
    expect(
      zoneConflict(
        conflict(repeat({ tzid: 'Europe/Berlin' }), repeat({ tzid: 'America/New_York', rrule: 'FREQ=WEEKLY;BYDAY=TU' })),
      ),
    ).toBeNull();
    expect(
      zoneConflict(
        conflict(
          repeat({ tzid: 'Europe/Berlin' }),
          repeat({ tzid: 'America/New_York', exceptions: ['2026-11-30T08:00:00Z'] }),
        ),
      ),
    ).toBeNull();
  });

  it('is none for two names of one clock', () => {
    expect(zoneConflict(conflict(repeat({ tzid: 'UTC' }), repeat({ tzid: null })))).toBeNull();
    expect(
      zoneConflict(conflict(repeat({ tzid: 'Asia/Calcutta' }), repeat({ tzid: 'Asia/Kolkata' }))),
    ).toBeNull();
  });

  it('is none for any other field, row or value', () => {
    const zoned = repeat({ tzid: 'Europe/Berlin' });
    const other = repeat({ tzid: 'America/New_York' });
    expect(zoneConflict(conflict(zoned, other, { field: 'start' }))).toBeNull();
    expect(zoneConflict(conflict(zoned, other, { row_kind: 'task' }))).toBeNull();
    expect(zoneConflict(conflict(null, other))).toBeNull();
    expect(zoneConflict(conflict('not json', other))).toBeNull();
  });
});

describe('zoneConflict on the zone fields', () => {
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
});
