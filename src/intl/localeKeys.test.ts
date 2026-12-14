import { describe, expect, it } from 'vitest';

import de from '../../locales/de/translation.json';
import en from '../../locales/en/translation.json';

/**
 * German and English carry the same keys. Both apps fall back to English for
 * a key German lacks (`fallbackLng`), so a German key forgotten would be
 * heard in English without a word; this says it instead. The zone words
 * (`dialogs.event.zone`, `dialogs.seriesTimeZone`) also take the same
 * placeholders in both.
 */

type Tree = { [key: string]: string | Tree };

function flat(tree: Tree, prefix = ''): Map<string, string> {
  const out = new Map<string, string>();
  for (const [key, value] of Object.entries(tree)) {
    const path = prefix === '' ? key : `${prefix}.${key}`;
    if (typeof value === 'string') out.set(path, value);
    else for (const [inner, text] of flat(value, path)) out.set(inner, text);
  }
  return out;
}

const placeholders = (text: string) => [...text.matchAll(/\{\{\s*(\w+)\s*\}\}/g)].map((m) => m[1]).sort();

describe('the locales', () => {
  const german = flat(de as Tree);
  const english = flat(en as Tree);

  it('carry the same keys', () => {
    const onlyGerman = [...german.keys()].filter((key) => !english.has(key));
    const onlyEnglish = [...english.keys()].filter((key) => !german.has(key));
    expect({ onlyGerman, onlyEnglish }).toEqual({ onlyGerman: [], onlyEnglish: [] });
  });

  it('give the zone words the same placeholders', () => {
    const differing: string[] = [];
    for (const [key, text] of german) {
      if (!['dialogs.event.zone.', 'dialogs.seriesTimeZone.', 'dialogs.zoneIntoCalendar.'].some((prefix) => key.startsWith(prefix))) continue;
      const other = english.get(key);
      if (other !== undefined && placeholders(text).join() !== placeholders(other).join()) differing.push(key);
    }
    expect(differing).toEqual([]);
  });
});
