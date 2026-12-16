import { describe, expect, it } from 'vitest';

import { newEventStart } from '@aperio/shared';

/**
 * What both quick adds read a typed start as (DESIGN-event-time-zone.md,
 * „Nach Stufe 3: kleine Reste“, R1): the clock the new appointment gets, as
 * the editor reads a single's start (E10, H5). The phone reaches it through
 * `quickAddTimes` (quickAddZones.phone.test.ts).
 */
describe('newEventStart', () => {
  it("reads the time on the zone the appointment gets", () => {
    expect(newEventStart('2026-06-20', '10:00', 'Europe/Berlin')).toEqual({
      kind: 'at',
      at: '2026-06-20T08:00:00Z',
    });
    expect(newEventStart('2026-06-20', '10:00', 'America/New_York')).toEqual({
      kind: 'at',
      at: '2026-06-20T14:00:00Z',
    });
  });

  it('says a time that zone skips, with what the editor says it by', () => {
    expect(newEventStart('2026-03-29', '02:30', 'Europe/Berlin')).toMatchObject({
      kind: 'gap',
      date: '2026-03-29',
      time: '02:30',
      clock: 'Europe/Berlin',
    });
  });

  it("reads it on the device's clock where the appointment gets no zone, or UTC", () => {
    const local = new Date(2026, 5, 20, 10, 0).toISOString();
    expect(newEventStart('2026-06-20', '10:00', null)).toEqual({ kind: 'at', at: local });
    expect(newEventStart('2026-06-20', '10:00', 'UTC')).toEqual({ kind: 'at', at: local });
  });

  it('names nothing for values that name nothing', () => {
    expect(newEventStart('', '10:00', 'Europe/Berlin').kind).toBe('unreadable');
  });
});
