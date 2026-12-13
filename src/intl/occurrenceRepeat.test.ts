import { describe, expect, it } from 'vitest';

import {
  occurrenceRepeatLine,
  repeatLeftBehind,
  scopeSwitchAnnouncement,
  type OccurrenceRepeatRow,
} from '../../shared/occurrenceRepeat';
import i18n from '../i18n';

// The repeat under "Nur diesen Termin" (DESIGN-event-time-zone.md, H14,
// H17-H19): the line both editors show, and what a switch there says.

type Translate = (key: string, values?: Record<string, unknown>) => string;
const de = i18n.getFixedT('de') as unknown as Translate;
const en = i18n.getFixedT('en') as unknown as Translate;
const inGerman = { t: de, language: 'de' };
const WAY_OUT = 'Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.';

/** An occurrence of a weekly series on New York's clock, as a view expands
 *  it: its row carries the series' rule, zone and kind. */
const OCCURRENCE: OccurrenceRepeatRow = {
  id: 'ev-ny@2026-11-25T14:00:00.000Z',
  start: '2026-11-25T14:00:00.000Z',
  end: '2026-11-25T15:00:00.000Z',
  all_day: false,
  recurrence: { rrule: 'FREQ=WEEKLY;BYDAY=WE;UNTIL=20261231T045959Z', exceptions: [] },
  tzid: 'America/New_York',
};

const withRule = (rrule: string | null, row: OccurrenceRepeatRow = OCCURRENCE): OccurrenceRepeatRow => ({
  ...row,
  recurrence: rrule === null ? null : { rrule, exceptions: [] },
});

describe('occurrenceRepeatLine → the line under "Nur diesen Termin"', () => {
  it("says the series' rule, its last day on the series' clock, and where to change it (H14, H19)", () => {
    expect(occurrenceRepeatLine(OCCURRENCE, inGerman)).toBe(
      `jeden Mittwoch, letzter Termin am 30. Dezember 2026. ${WAY_OUT}`,
    );
  });

  it('reads the last day on the series\' clock, not this device\'s', () => {
    // Daily 19:30 New York through 10 November there: 11 November in
    // Berlin, and in UTC.
    const daily = withRule('FREQ=DAILY;UNTIL=20261110T235959Z', {
      ...OCCURRENCE,
      start: '2026-11-05T00:30:00.000Z',
      end: '2026-11-05T01:30:00.000Z',
    });
    expect(occurrenceRepeatLine(daily, inGerman)).toBe(
      `jeden Tag, letzter Termin am 10. November 2026. ${WAY_OUT}`,
    );
  });

  it('ends on the period a German day of the month already has', () => {
    const monthly = withRule('FREQ=MONTHLY', {
      ...OCCURRENCE,
      start: '2026-12-02T20:00:00.000Z',
      end: '2026-12-02T21:00:00.000Z',
      tzid: 'Europe/Berlin',
    });
    expect(occurrenceRepeatLine(monthly, inGerman)).toBe(`jeden Monat am 2. ${WAY_OUT}`);
  });

  it('keeps the sentence for a rule Aperio cannot put into words as it is', () => {
    const odd = withRule('FREQ=WEEKLY;BYDAY=WE;BYHOUR=9,15');
    expect(occurrenceRepeatLine(odd, inGerman)).toBe(
      `Wiederholt sich wöchentlich nach einer Regel, die Aperio nicht in Worte fassen kann. ${WAY_OUT}`,
    );
  });

  it('says the weekdays and last day of a series of days', () => {
    // Every Wednesday as days, through 30 December. Its words read the same on
    // either kind; the next test's do not.
    const days = withRule('FREQ=WEEKLY;BYDAY=WE;UNTIL=20261230', {
      ...OCCURRENCE,
      start: '2026-11-25T00:00:00.000Z',
      end: '2026-11-26T00:00:00.000Z',
      all_day: true,
      tzid: null,
    });
    expect(occurrenceRepeatLine(days, inGerman)).toMatch(/^jeden Mittwoch, letzter Termin am 30\. Dezember 2026\. /);
  });

  it('reads the day of the month of a series of days on this device\'s days', () => {
    // Every month as days from 2 December, stored at this device's midnight
    // as all-day days are (48a). Read as a timed series on UTC, the day east
    // of Greenwich would be the 1st.
    const start = new Date(2026, 11, 2);
    const monthly = withRule('FREQ=MONTHLY', {
      ...OCCURRENCE,
      start: start.toISOString(),
      end: new Date(2026, 11, 3).toISOString(),
      all_day: true,
      tzid: null,
    });
    expect(occurrenceRepeatLine(monthly, inGerman)).toBe(`jeden Monat am 2. ${WAY_OUT}`);
  });

  it('says it in English with the words of the scopes there', () => {
    expect(occurrenceRepeatLine(OCCURRENCE, { t: en, language: 'en' })).toMatch(
      / You can change it under “Whole series” or “This and all following”\.$/,
    );
  });

  it('says „Keine“ for a series that no longer repeats, with nothing to change', () => {
    expect(occurrenceRepeatLine(withRule(null), inGerman)).toBe('Keine');
    expect(occurrenceRepeatLine(withRule('  '), inGerman)).toBe('Keine');
  });

  it('shows no line for a row its provider changed: its series is not read for it (H18)', () => {
    const moved: OccurrenceRepeatRow = {
      ...OCCURRENCE,
      id: 'ev-ny::rid::2026-11-25T14:00:00Z',
      recurrence: null,
    };
    expect(occurrenceRepeatLine(moved, inGerman)).toBeNull();
    // Also where such a row carries a rule after all.
    expect(occurrenceRepeatLine({ ...moved, recurrence: OCCURRENCE.recurrence }, inGerman)).toBeNull();
  });
});

