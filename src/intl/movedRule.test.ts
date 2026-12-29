import { describe, expect, it } from 'vitest';

import { movedTailRule, type TailRuleMove } from '@aperio/shared';

// The rule an editor shows for "this and all following" once its start has moved. How a rule
// moves is the core's (`cal_core::series_tail`); here, that what an editor knows reaches it.

/** An instant of 2026 on UTC. */
const at = (day: string, time = '09:00') => `2026-${day}T${time}:00.000Z`;
const midnight = (day: number) => new Date(2026, 7, day).toISOString();
/** As a rule writes an instant. */
const inRule = (iso: string) => iso.replace(/[-:]/g, '').replace(/\.\d{3}/, '');
const shifted = (rrule: string) => ({ outcome: 'shifted', rrule });

const TIMED = { tzid: null, all_day: false, endsByDate: false };
const DAYS = { ...TIMED, all_day: true };

function moved(rrule: string, from: string, start: string, more: Partial<TailRuleMove> = {}) {
  const series = more.series ?? TIMED;
  const tail = { start, all_day: series.all_day };
  return movedTailRule({ rrule, series, from, opened: from, tail, ...more });
}

describe('movedTailRule', () => {
  it('moves with the start, or says why it cannot (193)', () => {
    expect(moved('FREQ=WEEKLY;BYDAY=MO', at('08-24'), at('08-25'))).toEqual(
      shifted('FREQ=WEEKLY;BYDAY=TU'),
    );
    expect(moved('FREQ=MONTHLY;BYMONTHDAY=10', at('09-10'), at('09-30'))).toEqual({
      outcome: 'refused',
      reason: 'month_end',
    });
  });

  it('counts from the start the edit is read against (192)', () => {
    // Opened on the Wednesday its occurrence had been moved to: Mondays stay Mondays.
    const [wednesday, monday] = [at('08-26'), at('08-24')];
    expect(moved('FREQ=WEEKLY;BYDAY=MO', monday, wednesday, { opened: wednesday })).toEqual(
      shifted('FREQ=WEEKLY;BYDAY=MO'),
    );
  });

  it("reads the day on the series' own clock", () => {
    // Monday 20:00 in New York, moved to 02:00 the next morning.
    const series = { ...TIMED, tzid: 'America/New_York' };
    expect(
      moved('FREQ=WEEKLY;BYDAY=MO', at('08-25', '00:00'), at('08-25', '06:00'), { series }),
    ).toEqual(shifted('FREQ=WEEKLY;BYDAY=TU'));
  });

  it("reads an end by its date where the series' calendar stores one", () => {
    // `T235959Z` is 18:59 in New York, before that day's occurrence at 19:00.
    const rule = 'FREQ=DAILY;UNTIL=20261110T235959Z';
    const on = (endsByDate: boolean) =>
      moved(rule, at('11-03', '00:00'), at('11-02', '23:00'), {
        series: { tzid: 'America/New_York', all_day: false, endsByDate },
      });
    expect(on(true)).toEqual(shifted('FREQ=DAILY;UNTIL=20261111T045959Z'));
    expect(on(false)).toEqual(shifted('FREQ=DAILY;UNTIL=20261110T225958Z'));
  });

  it('ends at the time of day a series of days gets, in the zone it gets it in', () => {
    const ending = (more: Partial<TailRuleMove>) =>
      moved('FREQ=DAILY;UNTIL=20260831', midnight(26), evening(27), {
        series: DAYS,
        tail: { start: evening(27), all_day: false },
        ...more,
      });
    const evening = (day: number) => new Date(2026, 7, day, 18).toISOString();
    // One day later: its last one is on 1 September. This device's zone, where none is named.
    const last = shifted(`FREQ=DAILY;UNTIL=${inRule(evening(32))}`);
    expect(ending({})).toEqual(last);
    // Tokyo keeps its hour all year.
    const tokyo = (day: string) => `2026-${day}T09:00:00.000Z`;
    expect(
      ending({ zone: 'Asia/Tokyo', tail: { start: tokyo('08-27'), all_day: false } }),
    ).toEqual(shifted(`FREQ=DAILY;UNTIL=${inRule(tokyo('09-01'))}`));
  });
});
