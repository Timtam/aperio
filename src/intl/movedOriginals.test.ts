import { describe, expect, it } from 'vitest';

import {
  detachedOccurrenceKeptSentence,
  leavesItsSeries,
  leftOutSentence,
  movedSentence,
  movedThenFailedSentence,
  moveStoppedSentence,
  originalKeptSentence,
  stoppedFamily,
  withMovedRows,
} from '@aperio/shared';
import type { LeftOut, OriginalLeft } from '@aperio/shared';

import i18n from '../i18n';
import { Facts, coreError } from '../testing/coreErrors';

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');
const names: Record<string, string> = { L1: 'Haushalt', L2: 'Arbeit' };
const nameOf = (id: string) => names[id];
const busyIn = (container: string) => ({ container, deletion: 'busy' as const });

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
    const rows = [{ title: 'Einkaufen', original_left_in: busyIn('L1') }, { title: 'Milch' }];
    expect(originalKeptSentence(rows, nameOf, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Lösche es dort selbst; verschiebe es nicht noch einmal.',
    );
    expect(originalKeptSentence(rows, nameOf, en)).toBe(
      '"Einkaufen" was moved, but its original in "Haushalt" could not be removed because the provider is busy right now. Delete it there yourself; do not move it again.',
    );
  });

  it('names every original that stayed, a subtask among them', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: busyIn('L1') },
      { title: 'Milch', original_left_in: busyIn('L1') },
      { title: 'Brot', original_left_in: busyIn('L1') },
    ];
    expect(originalKeptSentence(rows, nameOf, de)).toBe(
      'Verschoben, aber diese Originale in „Haushalt“ ließen sich nicht entfernen, weil der Anbieter gerade ausgelastet ist: „Einkaufen“, „Milch“ und „Brot“. Lösche sie dort selbst; verschiebe sie nicht noch einmal.',
    );
  });

  it('says what comes of an original that no busy provider kept', () => {
    const says = (deletion: 'waits' | 'refused' | 'failed') =>
      originalKeptSentence(
        [{ title: 'Standup', original_left_in: { container: 'L1', deletion } }],
        nameOf,
        de,
      );
    expect(says('waits')).toBe(
      '„Standup“ wurde verschoben. Das Original in „Haushalt“ ist noch da; Aperio löscht es, sobald das möglich ist. Verschiebe es nicht noch einmal.',
    );
    expect(says('refused')).toBe(
      '„Standup“ wurde verschoben, aber der Anbieter hat das Löschen des Originals in „Haushalt“ abgelehnt. Unter „Ausstehende Änderungen“ steht, warum, und du kannst es dort noch einmal versuchen. Verschiebe es nicht noch einmal.',
    );
    expect(says('failed')).toBe(
      '„Standup“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht löschen. Lösche es dort selbst, falls es noch da ist; verschiebe es nicht noch einmal.',
    );
  });

  it('falls back to the id of a list it cannot name', () => {
    expect(
      originalKeptSentence([{ title: 'Einkaufen', original_left_in: busyIn('L9') }], nameOf, en),
    ).toContain('"L9"');
  });
});