describe('repeatLeftBehind → a rule the form carries that the series does not have (H17)', () => {
  it("is none for the series' own rule, written as stored", () => {
    expect(repeatLeftBehind(OCCURRENCE, OCCURRENCE.recurrence!.rrule)).toBe(false);
    expect(repeatLeftBehind(OCCURRENCE, ` ${OCCURRENCE.recurrence!.rrule} `)).toBe(false);
  });

  it('is one for a rule changed under another scope, or switched off', () => {
    expect(repeatLeftBehind(OCCURRENCE, 'FREQ=WEEKLY;BYDAY=WE,FR;UNTIL=20261231T045959Z')).toBe(true);
    expect(repeatLeftBehind(OCCURRENCE, null)).toBe(true);
    expect(repeatLeftBehind(OCCURRENCE, '')).toBe(true);
  });

  it('is one for a rule given to a series that no longer repeats', () => {
    expect(repeatLeftBehind(withRule(null), 'FREQ=DAILY')).toBe(true);
    expect(repeatLeftBehind(withRule(null), null)).toBe(false);
  });

  it('is never one for a row its provider changed: no line names a rule there (H18)', () => {
    const moved: OccurrenceRepeatRow = { ...OCCURRENCE, id: 'ev-ny::rid::2026-11-25T14:00:00Z', recurrence: null };
    expect(repeatLeftBehind(moved, 'FREQ=DAILY')).toBe(false);
  });
});

describe('scopeSwitchAnnouncement → one sentence for a switch of the scope', () => {
  it("joins the zones' sentence and the rule left behind, in that order", () => {
    expect(scopeSwitchAnnouncement('Zeitzone Beginn und Ende: Berlin.', true, de)).toBe(
      'Zeitzone Beginn und Ende: Berlin. Die geänderte Wiederholung gilt hier nicht.',
    );
  });

  it('says either alone, and nothing where neither has anything to say', () => {
    expect(scopeSwitchAnnouncement('Zeitzone Beginn und Ende: Berlin.', false, de)).toBe(
      'Zeitzone Beginn und Ende: Berlin.',
    );
    expect(scopeSwitchAnnouncement(null, true, de)).toBe('Die geänderte Wiederholung gilt hier nicht.');
    expect(scopeSwitchAnnouncement(null, false, de)).toBeNull();
    expect(scopeSwitchAnnouncement('', false, de)).toBeNull();
  });
});
