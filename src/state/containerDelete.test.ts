import { describe, expect, it } from 'vitest';
import { containerDeleteKeys, type DeletedContainer } from '@aperio/shared';

import de from '../../locales/de/translation.json';
import en from '../../locales/en/translation.json';

/** The string a dotted key names in a translation file, or undefined. */
function lookup(file: unknown, key: string): unknown {
  return key.split('.').reduce<unknown>(
    (node, part) => (node as Record<string, unknown> | undefined)?.[part],
    file,
  );
}

// The question before deleting a container (Toni, 2026-11-30: "Kalender
// löschen fragt"): every kind has a title and both messages, in both
// languages, and an account's names the account.
describe('containerDeleteKeys', () => {
  const kinds: DeletedContainer[] = ['tasks', 'calendars', 'contacts'];

  it('names a title and a local message for every kind, in both languages', () => {
    for (const kind of kinds) {
      const keys = containerDeleteKeys(kind);
      for (const key of [keys.title, keys.local]) {
        expect(typeof lookup(de, key), `${kind}: ${key} (de)`).toBe('string');
        expect(typeof lookup(en, key), `${kind}: ${key} (en)`).toBe('string');
      }
      for (const file of [de, en]) {
        expect(lookup(file, keys.local) as string).toContain('{{name}}');
      }
    }
  });

  it("names the account only for an account's task list, the one kind deleted at the source", () => {
    const external = containerDeleteKeys('tasks').external;
    expect(external).not.toBeNull();
    for (const file of [de, en]) {
      expect(lookup(file, external!) as string).toContain('{{account}}');
    }
    // Neither surface offers deleting an account's calendar or contact book
    // (review round 5).
    expect(containerDeleteKeys('calendars').external).toBeNull();
    expect(containerDeleteKeys('contacts').external).toBeNull();
  });

  it('asks about a calendar as a calendar, not as a task list', () => {
    expect(containerDeleteKeys('calendars').title).toBe('dialogs.confirm.deleteCalendarTitle');
    expect(containerDeleteKeys('contacts').title).toBe('dialogs.confirm.deleteContactListTitle');
  });
});
