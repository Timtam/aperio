import { describe, expect, it } from 'vitest';

import {
  carvedOccurrenceKeptSentence,
  leftOutSentence,
  movedSentence,
  originalKeptSentence,
} from '@aperio/shared';
import type { LeftOut } from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');
const names: Record<string, string> = { L1: 'Haushalt' };
const nameOf = (id: string) => names[id];

/**
 * A move whose original the provider was too busy to delete (decision 277):
 * the move stands, and the sentence says where the original still is and that
 * moving it again would make a second copy.
 */
describe('originalKeptSentence', () => {
  it('says nothing when every original went', () => {
    expect(originalKeptSentence([{ title: 'Einkaufen' }], nameOf, de)).toBeNull();
    expect(
      originalKeptSentence([{ title: 'Einkaufen', original_left_in: null }], nameOf, de),
    ).toBeNull();
  });

  it('names the one original and the list it stayed in', () => {
    const rows = [{ title: 'Einkaufen', original_left_in: 'L1' }, { title: 'Milch' }];
    expect(originalKeptSentence(rows, nameOf, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Lösche es dort selbst; verschiebe es nicht noch einmal.',
    );
    expect(originalKeptSentence(rows, nameOf, en)).toBe(
      '"Einkaufen" was moved, but its original in "Haushalt" could not be removed because the provider is busy right now. Delete it there yourself; do not move it again.',
    );
  });

  it('names every original that stayed, a subtask among them', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: 'L1' },
      { title: 'Milch', original_left_in: 'L1' },
      { title: 'Brot', original_left_in: 'L1' },
    ];
    expect(originalKeptSentence(rows, nameOf, de)).toBe(
      'Verschoben, aber diese Originale in „Haushalt“ ließen sich nicht entfernen, weil der Anbieter gerade ausgelastet ist: „Einkaufen“, „Milch“ und „Brot“. Lösche sie dort selbst; verschiebe sie nicht noch einmal.',
    );
  });

  it('falls back to the id of a list it cannot name', () => {
    expect(
      originalKeptSentence([{ title: 'Einkaufen', original_left_in: 'L9' }], nameOf, en),
    ).toContain('"L9"');
  });
});

describe('carvedOccurrenceKeptSentence', () => {
  const calendarName = (id: string) => ({ work: 'Arbeit', home: 'Privat' })[id];
  it('says a carve-out kept in its own calendar as an edit, not a move', () => {
    expect(carvedOccurrenceKeptSentence('Planung', 'work', 'work', calendarName, de)).toBe(
      '„Planung“ ist als eigener Termin gespeichert, aber der Termin der Serie in „Arbeit“ ließ sich nicht auslassen, weil der Anbieter gerade ausgelastet ist. Lösche diesen Termin der Serie dort selbst; speichere nicht noch einmal.',
    );
  });

  it('says one saved to another calendar as a move whose original stayed', () => {
    expect(carvedOccurrenceKeptSentence('Planung', 'work', 'home', calendarName, de)).toContain(
      'wurde verschoben, aber das Original in „Arbeit“',
    );
  });
});

/**
 * A move whose copy stood without some of its parts — the people, the
 * section — finishes all the same, and the original goes (Toni, 2026-12-16).
 * The sentence names what is missing and why, so it can be set again.
 */
describe('leftOutSentence', () => {
  const people: LeftOut = {
    part: 'assignees',
    code: 'network',
    message: 'partly-saved: assignees',
  };
  const section: LeftOut = { part: 'section', code: 'network', message: 'partly-saved: move' };

  it('says nothing when every copy is whole', () => {
    expect(leftOutSentence([{ title: 'Einkaufen' }], de)).toBeNull();
    expect(leftOutSentence([{ title: 'Einkaufen', left_out: [] }], de)).toBeNull();
  });

  it('names the parts one copy is without and why', () => {
    const rows = [{ title: 'Einkaufen', left_out: [people, section] }, { title: 'Milch' }];
    expect(leftOutSentence(rows, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Personen und den Abschnitt: der Anbieter ist gerade ausgelastet. Setze das im Editor erneut.',
    );
    expect(leftOutSentence(rows, en)).toBe(
      '"Einkaufen" was moved, but without its people and its section: the provider is busy right now. Set that again in the editor.',
    );
  });

  it('names each copy that is short, a subtask among them', () => {
    const rows = [
      { title: 'Einkaufen', left_out: [people] },
      { title: 'Milch', left_out: [{ ...section, part: 'parent' as const }] },
    ];
    expect(leftOutSentence(rows, de)).toBe(
      'Verschoben, aber nicht vollständig: „Einkaufen“ ohne die Personen und „Milch“ ohne die übergeordnete Aufgabe. Grund: der Anbieter ist gerade ausgelastet. Setze das im Editor erneut.',
    );
  });

  it('says a failure that was not a busy provider as any write error', () => {
    const lost: LeftOut = { part: 'status', code: 'network', message: 'status: reset' };
    const said = leftOutSentence([{ title: 'Einkaufen', left_out: [lost] }], de);
    expect(said).toContain('ohne den Status „erledigt“');
    expect(said).not.toContain('ausgelastet');
  });
});

describe('movedSentence', () => {
  it('says a kept original first, then the parts a copy is without', () => {
    const rows = [
      {
        title: 'Einkaufen',
        original_left_in: 'L1',
        left_out: [{ part: 'assignees' as const, code: 'network', message: 'partly-saved: assignees' }],
      },
    ];
    expect(movedSentence(rows, nameOf, de)).toBe(
      `${originalKeptSentence(rows, nameOf, de)} ${leftOutSentence(rows, de)}`,
    );
  });

  it('says nothing for a whole move', () => {
    expect(movedSentence([{ title: 'Einkaufen' }], nameOf, de)).toBeNull();
  });
});
