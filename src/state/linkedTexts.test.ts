import { describe, expect, it } from 'vitest';

import {
  caretAfter,
  linkedSince,
  NOT_LINKED,
  placeWithLink,
  textWithLink,
  typedForSeries,
} from '@aperio/shared';

/**
 * A meeting is made or removed by a save of its own while the event's editor stands
 * open. What the person typed meanwhile must outlive it (map 10, gap o).
 */

const LINK = 'https://example.webex.com/meet/m-1';
const BLOCK = `Beitreten: ${LINK}\nPasswort: abc`;

describe('placeWithLink', () => {
  it('follows the event where nobody typed', () => {
    expect(placeWithLink('', null, LINK)).toBe(LINK);
    expect(placeWithLink(LINK, LINK, null)).toBe('');
  });

  it('keeps a place typed meanwhile', () => {
    expect(placeWithLink('Raum 3', null, LINK)).toBe('Raum 3');
    expect(placeWithLink('Raum 3', LINK, null)).toBe('Raum 3');
  });
});

describe('textWithLink', () => {
  it('is the text of the event where nobody typed', () => {
    expect(textWithLink('', null, BLOCK)).toBe(BLOCK);
    expect(textWithLink('Agenda', 'Agenda', `Agenda\n\n${BLOCK}`)).toBe(`Agenda\n\n${BLOCK}`);
    expect(textWithLink(`Agenda\n\n${BLOCK}`, `Agenda\n\n${BLOCK}`, 'Agenda')).toBe('Agenda');
  });

  it("puts the meeting's lines under a text typed meanwhile", () => {
    const text = textWithLink('Agenda\nPunkt 1\n', 'Agenda', `Agenda\n\n${BLOCK}`);
    expect(text).toBe(`Agenda\nPunkt 1\n\n${BLOCK}`);
    // Emptied meanwhile: the lines alone.
    expect(textWithLink(' ', 'Agenda', `Agenda\n\n${BLOCK}`)).toBe(BLOCK);
  });

  it('leaves the end of a typed text as it is, for more is to follow it', () => {
    const text = textWithLink('Agenda mit ', 'Agenda', `Agenda\n\n${BLOCK}`);
    expect(text).toBe(`Agenda mit \n\n${BLOCK}`);
  });

  it("takes the meeting's lines out of a text typed meanwhile", () => {
    const typed = `Agenda\nPunkt 1\n\n${BLOCK}\n\nPS`;
    expect(textWithLink(typed, `Agenda\n\n${BLOCK}`, 'Agenda')).toBe('Agenda\nPunkt 1\n\nPS');
    // A line just begun above them stays begun.
    const begun = `Agenda \nPunkt\n\n\n${BLOCK}`;
    expect(textWithLink(begun, `Agenda\n\n${BLOCK}`, 'Agenda')).toBe('Agenda \nPunkt\n');
  });

  it('takes a line out once, however often it was typed', () => {
    const typed = `Passwort: abc\n\n${BLOCK}`;
    expect(textWithLink(typed, `Agenda\n\n${BLOCK}`, 'Agenda')).toBe('Passwort: abc');
  });

  it('leaves a typed text alone where the event had no such lines', () => {
    expect(textWithLink('Agenda\n\n\n\nneu ', 'Agenda', 'Agenda')).toBe('Agenda\n\n\n\nneu ');
  });

  it('reads the line breaks of a provider', () => {
    const before = `Agenda\r\n\r\n${BLOCK.replace('\n', '\r\n')}`;
    expect(textWithLink(`Neu\n\n${BLOCK}`, before, 'Agenda')).toBe('Neu');
  });
});

describe('caretAfter', () => {
  it('stays at its letter when lines come below it', () => {
    expect(caretAfter('Agenda mit ', `Agenda mit \n\n${BLOCK}`, 11)).toBe(11);
    expect(caretAfter('', LINK, 0)).toBe(0);
  });

  it('stays at its letter when lines above it go', () => {
    const before = `Agenda\n\n${BLOCK}\n\nPS heute`;
    const caret = caretAfter(before, 'Agenda\n\nPS heute', before.length - 6);
    expect('Agenda\n\nPS heute'.slice(caret)).toBe(' heute');
  });

  it('goes to the end of the text when it stood in lines that went', () => {
    expect(caretAfter(`Agenda\n\n${BLOCK}`, 'Agenda', 20)).toBe(6);
  });
});

describe('linkedSince', () => {
  const series = {
    id: 'ev-1',
    start: '2026-12-14T09:00:00Z',
    end: '2026-12-14T10:00:00Z',
    recurrence: null,
    location: null,
    description: 'Agenda',
  };
  const shown = { ...series, series_id: 'ev-1', occurrence_start: '2026-12-21T09:00:00Z' };
  const date = { ...series, id: 'ev-1::rid::2026-12-21T09:00:00Z', description: 'Nur heute' };
  const linked = <E extends object>(event: E) => ({ ...event, location: LINK });

  it('shows the link of the series in a date without texts of its own', () => {
    const now = linked(series);
    expect(linkedSince(NOT_LINKED, now, shown, false)).toEqual({ shown: now, series: now });
    expect(linkedSince(NOT_LINKED, now, series, false)).toEqual({ shown: now, series: now });
  });

  it('keeps the link of one date out of its series', () => {
    const now = linked({ ...series, id: date.id });
    expect(linkedSince(NOT_LINKED, now, shown, false)).toEqual({ shown: now, series: null });
    expect(linkedSince(NOT_LINKED, linked(date), date, false)).toEqual({
      shown: linked(date),
      series: null,
    });
  });

  it('takes the link of the series out of both, whichever of them came back', () => {
    const cleared = { ...series, id: date.id };
    expect(linkedSince(NOT_LINKED, cleared, shown, true)).toEqual({
      shown: cleared,
      series: cleared,
    });
  });

  it('leaves a date its own texts when its series is saved', () => {
    const own = linkedSince(NOT_LINKED, linked({ ...series, id: date.id }), shown, false);
    const now = linked(series);
    expect(linkedSince(own, now, shown, false)).toEqual({ shown: own.shown, series: now });
    expect(linkedSince(NOT_LINKED, now, date, false)).toEqual({ shown: null, series: now });
  });
});

describe('typedForSeries', () => {
  const opened = { location: null, description: 'Agenda' };
  const own = { location: LINK, description: `Agenda\n\n${BLOCK}` };
  const typed = { location: LINK, description: `Agenda\nPunkt 1\n\n${BLOCK}` };

  it("leaves one date's link out, and what was typed in", () => {
    expect(typedForSeries(typed, opened, { shown: own, series: null })).toEqual({
      location: '',
      description: 'Agenda\nPunkt 1',
    });
  });

  it('is what was typed where the series has the link', () => {
    expect(typedForSeries(typed, opened, { shown: own, series: own })).toEqual(typed);
    expect(typedForSeries(typed, opened, NOT_LINKED)).toEqual(typed);
  });
});
