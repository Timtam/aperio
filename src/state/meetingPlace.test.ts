import { describe, expect, it } from 'vitest';

import { isMeetingOfSeries, meetingNoteKey, meetingPlace } from '@aperio/shared';

/** Which event a meeting made in an open editor belongs to, and what is said of it. */

const KEEPS = { stores_occurrence_exceptions: true };
const slot = '2026-12-21T09:00:00.000Z';
const ONE = {
  id: 'ev-1',
  title: 'Planung',
  start: '2026-12-14T09:00:00Z',
  end: '2026-12-14T10:00:00Z',
  recurrence: null,
};
const SHOWN = { ...ONE, id: `ev-1@${slot}`, series_id: 'ev-1', occurrence_start: slot };
const OWN = 'ev-1::rid::2026-12-21T09:00:00Z';

describe('meetingPlace', () => {
  it('is none before the event is there', () => {
    expect(meetingPlace({ row: null, calendar: KEEPS, scope: 'series' })).toBeNull();
  });

  it('is the event itself, or the series opened as such', () => {
    expect(meetingPlace({ row: ONE, calendar: {}, scope: 'series' })).toMatchObject({
      event: { id: 'ev-1' },
      kind: 'event',
      ownFirst: false,
    });
    expect(meetingPlace({ row: SHOWN, calendar: KEEPS, scope: 'series' })).toMatchObject({
      event: { id: 'ev-1' },
      kind: 'event',
    });
  });

  it('is the one date with "only this event", on both devices', () => {
    const date = { event: { id: OWN, title: 'Planung' }, kind: 'date', ownFirst: false };
    const at = { calendar: KEEPS, scope: 'occurrence' } as const;
    expect(meetingPlace({ row: SHOWN, ...at })).toMatchObject(date);
    // The phone opens the series and names the date beside it.
    expect(meetingPlace({ row: ONE, occurrence: slot, ...at })).toMatchObject(date);
  });

  it('is the date a changed occurrence is, whatever is asked for', () => {
    const row = { ...ONE, id: OWN };
    for (const scope of ['occurrence', 'series'] as const) {
      expect(meetingPlace({ row, calendar: KEEPS, scope })).toMatchObject({
        event: { id: OWN },
        kind: 'date',
      });
    }
  });

  it('is the series where the calendar keeps no date of its own in it', () => {
    expect(meetingPlace({ row: SHOWN, calendar: {}, scope: 'occurrence' })).toMatchObject({
      event: { id: 'ev-1' },
      kind: 'series',
      ownFirst: true,
    });
  });

  it('is the series with "this and all following"', () => {
    expect(meetingPlace({ row: SHOWN, calendar: KEEPS, scope: 'this_and_future' })).toMatchObject({
      event: { id: 'ev-1' },
      kind: 'series',
      ownFirst: false,
    });
  });

  it('names the open editor, not what it saves', () => {
    const session = (scope: 'occurrence' | 'series', occurrence?: string) =>
      meetingPlace({ row: ONE, occurrence, calendar: KEEPS, scope })?.session;
    expect(session('occurrence', slot)).toBe(session('series', slot));
    expect(session('series', '2026-12-28T09:00:00.000Z')).not.toBe(session('series', slot));
  });
});

describe('what is said beside the buttons', () => {
  const none = { binding: null, of_series: false, meeting: null };
  const own = { ...none, binding: {} };
  const of = { ...own, of_series: true };
  const at = (kind: 'event' | 'date' | 'series', ownFirst = false) => ({ kind, ownFirst });

  it.each([
    [at('event'), none, null],
    [at('event'), own, 'meetingOwned'],
    [at('event'), { ...none, meeting: {} }, 'meetingNotOwned'],
    [at('date'), null, 'meetingForDate'],
    [at('date'), own, 'meetingOwnedByDate'],
    [at('date'), of, 'meetingOwnedBySeries'],
    [at('series'), none, 'meetingForSeries'],
    [at('series'), own, 'meetingOwnedBySeries'],
    [at('series', true), none, 'saveAsOwnEventFirst'],
    [at('series', true), own, 'meetingOwnedBySeries'],
  ])('is said of %o with %o', (place, found, key) => {
    expect(meetingNoteKey(place, found)).toBe(key && `conferencing.${key}`);
  });

  it('knows the meeting of a whole series', () => {
    expect(isMeetingOfSeries(at('date'), of)).toBe(true);
    expect(isMeetingOfSeries(at('date'), own)).toBe(false);
    expect(isMeetingOfSeries(at('series'), own)).toBe(true);
    expect(isMeetingOfSeries(at('series'), none)).toBe(false);
  });
});
