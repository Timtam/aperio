import { describe, expect, it } from 'vitest';
import {
  answeredRuleSetAt,
  changeClockField,
  cutRuleSetAt,
  fieldsAt,
  notedRuleStart,
  ownRuleScope,
  ruleFrameInstant,
  ruleFramesOf,
  ruleSetAtIn,
  ruleSetFromIn,
  ruleStartDayOf,
  seriesRuleScope,
  seriesStartFromOccurrence,
  wallOf,
  wireInstant,
  type FieldClock,
  type RuleSetAt,
} from '@aperio/shared';

/**
 * The start a repeat rule was set at and the frame each scope reads it in
 * (`shared/ruleSetAt.ts`, DESIGN-event-time-zone.md 2g-2d; both editors
 * since 2g-3d). The desktop's dialog tests drive these through the form
 * (`EventDialog.zoneChoice.test.tsx`, "the scope chosen in the form is a
 * switch", and `EventDialog.seriesClock.test.tsx`, a skipped start); the
 * phone's editor cannot be rendered under the tests, so its frames are
 * pinned here, from plain inputs.
 */

const zone = (tzid: string): FieldClock => ({ kind: 'zone', tzid });
const BERLIN = zone('Europe/Berlin');
const DAY = 86_400_000;

describe('ruleFrameInstant: a start the clock skips is read on the day the field shows', () => {
  it('reads 02:30 on the day New York skips it on that day', () => {
    const field = { date: '2026-03-08', time: '02:30', at: null };
    // The save still refuses the time.
    expect(wireInstant(field, zone('America/New_York'))).toBeNull();
    const at = ruleFrameInstant(field, zone('America/New_York'));
    expect(at).not.toBeNull();
    expect(wallOf(at!, 'America/New_York')?.date).toBe('2026-03-08');
  });

  it("reads 23:30 on Nuuk's skipped Saturday on that Saturday, not on the Sunday", () => {
    const at = ruleFrameInstant({ date: '2027-03-27', time: '23:30', at: null }, zone('America/Nuuk'));
    expect(at).not.toBeNull();
    expect(wallOf(at!, 'America/Nuuk')?.date).toBe('2027-03-27');
  });

  it('reads nothing for half a value', () => {
    expect(ruleFrameInstant({ date: '2026-03-08', time: '', at: null }, BERLIN)).toBeNull();
  });
});

