import { describe, expect, it } from 'vitest';

import {
  deletionsBackSentence,
  exceptionsLossQuestion,
  withDeletionsBack,
} from '@aperio/shared';
import i18n from '../i18n';

/**
 * The question both editors ask before a save makes Exchange drop occurrences
 * of a series the user changed or deleted on their own, and the sentence that
 * names deleted ones that came back (decisions 243-253).
 */

const de = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('de')(key, values as never) as unknown as string;
const en = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('en')(key, values as never) as unknown as string;

describe('the question', () => {
  it('says what the save rewrites and what that loses, in German and in English', () => {
    expect(exceptionsLossQuestion({ rewrite: 'slot', changed: 2, deleted: 0 }, 'Teamrunde', de)).toEqual({
      title: 'Vorkommen gehen verloren',
      message:
        '„Teamrunde“: Diese Änderung schreibt Beginn und Ende der Serie neu. Exchange verwirft ' +
        'dabei 2 Vorkommen, die einzeln geändert wurden: Sie nehmen wieder die Angaben der Serie ' +
        'an. Trotzdem speichern?',
      confirm: 'Trotzdem speichern',
    });
    expect(
      exceptionsLossQuestion({ rewrite: 'pattern', changed: 1, deleted: 2 }, 'Teamrunde', de).message,
    ).toBe(
      '„Teamrunde“: Diese Änderung schreibt das Muster der Wiederholung neu. Exchange verwirft ' +
        'dabei ein einzeln geändertes Vorkommen und 2 gelöschte Vorkommen: Geänderte nehmen ' +
        'wieder die Angaben der Serie an, gelöschte erscheinen wieder. Trotzdem speichern?',
    );
    expect(
      exceptionsLossQuestion({ rewrite: 'slot', changed: 0, deleted: 1 }, 'Team', en).message,
    ).toBe(
      '"Team": This change writes the series\' start and end again. Exchange then drops one ' +
        'deleted occurrence: it comes back. Save anyway?',
    );
  });
});

describe('deleted occurrences that came back', () => {
  const back = (...deletions_not_restored: string[]) => ({ deletions_not_restored });
  const later = (...deletions_left: string[]) => ({ deletions_left });

  it('are named by their days, and nothing is said when there are none', () => {
    expect(deletionsBackSentence(undefined, 'Teamrunde', 'de', de)).toBeNull();
    expect(deletionsBackSentence(back(), 'Teamrunde', 'de', de)).toBeNull();
    expect(
      deletionsBackSentence(back('2026-11-16T09:00:00Z'), 'Teamrunde', 'de', de),
    ).toBe(
      '„Teamrunde“ ist gespeichert. Ein gelöschtes Vorkommen hat Exchange dabei zurückgebracht, ' +
        'und Aperio konnte es nicht wieder löschen: 16. November 2026. Lösche es bitte einzeln.',
    );
    expect(
      deletionsBackSentence(
        back('2026-11-16T09:00:00Z', '2026-11-23T09:00:00Z'),
        'Teamrunde',
        'de',
        de,
      ),
    ).toMatch(/2 gelöschte Vorkommen .*: 16\. November 2026 und 23\. November 2026\./);
  });

  it('follows what a delete from one occurrence on did, as one announcement', () => {
    const said = '„Teamrunde“ ist ab dem 30. November gelöscht.';
    // Nothing came back: the delete's own sentence, unchanged.
    expect(withDeletionsBack(said, undefined, 'de', de)).toBe(said);
    expect(withDeletionsBack(said, back(), 'de', de)).toBe(said);
    // Something came back: said after it, without "is saved".
    expect(withDeletionsBack(said, back('2026-11-16T09:00:00Z'), 'de', de)).toBe(
      `${said} Ein gelöschtes Vorkommen hat Exchange dabei zurückgebracht, und Aperio ` +
        'konnte es nicht wieder löschen: 16. November 2026. Lösche es bitte einzeln.',
    );
    expect(
      withDeletionsBack(
        'Deleted.',
        back('2026-11-16T09:00:00Z', '2026-11-23T09:00:00Z'),
        'en',
        en,
      ),
    ).toMatch(/^Deleted\. Exchange brought back 2 deleted occurrences, .*one by one\.$/);
  });

  it('that Aperio deletes later say so, after those it cannot delete', () => {
    expect(deletionsBackSentence(later('2026-11-16T09:00:00Z'), 'Teamrunde', 'de', de)).toBe(
      '„Teamrunde“ ist gespeichert. Ein gelöschtes Vorkommen hat Exchange dabei zurückgebracht: ' +
        '16. November 2026. Aperio löscht es noch einmal, sobald das geht; bis dahin steht ' +
        'die Löschung unter „Ausstehende Änderungen“.',
    );
    const both = { ...back('2026-11-09T09:00:00Z'), ...later('2026-11-16T09:00:00Z') };
    expect(withDeletionsBack('Deleted.', both, 'en', en)).toBe(
      'Deleted. Exchange brought back one deleted occurrence, and Aperio could not delete it ' +
        'again: November 9, 2026. Please delete it on its own. Exchange brought back one ' +
        'deleted occurrence: November 16, 2026. Aperio deletes it again as soon as it can; ' +
        'until then the deletion is listed under "Pending changes".',
    );
  });

  it('that Aperio asks about first say so: guests hear of them', () => {
    const guest = [{ email: 'mika@example.org' }];
    const told = (send_invitations: boolean, attendees: unknown[]) =>
      withDeletionsBack(
        'Deleted.',
        { ...later('2026-11-16T09:00:00Z'), send_invitations, attendees },
        'en',
        en,
      );
    expect(told(true, guest)).toBe(
      'Deleted. Exchange brought back one deleted occurrence: November 16, 2026. Aperio ' +
        'deletes it again, but asks you first under "Pending changes", because the guests ' +
        'hear of that.',
    );
    expect(told(false, guest)).toMatch(/as soon as it can/);
    expect(told(true, [])).toMatch(/as soon as it can/);
  });
});
