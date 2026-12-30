import { describe, expect, it } from 'vitest';

import { de, en, flat, inOneLanguage, unknownTexts } from './testing/texts';

const placeholders = (text: string) =>
  [...text.matchAll(/\{\{\s*(\w+)\s*\}\}/g)].map((m) => m[1]).sort();

describe('the texts', () => {
  it('are there in both languages', () => {
    expect(inOneLanguage(de, en)).toEqual([]);
  });

  it('give the zone words the same placeholders', () => {
    const zoneWords = ['dialogs.event.zone.', 'dialogs.seriesTimeZone.', 'dialogs.zoneIntoCalendar.'];
    const english = flat(en);
    const differing = [...flat(de)]
      .filter(([key]) => zoneWords.some((prefix) => key.startsWith(prefix)))
      .filter(([key, text]) => {
        const other = english.get(key);
        return other !== undefined && `${placeholders(text)}` !== `${placeholders(other)}`;
      });
    expect(differing).toEqual([]);
  });

  it('hold each that is named here', () => {
    expect(unknownTexts(__dirname)).toEqual([]);
  });
});
