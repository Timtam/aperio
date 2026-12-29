import { describe, expect, it } from 'vitest';

import { deletionsBackSentence } from '@aperio/shared';
import i18n from '../i18n';

/**
 * The sentence that names deleted occurrences of a series a save brought back
 * (decisions 243-253).
 */

const de = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('de')(key, values as never) as unknown as string;
const en = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('en')(key, values as never) as unknown as string;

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

  it('that Aperio deletes later say so, after those it cannot delete', () => {
    expect(deletionsBackSentence(later('2026-11-16T09:00:00Z'), 'Teamrunde', 'de', de)).toBe(
      '„Teamrunde“ ist gespeichert. Ein gelöschtes Vorkommen hat Exchange dabei zurückgebracht: ' +
        '16. November 2026. Aperio löscht es noch einmal, sobald das geht; bis dahin steht ' +
        'die Löschung unter „Ausstehende Änderungen“.',
    );
    const both = { ...back('2026-11-09T09:00:00Z'), ...later('2026-11-16T09:00:00Z') };
    expect(deletionsBackSentence(both, 'Team', 'en', en)).toBe(
      '"Team" is saved. Exchange brought back one deleted occurrence, and Aperio could not delete it ' +
        'again: November 9, 2026. Please delete it on its own. Exchange brought back one ' +
        'deleted occurrence: November 16, 2026. Aperio deletes it again as soon as it can; ' +
        'until then the deletion is listed under "Pending changes".',
    );
  });

  it('that Aperio asks about first say so: guests hear of them', () => {
    const guest = [{ email: 'mika@example.org' }];
    const told = (send_invitations: boolean, attendees: unknown[]) =>
      deletionsBackSentence(
        { ...later('2026-11-16T09:00:00Z'), send_invitations, attendees },
        'Team',
        'en',
        en,
      );
    expect(told(true, guest)).toBe(
      '"Team" is saved. Exchange brought back one deleted occurrence: November 16, 2026. Aperio ' +
        'deletes it again, but asks you first under "Pending changes", because the guests ' +
        'hear of that.',
    );
    expect(told(false, guest)).toMatch(/as soon as it can/);
    expect(told(true, [])).toMatch(/as soon as it can/);
  });
});