describe('detachedOccurrenceKeptSentence', () => {
  const calendarName = (id: string) => ({ work: 'Arbeit', home: 'Privat' })[id];
  const said = (calendar_id: string, deletion?: OriginalLeft['deletion']) =>
    detachedOccurrenceKeptSentence(
      {
        title: 'Planung',
        calendar_id,
        original_left_in: deletion ? { container: 'work', deletion } : null,
      },
      calendarName,
      de,
    );

  it('says nothing where the series skips it', () => {
    expect(said('work')).toBeNull();
    expect(said('home')).toBeNull();
  });

  it('says a slot kept in its own calendar as an edit, not a move', () => {
    expect(said('work', 'busy')).toBe(
      '„Planung“ ist als eigener Termin gespeichert, aber der Termin der Serie in „Arbeit“ ließ sich nicht auslassen, weil der Anbieter gerade ausgelastet ist. Lösche diesen Termin der Serie dort selbst; speichere nicht noch einmal.',
    );
    expect(said('work', 'waits')).toBe(
      '„Planung“ ist als eigener Termin gespeichert. Der Termin der Serie in „Arbeit“ ist noch da; Aperio löscht ihn, sobald das möglich ist. Speichere nicht noch einmal.',
    );
    expect(said('work', 'refused')).toContain('Unter „Ausstehende Änderungen“ steht, warum');
    expect(said('work', 'failed')).toContain('Lösche ihn dort selbst, falls er noch da ist');
  });

  it('has left its series only once the slot is gone', () => {
    const leaves = (deletion?: OriginalLeft['deletion']) =>
      leavesItsSeries({
        title: 'Planung',
        original_left_in: deletion ? { container: 'work', deletion } : null,
      });
    expect(leaves()).toBe(true);
    // Nothing has reached the provider while the event itself waits.
    expect(leavesItsSeries({ title: 'Planung', pending: 'not_sent' })).toBe(false);
    const kept = (['waits', 'refused', 'busy', 'failed'] as const).filter((why) => !leaves(why));
    expect(kept).toEqual(['waits', 'refused', 'busy', 'failed']);
  });

  it('says one saved to another calendar as a move whose original stayed', () => {
    expect(said('home', 'busy')).toContain('wurde verschoben, aber das Original in „Arbeit“');
    expect(said('home', 'waits')).toContain('„Planung“ wurde verschoben. Das Original in „Arbeit“');
  });
});

/**
 * A move whose copy stood without some of its parts — the people, the
 * section — finishes all the same, and the original goes (Toni, 2026-12-16).
 * The sentences name what is missing and why, and what to do about it.
 */
