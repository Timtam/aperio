import { describe, expect, it } from 'vitest';

import { intoCalendarRefusalText, zonesIntoCalendar } from '@aperio/shared';
import i18n from '../i18n';

/**
 * A row going into a calendar outside an editor (DESIGN-event-time-zone.md,
 * 3.3): the zones a copy, a move, a duplicate or a file's appointment takes
 * there, by the editor's rule for a move (the core), and why a calendar
 * refuses it, worded for where it is said (K2, K3). No caller yet: 3.4 and
 * 3.5 take it.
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
    expect(intoCalendarRefusalText(undefined, 'copy', de)).toBeNull();
  });

  it('names the zone by its city and the way out where it is said', () => {
    expect(intoCalendarRefusalText(notStorable, 'copy', de)).toBe(
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle einen anderen Kalender oder ändere die Zeitzone im Termin.',
    );
    expect(intoCalendarRefusalText(notStorable, 'duplicate', de)).toBe(
      'Dieser Kalender kann die Zeitzone New York nicht speichern. Ändere die Zeitzone im Termin.',
    );
    expect(intoCalendarRefusalText(notStorable, 'import', de)).toBe(
      'Zeitzone New York kann dieser Kalender nicht speichern.',
    );
    expect(intoCalendarRefusalText(notStorable, 'copy', en)).toBe(
      'This calendar cannot store the time zone New York. Choose another calendar or change the time zone in the event.',
    );
    expect(intoCalendarRefusalText(notStorable, 'duplicate', en)).toBe(
      'This calendar cannot store the time zone New York. Change the time zone in the event.',
    );
    expect(intoCalendarRefusalText(notStorable, 'import', en)).toBe('This calendar cannot store the time zone New York.');
  });

  it('says an end of its own is not kept', () => {
    expect(intoCalendarRefusalText(endZone, 'copy', de)).toBe(
      'Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle einen anderen Kalender oder gib im Termin Beginn und Ende dieselbe Zeitzone.',
    );
    expect(intoCalendarRefusalText(endZone, 'duplicate', de)).toBe(
      'Dieser Kalender behält für das Ende keine eigene Zeitzone. Gib im Termin Beginn und Ende dieselbe Zeitzone.',
    );
    expect(intoCalendarRefusalText(endZone, 'import', de)).toBe(
      'Ein Ende in einer anderen Zeitzone als der Beginn kann dieser Kalender nicht speichern.',
    );
    expect(intoCalendarRefusalText(endZone, 'duplicate', en)).toBe(
      "This calendar keeps no time zone of its own for the end. Give the event's start and end the same time zone.",
    );
    expect(intoCalendarRefusalText(endZone, 'import', en)).toBe(
      "This calendar cannot store an end in a different time zone from the start's.",
    );
  });

  it('throws for a refusal the core never gives a row going into a calendar', () => {
    expect(() => intoCalendarRefusalText({ reason: 'keeps_zone', edge: 'start' }, 'copy', de)).toThrow();
    expect(() => intoCalendarRefusalText({ reason: 'unusable', zone: NEW_YORK }, 'import', de)).toThrow();
  });
});
