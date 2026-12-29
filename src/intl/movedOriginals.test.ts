import { describe, expect, it } from 'vitest';

import {
  detachedOccurrenceKeptSentence,
  leavesItsSeries,
  originalKeptSentence,
} from '@aperio/shared';
import type { OriginalLeft } from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de');
const calendarName = (id: string) => ({ work: 'Arbeit', home: 'Privat' })[id];
const left = (deletion: OriginalLeft['deletion'], container = 'work') => ({ container, deletion });

/** What becomes of an original that is still there (decision 277). The words themselves are
 *  tested in the core (`cal_core::moved_words`). */

describe('originalKeptSentence', () => {
  const says = (original_left_in: OriginalLeft | null) =>
    originalKeptSentence({ title: 'Planung', original_left_in }, calendarName, de);

  it('names the place it is in, by its id where that has no name', () => {
    expect(says(left('waits'))).toBe(
      '„Planung“ wurde verschoben. Das Original in „Arbeit“ löscht Aperio, sobald das möglich ist. Verschiebe es nicht noch einmal.',
    );
    expect(says(left('busy', 'gone'))).toContain('das Original in „gone“');
  });

  it('is nothing where it is gone', () => {
    expect(says(null)).toBeNull();
    expect(originalKeptSentence({ title: 'Planung' }, calendarName, de)).toBeNull();
  });
});

describe('detachedOccurrenceKeptSentence', () => {
  const says = (calendar_id: string, original_left_in: OriginalLeft | null = null) =>
    detachedOccurrenceKeptSentence(
      { title: 'Planung', calendar_id, original_left_in },
      calendarName,
      de,
    );

  it('is an edit in the calendar of its series, and a move to another', () => {
    expect(says('work', left('waits'))).toBe(
      '„Planung“ ist als eigener Termin gespeichert. Der Termin der Serie in „Arbeit“ ist noch da; Aperio löscht ihn, sobald das möglich ist. Speichere nicht noch einmal.',
    );
    expect(says('home', left('waits'))).toContain('„Planung“ wurde verschoben.');
  });

  it('is nothing where the series skips it', () => {
    expect(says('work')).toBeNull();
    expect(says('home')).toBeNull();
  });
});

describe('a detached occurrence', () => {
  it('has left its series only once its place in it is gone', () => {
    expect(leavesItsSeries({})).toBe(true);
    // Nothing has reached the provider while the event itself waits.
    expect(leavesItsSeries({ pending: 'not_sent' })).toBe(false);
    for (const why of ['waits', 'refused', 'busy', 'failed'] as const) {
      expect(leavesItsSeries({ original_left_in: left(why) }), why).toBe(false);
    }
  });
});