describe('leftOutSentence', () => {
  const busy = Facts.busy();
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
      cause: Facts.plain('forbidden', 'project is archived'),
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

  it('says a section that is full as full, never as a changed server state', () => {
    const full: LeftOut = {
      part: 'section',
      cause: Facts.refused('section-full', 'vikunja-10004'),
    };
    const said = leftOutSentence([{ title: 'Einkaufen', left_out: [full] }], de);
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne den Abschnitt. Grund: der Abschnitt ist voll, der Anbieter lässt dort keine weitere Aufgabe zu. Schaffe im Abschnitt zuerst Platz, dann setze das im Editor erneut.',
    );
    expect(said).not.toContain('Stand auf dem Server');
  });

  it('says the full section as the reason when the people failed too, and to make room later', () => {
    // Review round 2: Vikunja files the people before the section, so the
    // people's cause came first and "make room there" pointed at nothing.
    const busy = Facts.busy();
    const full = Facts.refused('section-full', 'vikunja-10004');
    const rows = [
      {
        title: 'Einkaufen',
        left_out: [
          { part: 'assignees', cause: busy },
          { part: 'section', cause: full },
        ] as LeftOut[],
      },
    ];
    expect(leftOutSentence(rows, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Personen und den Abschnitt. Grund: der Abschnitt ist voll, der Anbieter lässt dort keine weitere Aufgabe zu. Schaffe im Abschnitt zuerst Platz, dann setze das später im Editor erneut.',
    );
    // Said even where the busy provider was said already.
    expect(leftOutSentence(rows, de, [], { busySaid: true })).toContain('Grund: der Abschnitt ist voll');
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
    cause: Facts.busy(),
  };

  it('says a copy short of a part after its kept original, without saying the busy provider twice', () => {
    const rows = [{ title: 'Einkaufen', original_left_in: busyIn('L1'), left_out: [people] }];
    expect(movedSentence(rows, nameOf, de)).toBe(
      `${originalKeptSentence(rows, nameOf, de)} Die Kopie steht außerdem ohne die Personen. Setze das später im Editor erneut.`,
    );
  });

  it('names a subtask short of a part after its parent’s kept original', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: busyIn('L1') },
      { title: 'Milch', left_out: [people] },
    ];
    expect(movedSentence(rows, nameOf, de)).toContain(
      'Lösche es dort selbst; verschiebe es nicht noch einmal. „Milch“ wurde verschoben, aber ohne die Personen. Setze das später',
    );
  });

  it('says several short copies after a kept original as also not complete', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: busyIn('L1'), left_out: [people] },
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
    const rows = [{ title: 'Einkaufen', original_left_in: busyIn('L1') }];
    const said = movedSentence(rows, nameOf, de, { unfinished: true });
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Verschiebe es nicht noch einmal.',
    );
    expect(
      movedSentence([...rows, { title: 'Milch', original_left_in: busyIn('L1') }], nameOf, en, {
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
    const err = withMovedRows(coreError(Facts.partlySaved('subtasks', Facts.busy())), [
      {
        title: 'Einkaufen',
        original_left_in: busyIn('L1'),
        left_out: [
          { part: 'assignees', cause: Facts.plain('network', 'reset') },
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

/**
 * A move that a busy provider stopped at the subtasks says busy once, which
 * subtasks did not go, which originals stayed for the same reason, and what to
 * do about the missing ones (TODO B14, Toni 2026-12-17: "Anleitung im Satz").
 */
describe('stoppedFamily: what an editor hands the stop sentence', () => {
  const row = (id: string, parent_id: string | null) => ({ id, title: id, parent_id });

  it('names the subtasks still to go, in their order', () => {
    expect(stoppedFamily([row('Milch', 'T'), row('Brot', 'T')], 'T', false)).toEqual({
      missing: ['Milch', 'Brot'],
      detached: false,
      statusLeft: false,
    });
  });

  it('keeps one under a subtask also still to go where it was', () => {
    expect(
      stoppedFamily([row('Milch', 'T'), row('Hafermilch', 'Milch')], 'T', true),
    ).toMatchObject({ detached: false, statusLeft: true });
  });

  it('marks one whose parent went already', () => {
    // descendantsOf order: Milch went, Brot stopped, Milch's own
    // subtask came after.
    expect(stoppedFamily([row('Brot', 'T'), row('Hafermilch', 'Milch')], 'T', false)).toMatchObject(
      { detached: true },
    );
  });
});

describe('moveStoppedSentence: a busy stop at the subtasks', () => {
  const busyStop = coreError(Facts.partlySaved('subtasks', Facts.busy()));
  const busy = Facts.busy();

  it('names the missing subtasks, the kept original, and to add them again before deleting it', () => {
    const err = withMovedRows(
      busyStop,
      [{ title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') }],
      { missing: ['Milch', 'Brot'] },
    );
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, de);
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Unteraufgaben „Milch“ und „Brot“, weil der Anbieter gerade ausgelastet ist. Auch das Original von „Einkaufen“ in „Haushalt“ ließ sich deshalb nicht entfernen. Verschiebe es nicht noch einmal, sonst steht es zweimal in „Arbeit“. Die fehlenden Unteraufgaben stehen noch unter dem Original von „Einkaufen“. Öffne später „Einkaufen“ in „Arbeit“, lege dort unter „Unteraufgaben“ die fehlenden Unteraufgaben neu an und lösche erst danach in „Haushalt“ das Original mit allem, was darunter steht.',
    );
    expect(movedThenFailedSentence(err, 'FAILED.', nameOf, en)).toBe(
      '"Einkaufen" was moved, but without its subtasks "Milch" and "Brot", because the provider is busy right now. For the same reason, the original of "Einkaufen" in "Haushalt" could not be removed. Do not move it again, or it will be in "Arbeit" twice. The missing subtasks are still under the original of "Einkaufen". Later, open "Einkaufen" in "Arbeit", add the missing subtasks again under "Subtasks", and only then delete the original in "Haushalt" with everything under it.',
    );
    expect(said.match(/ausgelastet/g)).toHaveLength(1);
    expect(said).not.toContain('FAILED.');
    expect(said).not.toContain('nur zum Teil gespeichert');
    expect(said).not.toContain('Lösche es dort selbst');
    expect(said).not.toContain('versuche den Rest');
  });

  it('says one missing subtask in the singular', () => {
    const err = withMovedRows(
      busyStop,
      [{ title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') }],
      { missing: ['Milch'] },
    );
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, de);
    expect(said).toContain('aber ohne die Unteraufgabe „Milch“, weil');
    expect(said).toContain('Die fehlende Unteraufgabe steht noch unter dem Original von „Einkaufen“.');
    expect(said).toContain('lege dort unter „Unteraufgaben“ die fehlende Unteraufgabe neu an und lösche erst danach');
  });

  it('names every original that stayed, the task first', () => {
    const err = withMovedRows(
      busyStop,
      [
        { title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') },
        { title: 'Milch', list_id: 'L2', original_left_in: busyIn('L1') },
      ],
      { missing: ['Brot'] },
    );
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, de);
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Unteraufgabe „Brot“, weil der Anbieter gerade ausgelastet ist. Auch die Originale von „Einkaufen“ und „Milch“ in „Haushalt“ ließen sich deshalb nicht entfernen. Verschiebe sie nicht noch einmal, sonst stehen sie zweimal in „Arbeit“. Die fehlende Unteraufgabe steht noch unter dem Original von „Einkaufen“. Öffne später „Einkaufen“ in „Arbeit“, lege dort unter „Unteraufgaben“ die fehlende Unteraufgabe neu an und lösche erst danach in „Haushalt“ das Original mit allem, was darunter steht.',
    );
  });

  it('says only a subtask kept, and to delete the missing ones at the old list once added again', () => {
    const err = withMovedRows(
      busyStop,
      [
        { title: 'Einkaufen', list_id: 'L2' },
        { title: 'Milch', list_id: 'L2', original_left_in: busyIn('L1') },
      ],
      { missing: ['Brot'] },
    );
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, de);
    expect(said).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Unteraufgabe „Brot“, weil der Anbieter gerade ausgelastet ist. Auch das Original von „Milch“ in „Haushalt“ ließ sich deshalb nicht entfernen. Verschiebe es nicht noch einmal, sonst steht es zweimal in „Arbeit“. Öffne später „Einkaufen“ in „Arbeit“ und lege dort unter „Unteraufgaben“ die fehlende Unteraufgabe neu an. Steht sie danach noch in der alten Liste, lösche sie dort.',
    );
  });

  it('says busy once and the advice when every original went', () => {
    const err = withMovedRows(busyStop, [{ title: 'Einkaufen', list_id: 'L2' }], {
      missing: ['Milch', 'Brot'],
    });
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, en);
    expect(said).toBe(
      '"Einkaufen" was moved, but without its subtasks "Milch" and "Brot", because the provider is busy right now. Later, open "Einkaufen" in "Arbeit" and add the missing subtasks again under "Subtasks". If they are still in the old list then, delete them there.',
    );
  });

  it('says a copy short of a part before the advice, without the busy provider again', () => {
    const err = withMovedRows(
      busyStop,
      [
        {
          title: 'Einkaufen',
          list_id: 'L2',
          original_left_in: busyIn('L1'),
          left_out: [{ part: 'assignees', cause: busy }],
        },
      ],
      { missing: ['Milch'] },
    );
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, de);
    expect(said).toContain(
      'Die fehlende Unteraufgabe steht noch unter dem Original von „Einkaufen“. Die Kopie steht außerdem ohne die Personen. Setze das später im Editor erneut. Öffne später „Einkaufen“ in „Arbeit“',
    );
    expect(said.match(/ausgelastet/g)).toHaveLength(1);
  });

  it('names the copy short of a part by its title when only a subtask original stayed', () => {
    // Review round 1: "Die Kopie …" right after Milch's kept original read
    // as Milch's copy.
    const err = withMovedRows(
      busyStop,
      [
        { title: 'Einkaufen', list_id: 'L2', left_out: [{ part: 'section', cause: busy }] },
        { title: 'Milch', list_id: 'L2', original_left_in: busyIn('L1') },
      ],
      { missing: ['Brot'] },
    );
    const said = movedThenFailedSentence(err, 'FAILED.', nameOf, de);
    expect(said).toContain(
      'Verschiebe es nicht noch einmal, sonst steht es zweimal in „Arbeit“. „Einkaufen“ wurde verschoben, aber ohne den Abschnitt. Setze das später im Editor erneut.',
    );
    expect(said).not.toContain('Die Kopie');
    expect(said.match(/ausgelastet/g)).toHaveLength(1);
  });

  it('says the status the subtasks did not take when there was one to take', () => {
    const rows = [{ title: 'Einkaufen', list_id: 'L2' }];
    const said = moveStoppedSentence(rows, busyStop, 'FAILED.', nameOf, de, {
      missing: ['Milch'],
      statusLeft: true,
    });
    expect(said).toContain(
      'weil der Anbieter gerade ausgelastet ist. Deshalb hat die Unteraufgabe den neuen Status von „Einkaufen“ nicht übernommen. Öffne später',
    );
    expect(
      moveStoppedSentence(rows, busyStop, 'FAILED.', nameOf, en, {
        missing: ['Milch'],
        statusLeft: true,
      }),
    ).toContain('For the same reason, the subtask did not take the new status of "Einkaufen".');
    // Right after the busy stop, never after another cause (review round
    // 3), and counting the moved subtasks too.
    const kept = [
      { title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') },
      {
        title: 'Brot',
        list_id: 'L2',
        left_out: [
          { part: 'section', cause: Facts.refused('section-full', 'vikunja-10004') },
        ] as LeftOut[],
      },
    ];
    const both = moveStoppedSentence(kept, busyStop, 'FAILED.', nameOf, de, {
      missing: ['Milch'],
      statusLeft: true,
    });
    expect(both).toContain(
      'weil der Anbieter gerade ausgelastet ist. Deshalb haben die Unteraufgaben den neuen Status von „Einkaufen“ nicht übernommen. Auch das Original',
    );
    expect(both).not.toMatch(/Platz, dann setze das im Editor erneut\. Deshalb/);
    expect(
      moveStoppedSentence(rows, busyStop, 'FAILED.', nameOf, de, { missing: ['Milch'] }),
    ).not.toContain('Status');
  });

  it('keeps the plain sentence when a subtask still to go lost its parent already', () => {
    // The instructions would put it under the moved task, and its parent's
    // original may be gone (review round 1).
    const rows = [{ title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') }];
    expect(
      moveStoppedSentence(rows, busyStop, 'FAILED.', nameOf, de, {
        missing: ['Brot', 'Hafermilch'],
        detached: true,
      }),
    ).toBe(`${movedSentence(rows, nameOf, de, { unfinished: true })} FAILED.`);
  });

  it('keeps the plain sentence and its reason for a stop that was not a busy provider', () => {
    const err = withMovedRows(
      coreError(Facts.partlySaved('subtasks', Facts.plain('auth', 'Vikunja HTTP 403'))),
      [{ title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') }],
      { missing: ['Milch'] },
    );
    expect(movedThenFailedSentence(err, 'FAILED.', nameOf, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Verschiebe es nicht noch einmal. FAILED.',
    );
  });

  it('keeps the plain sentence when the stop names no missing subtask', () => {
    const rows = [{ title: 'Einkaufen', list_id: 'L2', original_left_in: busyIn('L1') }];
    expect(moveStoppedSentence(rows, busyStop, 'FAILED.', nameOf, de, { missing: [] })).toBe(
      `${movedSentence(rows, nameOf, de)} FAILED.`,
    );
    expect(moveStoppedSentence([], busyStop, 'FAILED.', nameOf, de, { missing: ['Milch'] })).toBe(
      'FAILED.',
    );
  });
});