describe('ruleFramesOf: the frame each scope reads the rule in', () => {
  /** Mondays at 16:30 in Berlin since 6 July. */
  const SERIES = { start: '2026-07-06T14:30:00.000Z', end: '2026-07-06T15:30:00.000Z', tzid: 'Europe/Berlin' };
  /** Its Monday, 7 December, an hour later in UTC (winter). */
  const OCCURRENCE = { start: '2026-12-07T15:30:00.000Z', end: '2026-12-07T16:30:00.000Z' };
  const atOccurrence = fieldsAt(OCCURRENCE.start, OCCURRENCE.end, BERLIN);
  const wholeFromOccurrence = seriesRuleScope({
    series: SERIES,
    occurrence: OCCURRENCE,
    allDay: false,
    startClock: BERLIN,
  });

  it('reads no rule where no scope does ("Nur dieser Termin")', () => {
    expect(ruleFramesOf({ scope: null, fields: atOccurrence, allDay: false, ruleSetAt: null })).toBeNull();
  });

  it('moves "this and all following" from the occurrence to the form\'s start', () => {
    const fields = changeClockField(atOccurrence, 'startDate', '2026-12-08');
    const frames = ruleFramesOf({
      scope: ownRuleScope(OCCURRENCE.start, OCCURRENCE.start),
      fields,
      allDay: false,
      ruleSetAt: null,
    });
    expect(frames).toEqual({
      frame: {
        from: OCCURRENCE.start,
        opened: OCCURRENCE.start,
        written: '2026-12-08T15:30:00.000Z',
        formStart: '2026-12-08T15:30:00.000Z',
        seriesFrame: false,
        allDay: false,
        setAt: null,
        setFrom: null,
      },
      noted: OCCURRENCE.start,
    });
  });

  it("reads the whole series opened from an occurrence from the series' start the edit gives it", () => {
    const frames = ruleFramesOf({ scope: wholeFromOccurrence, fields: atOccurrence, allDay: false, ruleSetAt: null });
    // Untouched, the series' own start.
    expect(frames?.frame).toMatchObject({ from: SERIES.start, written: SERIES.start, seriesFrame: true });
    const later = ruleFramesOf({
      scope: wholeFromOccurrence,
      fields: changeClockField(atOccurrence, 'startDate', '2026-12-08'),
      allDay: false,
      ruleSetAt: null,
    });
    expect(later?.frame?.written).toBe(new Date(Date.parse(SERIES.start) + DAY).toISOString());
  });

  it("keeps the series' frame while the end is half typed", () => {
    const fields = changeClockField(
      changeClockField(atOccurrence, 'startDate', '2026-12-08'),
      'endTime',
      '',
    );
    const frames = ruleFramesOf({ scope: wholeFromOccurrence, fields, allDay: false, ruleSetAt: null });
    expect(frames?.frame?.written).toBe(new Date(Date.parse(SERIES.start) + DAY).toISOString());
  });

  it('has no frame while the start is half typed, and the rule stays noted where it was', () => {
    const noted: RuleSetAt = {
      at: '2026-12-08T15:30:00.000Z',
      formStart: '2026-12-08T15:30:00.000Z',
      seriesFrame: false,
      allDay: false,
    };
    const frames = ruleFramesOf({
      scope: ownRuleScope(OCCURRENCE.start, OCCURRENCE.start),
      fields: changeClockField(atOccurrence, 'startTime', ''),
      allDay: false,
      ruleSetAt: noted,
    });
    expect(frames).toEqual({ frame: null, noted: noted.at });
  });

  it('reads a start noted in another frame in this one: the days the form moved since', () => {
    // Set under "Diesen und alle folgenden" with the start a day later: the
    // whole series reads that as its own start a day later.
    const setAt: RuleSetAt = {
      at: '2026-12-08T15:30:00.000Z',
      formStart: '2026-12-08T15:30:00.000Z',
      seriesFrame: false,
      allDay: false,
    };
    const frames = ruleFramesOf({ scope: wholeFromOccurrence, fields: atOccurrence, allDay: false, ruleSetAt: setAt });
    expect(frames?.frame?.setAt).toBe(new Date(Date.parse(SERIES.start) + DAY).toISOString());
    expect(frames?.noted).toBe(frames?.frame?.setAt);
    // Noted in the same kind of frame: as noted.
    const same = ruleFramesOf({
      scope: ownRuleScope(OCCURRENCE.start, OCCURRENCE.start),
      fields: atOccurrence,
      allDay: false,
      ruleSetAt: setAt,
    });
    expect(same?.frame?.setAt).toBe(setAt.at);
    expect(ruleSetAtIn(same?.frame ?? null, setAt)).toBe(setAt.at);
    expect(ruleSetAtIn(null, setAt)).toBe(setAt.at);
    expect(ruleSetAtIn(null, null)).toBeNull();
  });

  it('reads a start noted in another frame as a form of the kind it was noted in', () => {
    // Set under "Diesen und alle folgenden" at 16:30 a day later, then made
    // all-day: the whole series still reads it as its own start a day
    // later at 16:30, not as this device's midnight. The scope is built as
    // both editors build it, of the form's kind now.
    const setAt: RuleSetAt = {
      at: '2026-12-08T15:30:00.000Z',
      formStart: '2026-12-08T15:30:00.000Z',
      seriesFrame: false,
      allDay: false,
    };
    const frames = ruleFramesOf({
      scope: seriesRuleScope({ series: SERIES, occurrence: OCCURRENCE, allDay: true, startClock: BERLIN }),
      fields: changeClockField(atOccurrence, 'startDate', '2026-12-08'),
      allDay: true,
      ruleSetAt: setAt,
    });
    expect(frames?.frame?.setAt).toBe(new Date(Date.parse(SERIES.start) + DAY).toISOString());
    expect(frames?.frame?.allDay).toBe(true);
  });

  it("gives the series' start a cut reads as the occurrence's edit (`seriesStartFromOccurrence`)", () => {
    expect(
      seriesStartFromOccurrence(
        { series: SERIES, occurrence: OCCURRENCE, allDay: false, startClock: BERLIN },
        '2026-12-14T15:30:00.000Z',
        3_600_000,
      ),
    ).toBe(new Date(Date.parse(SERIES.start) + 7 * DAY).toISOString());
  });

  it('reads the start a rule was set at over a cut as a form of the kind it was noted in (`cutRuleSetAt`)', () => {
    // Mondays and Thursdays at 09:00 in New York from 15 June, cut at that
    // first occurrence; the rule set while timed, the form all-day since.
    const first = { start: '2026-06-15T13:00:00.000Z', end: '2026-06-15T14:00:00.000Z' };
    const input = {
      series: { ...first, tzid: 'America/New_York' },
      occurrence: first,
      allDay: true,
      startClock: zone('America/New_York'),
    };
    const noted: RuleSetAt = { at: first.start, formStart: first.start, seriesFrame: false, allDay: false };
    // As noted, not as an all-day form's start: this device's midnight of
    // that day.
    expect(cutRuleSetAt(input, first.start, noted, DAY)).toBe(first.start);
    expect(cutRuleSetAt(input, null, noted, DAY)).toBeNull();
    expect(cutRuleSetAt(input, first.start, null, DAY)).toBe(first.start);
  });
});

