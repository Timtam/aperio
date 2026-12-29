import { describe, expect, it } from 'vitest';

import {
  intoCalendarFailureText,
  intoCalendarRefusalOf,
  intoCalendarRefusalText,
  IntoCalendarRefusedError,
  zonesIntoCalendar,
  zonesWrittenInto,
} from '@aperio/shared';
import i18n from '../i18n';

/**
 * A row going into a calendar outside an editor (DESIGN-event-time-zone.md,
 * 3.3): the zones a file's appointment, or a changed occurrence a save brings,
 * takes there, by the editor's rule for a move (the core), and why a calendar
 * refuses it, as the import list says it (K3; `zoneRefusedRows` and
 * `importedCreate`, 3.5).
 */

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');
const NEW_YORK = 'America/New_York';
const BERLIN = 'Europe/Berlin';

const calendar = (time_zones: 'all' | 'none' | string[], end_zone = true) => ({
  time_zones,
  end_zone,
  occurrence_zone: false,
  clears_zone: true,
});

/** A timed row with these zones, as a copy would write it. */
const row = (tzid: string | null, end_tzid: string | null, extra: object = {}) => ({
  tzid,
  end_tzid,
  all_day: false,
  recurrence: null,
  ...extra,
});

describe('zonesIntoCalendar', () => {
  it('writes the zones a row carries where the calendar stores them', () => {
    expect(zonesIntoCalendar(row(NEW_YORK, BERLIN), calendar('all'))).toEqual({
      tzid: NEW_YORK,
      end_tzid: BERLIN,
    });
    // A calendar not known reads every default.
    expect(zonesIntoCalendar(row(NEW_YORK, NEW_YORK), null).refusal).toBeUndefined();
  });

  it("refuses a zone the calendar's list lacks, the start before the end (E4, K2)", () => {
    expect(zonesIntoCalendar(row(NEW_YORK, NEW_YORK), calendar([BERLIN])).refusal).toEqual({
      reason: 'not_storable',
      edge: 'start',
      zone: NEW_YORK,
    });
    expect(zonesIntoCalendar(row(BERLIN, NEW_YORK), calendar([BERLIN])).refusal).toEqual({
      reason: 'not_storable',
      edge: 'end',
      zone: NEW_YORK,
    });
  });

  it('refuses an end on another clock where the calendar keeps none of its own (T4)', () => {
    expect(zonesIntoCalendar(row(BERLIN, NEW_YORK), calendar('all', false)).refusal).toEqual({
      reason: 'end_zone',
    });
    expect(zonesIntoCalendar(row(BERLIN, BERLIN), calendar('all', false)).refusal).toBeUndefined();
  });

  it('takes a row with times without zones into a calendar that stores none (K7)', () => {
    const series = row(NEW_YORK, NEW_YORK, { recurrence: { rrule: 'FREQ=WEEKLY' } });
    expect(zonesIntoCalendar(series, calendar('none'))).toEqual({ tzid: null, end_tzid: null });
  });

  it('never refuses an all-day row, which keeps the zones it carries (46a, 47a)', () => {
    expect(zonesIntoCalendar(row(NEW_YORK, NEW_YORK, { all_day: true }), calendar([BERLIN]))).toEqual({
      tzid: NEW_YORK,
      end_tzid: NEW_YORK,
    });
  });

  it('keeps a marked row without zones without them (H4)', () => {
    expect(zonesIntoCalendar(row(null, null, { zones_read_only: true }), calendar([BERLIN]))).toEqual({
      tzid: null,
      end_tzid: null,
    });
  });
});

describe('intoCalendarRefusalText', () => {
  const notStorable = { reason: 'not_storable', edge: 'start', zone: NEW_YORK } as const;
  const endZone = { reason: 'end_zone' } as const;

  it('says nothing where the row fits', () => {
    expect(intoCalendarRefusalText(undefined, de)).toBeNull();
  });

  it('is the part of its row in the import list that says why (K3)', () => {
    expect(intoCalendarRefusalText(notStorable, de)).toBe(
      'Zeitzone New York kann dieser Kalender nicht speichern',
    );
    expect(intoCalendarRefusalText(notStorable, en)).toBe(
      'this calendar cannot store the time zone New York',
    );
    expect(intoCalendarRefusalText(endZone, de)).toBe(
      'ein Ende in einer anderen Zeitzone als der Beginn kann dieser Kalender nicht speichern',
    );
    expect(intoCalendarRefusalText(endZone, en)).toBe(
      "this calendar cannot store an end in a different time zone from the start's",
    );
  });

  it('throws for a refusal the core never gives a row going into a calendar', () => {
    const never = [
      { reason: 'keeps_zone', edge: 'start' },
      { reason: 'unusable', zone: NEW_YORK },
    ] as const;
    for (const refusal of never) {
      expect(() => intoCalendarRefusalText(refusal, de)).toThrow();
    }
  });
});

describe('zonesWrittenInto and intoCalendarRefusalOf (3.4)', () => {
  it("writes the core's zones, and throws the refusal before anything is written", () => {
    expect(zonesWrittenInto(row(NEW_YORK, BERLIN), calendar('all'))).toEqual({ tzid: NEW_YORK, end_tzid: BERLIN });
    expect(zonesWrittenInto(row(NEW_YORK, NEW_YORK), calendar('none'))).toEqual({ tzid: null, end_tzid: null });
    let thrown: unknown;
    try {
      zonesWrittenInto(row(NEW_YORK, NEW_YORK), calendar([BERLIN]));
    } catch (err) {
      thrown = err;
    }
    expect(thrown).toBeInstanceOf(IntoCalendarRefusedError);
    expect((thrown as IntoCalendarRefusedError).refusal).toEqual({
      reason: 'not_storable',
      edge: 'start',
      zone: NEW_YORK,
    });
    expect(intoCalendarFailureText(thrown, de)).toBe(
      'Zeitzone New York kann dieser Kalender nicht speichern',
    );
    expect(intoCalendarFailureText(new Error('other'), de)).toBeNull();
  });

  it('judges one occurrence as the single it becomes, on the zones it stood on', () => {
    // A series' occurrence: judged without its rule.
    const occurrence = row(NEW_YORK, BERLIN, { recurrence: { rrule: 'FREQ=DAILY' } });
    expect(intoCalendarRefusalOf(occurrence, calendar('all', false))).toEqual({ reason: 'end_zone' });
    expect(intoCalendarRefusalOf(occurrence, calendar('all', false), true)).toEqual({ reason: 'end_zone' });
    expect(zonesWrittenInto(occurrence, calendar('all'), true)).toEqual({ tzid: NEW_YORK, end_tzid: BERLIN });
    // An all-day occurrence goes without zones and is never refused.
    const allDay = row(NEW_YORK, NEW_YORK, { all_day: true, recurrence: { rrule: 'FREQ=DAILY' } });
    expect(intoCalendarRefusalOf(allDay, calendar([BERLIN]), true)).toBeUndefined();
    expect(zonesWrittenInto(allDay, calendar([BERLIN]), true)).toEqual({ tzid: null, end_tzid: null });
  });

  it('reads an unknown calendar, or one without zone facts, as every default', () => {
    expect(intoCalendarRefusalOf(row(NEW_YORK, BERLIN), null)).toBeUndefined();
    expect(intoCalendarRefusalOf(row(NEW_YORK, BERLIN), {})).toBeUndefined();
    expect(intoCalendarRefusalOf(row(NEW_YORK, BERLIN), { end_zone: false })).toEqual({ reason: 'end_zone' });
  });
});
