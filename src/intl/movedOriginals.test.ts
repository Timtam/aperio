import { describe, expect, it } from 'vitest';

import {
  carvedOccurrenceKeptSentence,
  leftOutSentence,
  movedSentence,
  movedThenFailedSentence,
  originalKeptSentence,
  withMovedRows,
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
 * The sentences name what is missing and why, and what to do about it.
 */
describe('leftOutSentence', () => {
  const busy = { code: 'forbidden', message: 'provider-busy: http-429' };
  const people: LeftOut = { part: 'assignees', cause: busy };
  const section: LeftOut = { part: 'section', cause: busy };

  it('says nothing when every copy is whole', () => {
    expect(leftOutSentence([{ title: 'Einkaufen' }], de)).toBeNull();
    expect(leftOutSentence([{ title: 'Einkaufen', left_out: [] }], de)).toBeNull();
  });

  it('names the parts one copy is without, why, and to set them again later', () => {
    const rows = [{ title: 'Einkaufen', left_out: [people, section] }, { title: 'Milch' }];
    expect(leftOutSentence(rows, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Personen und den Abschnitt. Grund: der Anbieter ist gerade ausgelastet. Setze das später im Editor erneut.',
    );
    expect(leftOutSentence(rows, en)).toBe(
      '"Einkaufen" was moved, but without its people and its section. Reason: the provider is busy right now. Set that again in the editor later.',
    );
  });

  it('names each copy that is short, and says a subtask without its parent stands on its own', () => {
    const rows = [
      { title: 'Einkaufen', left_out: [people] },
      { title: 'Milch', left_out: [{ part: 'parent' as const, cause: busy }] },
    ];
    expect(leftOutSentence(rows, de)).toBe(
      'Verschoben, aber nicht vollständig: „Einkaufen“ ohne die Personen und „Milch“ ohne die übergeordnete Aufgabe. Grund: der Anbieter ist gerade ausgelastet. Setze das später im Editor erneut. „Milch“ steht jetzt als eigene Aufgabe in der Liste.',
    );
  });

  it('never asks to set again a parent no editor can set', () => {
    const rows = [
      { title: 'Milch', left_out: [{ part: 'parent' as const, cause: busy }] },
      { title: 'Brot', left_out: [{ part: 'parent' as const, cause: busy }] },
    ];
    const said = leftOutSentence(rows, de);
    expect(said).not.toContain('Editor');
    expect(said).toContain('„Milch“ und „Brot“ stehen jetzt als eigene Aufgaben in der Liste.');
  });

  it('says a failure that was not a busy provider in its own kind, and to set it again now', () => {
    const lost: LeftOut = {
      part: 'status',
      cause: { code: 'forbidden', message: 'project is archived' },
    };
    expect(leftOutSentence([{ title: 'Einkaufen', left_out: [lost] }], de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne den Status „erledigt“. Grund: der Anbieter erlaubt es nicht (project is archived). Setze das im Editor erneut.',
    );
  });

  it('puts off setting again only a part whose own provider was busy', () => {
    // A busy parent link, which no editor sets, says the reason; the section
    // filed elsewhere without an error can be set again now.
    const rows = [
      { title: 'Milch', left_out: [{ part: 'parent' as const, cause: busy }, { part: 'section' as const }] },
    ];
    expect(leftOutSentence(rows, de)).toBe(
      '„Milch“ wurde verschoben, aber ohne die übergeordnete Aufgabe und den Abschnitt. Grund: der Anbieter ist gerade ausgelastet. Setze das im Editor erneut. „Milch“ steht jetzt als eigene Aufgabe in der Liste.',
    );
  });

  it('says a part filed elsewhere without an error without a reason', () => {
    const said = leftOutSentence([{ title: 'Einkaufen', left_out: [{ part: 'section' }] }], de);
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne den Abschnitt. Setze das im Editor erneut.',
    );
  });
});

describe('movedSentence', () => {
  const people: LeftOut = {
    part: 'assignees',
    cause: { code: 'forbidden', message: 'provider-busy: http-429' },
  };

  it('says a copy short of a part after its kept original, without saying the busy provider twice', () => {
    const rows = [{ title: 'Einkaufen', original_left_in: 'L1', left_out: [people] }];
    expect(movedSentence(rows, nameOf, de)).toBe(
      `${originalKeptSentence(rows, nameOf, de)} Die Kopie steht außerdem ohne die Personen. Setze das später im Editor erneut.`,
    );
  });

  it('names a subtask short of a part after its parent’s kept original', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: 'L1' },
      { title: 'Milch', left_out: [people] },
    ];
    expect(movedSentence(rows, nameOf, de)).toContain(
      'Lösche es dort selbst; verschiebe es nicht noch einmal. „Milch“ wurde verschoben, aber ohne die Personen. Setze das später',
    );
  });

  it('says several short copies after a kept original as also not complete', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: 'L1', left_out: [people] },
      { title: 'Milch', left_out: [people] },
    ];
    expect(movedSentence(rows, nameOf, de)).toBe(
      `${originalKeptSentence(rows, nameOf, de)} Außerdem nicht vollständig: „Einkaufen“ ohne die Personen und „Milch“ ohne die Personen. Setze das später im Editor erneut.`,
    );
    expect(movedSentence(rows, nameOf, en)).toBe(
      `${originalKeptSentence(rows, nameOf, en)} Also not complete: "Einkaufen" without its people and "Milch" without its people. Set that again in the editor later.`,
    );
  });

  it('says nothing for a whole move', () => {
    expect(movedSentence([{ title: 'Einkaufen' }], nameOf, de)).toBeNull();
  });

  it('never asks to delete an original that still holds subtasks that did not go', () => {
    const rows = [{ title: 'Einkaufen', original_left_in: 'L1' }];
    const said = movedSentence(rows, nameOf, de, { unfinished: true });
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Verschiebe es nicht noch einmal.',
    );
    expect(
      movedSentence([...rows, { title: 'Milch', original_left_in: 'L1' }], nameOf, en, {
        unfinished: true,
      }),
    ).not.toContain('Delete');
  });
});

/**
 * A move that failed at a subtask after the task itself moved: what the rows
 * that came back need said comes first, then the failure (B14, decision 277).
 */
describe('movedThenFailedSentence', () => {
  it('says the kept original and the missing part before the failure', () => {
    const err = withMovedRows({ code: 'network', message: 'partly-saved: subtasks' }, [
      {
        title: 'Einkaufen',
        original_left_in: 'L1',
        left_out: [
          { part: 'assignees', cause: { code: 'network', message: 'reset' } },
        ],
      },
    ]);
    expect(movedThenFailedSentence(err, 'FAILED.', nameOf, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Verschiebe es nicht noch einmal. Die Kopie steht außerdem ohne die Personen. Grund: die Verbindung zum Anbieter ist gescheitert (reset). Setze das im Editor erneut. FAILED.',
    );
  });

  it('says only the failure when no row came back, or none needs a word', () => {
    expect(movedThenFailedSentence(new Error('x'), 'FAILED.', nameOf, de)).toBe('FAILED.');
    expect(
      movedThenFailedSentence(withMovedRows({ code: 'network', message: 'm' }, [{ title: 'A' }]), 'FAILED.', nameOf, de),
    ).toBe('FAILED.');
  });
});