describe('the start a rule is noted at', () => {
  it('is where the frame writes the form\'s start, or as noted, or the opened start', () => {
    const frame = {
      from: 'a',
      opened: 'a',
      written: '2026-07-07T14:30:00.000Z',
      formStart: '2026-12-08T15:30:00.000Z',
      seriesFrame: true,
      allDay: true,
      setAt: null,
      setFrom: null,
    };
    expect(notedRuleStart(frame, null, 'x', false)).toEqual({
      at: frame.written,
      formStart: frame.formStart,
      seriesFrame: true,
      allDay: true,
    });
    const noted: RuleSetAt = { at: 'n', formStart: 'n', seriesFrame: false, allDay: false };
    expect(notedRuleStart(null, noted, 'x', true)).toBe(noted);
    // The opened start, of the opened event's kind.
    expect(notedRuleStart(null, null, '2026-12-07T15:30:00.000Z', true)).toEqual({
      at: '2026-12-07T15:30:00.000Z',
      formStart: '2026-12-07T15:30:00.000Z',
      seriesFrame: false,
      allDay: true,
    });
  });

  it("is an answer's start, with the form's start the answer left", () => {
    const fields = fieldsAt('2026-12-07T20:00:00.000Z', '2026-12-07T21:00:00.000Z', zone('Asia/Tokyo'));
    expect(answeredRuleSetAt('2026-11-02T20:00:00.000Z', fields, false, true)).toEqual({
      at: '2026-11-02T20:00:00.000Z',
      formStart: '2026-12-07T20:00:00.000Z',
      seriesFrame: true,
      allDay: false,
    });
  });

  it("is set at the fields' own start and moves from the answer's where the fields keep their own (K8, 95a)", () => {
    // A changed occurrence's tail, asked at its place in the series (Monday
    // 05:00 in Tokyo) while the occurrence keeps its own time (Tuesday 06:00).
    const fields = fieldsAt('2026-12-07T21:00:00.000Z', '2026-12-07T22:00:00.000Z', zone('Asia/Tokyo'));
    const setAt = answeredRuleSetAt('2026-12-06T20:00:00.000Z', fields, false, false, true);
    expect(setAt).toEqual({
      at: '2026-12-07T21:00:00.000Z',
      from: '2026-12-06T20:00:00.000Z',
      formStart: '2026-12-07T21:00:00.000Z',
      seriesFrame: false,
      allDay: false,
    });
    // Read in the frame it was set in: from the answer's start, opened at
    // the fields'; so a date moved a day later counts two days from there.
    const scope = ownRuleScope('2026-12-07T20:00:00.000Z', '2026-12-08T20:00:00.000Z');
    const later = changeClockField(fields, 'startDate', '2026-12-09');
    const frame = ruleFramesOf({ scope, fields: later, allDay: false, ruleSetAt: setAt })?.frame;
    expect(frame).toMatchObject({ setAt: setAt.at, setFrom: setAt.from });
    expect(ruleSetFromIn(frame ?? null, setAt)).toBe(setAt.from);
    expect(ruleSetFromIn(null, setAt)).toBe(setAt.from);
    // Another kind of frame reads it at the start it is set at.
    const whole = ruleFramesOf({
      scope: seriesRuleScope({
        series: { start: '2026-12-06T20:00:00.000Z', end: '2026-12-06T21:00:00.000Z', tzid: 'Asia/Tokyo' },
        occurrence: { start: '2026-12-07T21:00:00.000Z', end: '2026-12-07T22:00:00.000Z' },
        allDay: false,
        startClock: zone('Asia/Tokyo'),
      }),
      fields,
      allDay: false,
      ruleSetAt: setAt,
    })?.frame;
    expect(whole?.setFrom).toBe(whole?.setAt);
    // Set anywhere else, it moves from where it is set.
    const noted: RuleSetAt = { at: 'n', formStart: 'n', seriesFrame: false, allDay: false };
    expect(ruleSetFromIn(null, noted)).toBe('n');
    expect(ruleSetFromIn(null, null)).toBeNull();
  });
});

