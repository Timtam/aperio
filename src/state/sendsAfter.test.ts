import { describe, expect, it } from 'vitest';

import { sendsAfter, type EventWritten } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import { anEvent } from '../testing/items';

// Whether the guests of an event that was saved get a file (E11 to E14).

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

/** What its guests are offered after `written`, of an editor opened on `row`. */
function sends(
  written: Partial<EventWritten> & Pick<EventWritten, 'part' | 'saved'>,
  row: CalendarEvent | null,
) {
  const whole = { sent: written.saved, stood: row, occurrence: null, head: null, ...written };
  return sendsAfter(whole, row);
}

describe('what the guests are sent after a save', () => {
  it('is the invitation of a new meeting invited by file', () => {
    const saved = byFile();
    expect(sends({ part: 'new', saved }, null)).toEqual({ event: saved, offer: 'invite' });
    expect(sends({ part: 'new', saved: series() }, null)).toBeNull();
  });

  it('is the update of a whole event that is another than the one that stood there', () => {
    const [stood, saved] = [byFile(), byFile({ title: 'Kurz' })];
    const update = { event: saved, offer: 'update' };
    expect(sends({ part: 'whole', saved, stood }, stood)).toEqual(update);
    expect(sends({ part: 'from_first', saved, stood }, stood)).toEqual(update);
  });

  it('is the update of one occurrence where only its zone changed (E14)', () => {
    const stood = occurrence();
    const after = (saved: CalendarEvent) =>
      sends({ part: 'occurrence', saved, stood, occurrence: SLOT }, byFile());
    expect(after(occurrence(TOKYO))).toEqual({ event: byFile(), offer: 'update' });
    expect(after(occurrence())).toBeNull();
  });

  it('is the gap first, once there is one', () => {
    const saved = byFile({ id: 'ev-2', recurrence: null });
    const after = (over: Partial<CalendarEvent>) =>
      sends(
        {
          part: 'of_its_own',
          saved: { ...saved, ...over },
          stood: occurrence(),
          occurrence: SLOT,
        },
        byFile(),
      );
    expect(after({})).toEqual({
      event: byFile(),
      offer: 'update',
      then: { event: saved, offer: 'invite' },
    });
    const original_left_in = { container: 'cal-1', deletion: 'refused' } as const;
    const left = { ...saved, original_left_in };
    expect(after({ original_left_in })).toEqual({ event: left, offer: 'invite' });
  });

  it('is nothing for the rest of a series', () => {
    const rest = { part: 'rest', saved: byFile({ id: 'ev-2' }), stood: byFile() } as const;
    expect(sends({ ...rest, occurrence: SLOT }, byFile())).toBeNull();
  });
});
