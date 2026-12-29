import { describe, expect, it } from 'vitest';

import contract from '../../crates/cal-core/tests/fixtures/recurrenceSummary.json';
import { repeatText } from '@aperio/shared';
import i18n from '../i18n';

/**
 * A repeat rule in words, row by row through the real door: the core's sentence
 * (`cal_core::recurrence_summary`) in WebAssembly, put into the reader's language as every
 * frontend does it (`shared/say.ts`). The core checks the same rows by itself; what this
 * adds is that both say the same words.
 */

interface Row {
  name: string;
  rrule: string;
  start: string;
  last_day?: string;
  en: string;
  de: string;
}

const rows: Row[] = contract.rows;

const sentence = ({ rrule, start, last_day }: Row, language: 'en' | 'de'): string => {
  const translate = i18n.getFixedT(language);
  const t = (key: string, values?: Record<string, unknown>) => translate(key, values) as string;
  return repeatText({ rrule, start, last_day: last_day ?? null }, { t, language });
};

describe('a repeat rule in words', () => {
  it('covers the shapes a provider writes', () => {
    expect(rows.length).toBeGreaterThanOrEqual(40);
  });

  for (const row of rows) {
    it(`${row.name}: ${row.en || 'no repeat'}`, () => {
      expect(sentence(row, 'en')).toBe(row.en);
      expect(sentence(row, 'de')).toBe(row.de);
    });
  }
});
