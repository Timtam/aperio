import { describe, expect, it } from 'vitest';

import {
  pendingEditorNote,
  pendingGlyph,
  type PendingMark,
  pendingSuffix,
  settingsBadge,
} from '@aperio/shared';
import i18n from '../i18n';

/** How an item with a pending change is marked (`shared/pendingChanges.ts`), in German as
 *  both devices say it. The words of the list are the host's (`host_core::pending_words`). */

const t = (key: string, values?: Record<string, unknown>) =>
  i18n.t(key, { ...values, lng: 'de' }) as string;

describe('a task, contact or event with a pending change', () => {
  it('says so after its name, and shows a mark', () => {
    const marks: [PendingMark, string, string][] = [
      ['not_sent', ', noch nicht gesendet', '⇡'],
      ['unconfirmed', ', noch nicht bestätigt', '⇡'],
      ['deleting', ', wird gelöscht', '✕'],
      ['question', ', wartet auf deine Entscheidung', '?'],
      ['deletion_question', ', Löschung wartet auf deine Entscheidung', '?'],
      ['not_saved', ', Speichern fehlgeschlagen', '!'],
    ];
    for (const [pending, said, seen] of marks) {
      expect(pendingSuffix(t, { pending })).toBe(said);
      expect(pendingGlyph({ pending })).toBe(seen);
    }
    expect(pendingSuffix(t, {})).toBe('');
    expect(pendingGlyph({ pending: null })).toBeNull();
  });

  it('says it in a sentence in its editor', () => {
    expect(pendingEditorNote(t, { pending: 'not_sent' }, 'task')).toBe(
      'Deine letzte Änderung an dieser Aufgabe ist noch nicht beim Anbieter angekommen. ' +
        'Hier siehst du sie schon.',
    );
    const marks = ['not_sent', 'unconfirmed', 'deleting', 'question', 'deletion_question'] as const;
    for (const pending of [...marks, 'not_saved'] as const) {
      expect(pendingEditorNote(t, { pending }, 'task')).toMatch(/Aufgabe.*\.$/);
      expect(pendingEditorNote(t, { pending }, 'contact')).toMatch(/Kontakt.*\.$/);
      expect(pendingEditorNote(t, { pending }, 'event')).toMatch(/Termin.*\.$/);
    }
    expect(pendingEditorNote(t, { pending: null }, 'task')).toBeNull();
  });
});

it('marks the settings where something needs you or failed', () => {
  expect(settingsBadge(undefined, 0)).toBeUndefined();
  expect(settingsBadge(undefined, 1)).toBe('1');
  expect(settingsBadge(2, 1)).toBe('3');
  // The device sync does not work at all: that outweighs a number.
  expect(settingsBadge('!', 1)).toBe('!');
});