describe('ruleStartDayOf: the day the parts a rule leaves to its start are read from', () => {
  // 22:30 on 7 December in New York, the 8th in UTC.
  const OPENED = '2026-12-08T03:30:00.000Z';
  const base = {
    fieldsDate: '2026-12-09',
    allDay: false,
    seriesAllDay: false,
    zone: 'America/New_York',
  };
  const frame = (seriesFrame: boolean) => ({
    frame: {
      from: OPENED,
      opened: OPENED,
      // 23:30 on 7 July in New York, the 8th in UTC.
      written: '2026-07-08T03:30:00.000Z',
      formStart: OPENED,
      seriesFrame,
      allDay: false,
      setAt: null,
      setFrom: null,
    },
    noted: OPENED,
  });

  it("is the start field's date where the rule is written from the form's start", () => {
    expect(ruleStartDayOf({ ...base, frames: frame(false) })).toBe('2026-12-09');
  });

  it("is the series' own start, on its clock, where the whole series opened from an occurrence", () => {
    expect(ruleStartDayOf({ ...base, frames: frame(true) })).toBe('2026-07-07');
  });

  it("is the start field's date where no scope frames a rule", () => {
    // A new event, a single without one, "Nur dieser Termin", which shows no
    // repeat field (H14).
    expect(ruleStartDayOf({ ...base, frames: null })).toBe('2026-12-09');
  });

  it("is the start the rule is noted at, on the series' clock, where the fields name no start a frame reads", () => {
    // Read on New York's days, never on the UTC digits (D6).
    expect(ruleStartDayOf({ ...base, frames: { frame: null, noted: OPENED } })).toBe('2026-12-07');
    expect(ruleStartDayOf({ ...base, frames: { frame: null, noted: '2026-12-09T03:30:00.000Z' } })).toBe(
      '2026-12-08',
    );
  });

  it("reads this device's days where the form's kind is not the series'", () => {
    const noted = new Date(2026, 11, 7).toISOString();
    expect(
      ruleStartDayOf({ ...base, frames: { frame: null, noted }, allDay: true, seriesAllDay: false }),
    ).toBe('2026-12-07');
  });
});
