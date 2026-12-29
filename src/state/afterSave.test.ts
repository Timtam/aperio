import { describe, expect, it } from 'vitest';

import {
  afterSave,
  type EventInEditor,
  type EventWritten,
  type SeriesZoneAnswer,
} from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { anEvent } from '../testing/items';

// What an editor asks once a save stands: whether the other copies of the appointment follow,
// and whether its guests get a file.

const BERLIN = { tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
const TOKYO = { tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' };
const SLOT = '2026-12-14T09:00:00.000Z';
/** Mondays at 10:00 in Berlin, with a guest. */
const series = (over: Partial<CalendarEvent> = {}) =>
  anEvent({
    id: 'ev-1',
    start: '2026-12-07T09:00:00.000Z',
    end: '2026-12-07T10:00:00.000Z',
    recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=MO', exceptions: [] },
    attendees: ['ana@example.org'],
    ...BERLIN,
    ...over,
  });
const byFile = (over: Partial<CalendarEvent> = {}) => series({ invites_by_file: true, ...over });
/** The one of 14 December, as a row of its own. */
const occurrence = (over: Partial<CalendarEvent> = {}) =>
  byFile({
    id: 'ev-1::rid::2026-12-14T09:00:00Z',
    start: SLOT,
    end: '2026-12-14T10:00:00.000Z',
    recurrence: null,
    ...over,
  });

/** What is asked after `written`, of an editor opened on `row`. */
function asked(
  written: Partial<EventWritten> & Pick<EventWritten, 'part' | 'saved'>,
  row: CalendarEvent | null,
  repeat: { clock?: { tzid: string | null }; answer?: SeriesZoneAnswer } = {},
) {
  const editor = {
    opened: row && { shown: row, occurrence: null, series: null, scope: 'series' },
    edited: { repeat },
  } as unknown as EventInEditor;
  const whole = { sent: written.saved, stood: row, occurrence: null, head: null, ...written };
  return afterSave(whole, editor, row);
}

describe('what is asked after a save', () => {
  it('sends the invitation of a new meeting invited by file, and offers nothing to copies', () => {
    const saved = byFile();
    expect(asked({ part: 'new', saved }, null)).toEqual({
      carry: null,
      send: { event: saved, offer: 'invite' },
    });
    expect(asked({ part: 'new', saved: series() }, null)).toEqual({ carry: null, send: null });
  });

  it('compares a whole event with what stood there', () => {
    const [stood, saved] = [byFile(), byFile({ title: 'Kurz' })];
    expect(asked({ part: 'whole', saved, stood }, stood)).toEqual({
      carry: { before: stood, edited: saved, scope: 'series', occurrence: null, zoneMove: null },
      send: { event: saved, offer: 'update' },
    });
    expect(asked({ part: 'from_first', saved, stood }, stood).carry?.scope).toBe('future');
  });

  it('offers the update of one occurrence where only its zone changed (E14)', () => {
    const stood = occurrence();
    const after = (saved: CalendarEvent) =>
      asked({ part: 'occurrence', saved, stood, occurrence: SLOT }, byFile());
    // It carries the series the editor was opened on.
    expect(after(occurrence(TOKYO))).toMatchObject({
      carry: { before: stood, scope: 'occurrence', occurrence: SLOT },
      send: { event: byFile(), offer: 'update' },
    });
    expect(after(occurrence()).send).toBeNull();
  });

  it('tells the guests of the gap first, once there is one', () => {
    const saved = byFile({ id: 'ev-2', recurrence: null });
    const after = (over: Partial<CalendarEvent>) =>
      asked(
        {
          part: 'of_its_own',
          saved: { ...saved, ...over },
          stood: occurrence(),
          occurrence: SLOT,
        },
        byFile(),
      ).send;
    expect(after({})).toEqual({
      event: byFile(),
      offer: 'update',
      then: { event: saved, offer: 'invite' },
    });
    const left = { ...saved, original_left_in: 'cal-1' };
    expect(after({ original_left_in: 'cal-1' })).toEqual({ event: left, offer: 'invite' });
  });

  it('compares the rest of a series with what the editor showed, and sends nothing', () => {
    const shown = series({ title: 'Gezeigt' });
    const { carry, send } = asked(
      { part: 'rest', saved: byFile({ id: 'ev-2' }), stood: byFile(), occurrence: SLOT },
      shown,
    );
    expect(carry).toMatchObject({ before: shown, scope: 'future', occurrence: SLOT });
    expect(send).toBeNull();
  });

  it('hands on how a zone moved the series, and offers nothing where that is not known (137a)', () => {
    const [stood, saved] = [series(), series(TOKYO)];
    const answer = {
      start: stood.start,
      rrule: 'FREQ=WEEKLY;BYDAY=MO',
      exceptions: [],
      movedMinutes: -480,
    };
    const clock = { tzid: 'Asia/Tokyo' };
    const whole = (repeat: Parameters<typeof asked>[2]) =>
      asked({ part: 'whole', saved, stood }, stood, repeat).carry;
    expect(whole({ clock, answer })?.zoneMove).toMatchObject({
      appliedStart: stood.start,
      movedMinutes: -480,
      anchorAfter: { tzid: 'Asia/Tokyo' },
    });
    expect(whole({ clock })).toBeNull();
    // A new part without a zone picked was in a calendar that keeps none.
    const rest = (repeat: Parameters<typeof asked>[2]) =>
      asked({ part: 'rest', saved, stood }, stood, repeat).carry;
    expect(rest({ clock })).toBeNull();
    expect(rest({})).not.toBeNull();
  });
});
