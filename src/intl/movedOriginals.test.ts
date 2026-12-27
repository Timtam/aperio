import { describe, expect, it } from 'vitest';

import {
  detachedOccurrenceKeptSentence,
  leavesItsSeries,
  leftOutSentence,
  movedSentence,
  moveStoppedSentence,
  originalKeptSentence,
} from '@aperio/shared';
import type {
  FamilyStopped,
  LeftOut,
  MovedRow,
  OriginalLeft,
  WriteError,
} from '@aperio/shared';

import i18n from '../i18n';
import { Facts } from '../testing/coreErrors';

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');
const names: Record<string, string> = { L1: 'Haushalt', L2: 'Arbeit', L3: 'Privat' };
const nameOf = (id: string) => names[id];
const busyIn = (container: string) => ({ container, deletion: 'busy' as const });
type OriginalDeletion = OriginalLeft['deletion'];
const leftIn = (container: string, deletion: OriginalDeletion) => ({ container, deletion });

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
      '„Standup“ wurde verschoben. Das Original in „Haushalt“ löscht Aperio, sobald das möglich ist. Verschiebe es nicht noch einmal.',
    );
    expect(says('refused')).toBe(
      '„Standup“ wurde verschoben, aber der Anbieter hat das Löschen des Originals in „Haushalt“ abgelehnt. Unter „Ausstehende Änderungen“ steht, warum, und du kannst es dort noch einmal versuchen. Verschiebe es nicht noch einmal.',
    );
    expect(says('failed')).toBe(
      '„Standup“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht löschen. Lösche es dort selbst, falls es noch da ist; verschiebe es nicht noch einmal.',
    );
  });

  it('says one sentence for each thing that comes of them, and for each list', () => {
    const row = (title: string, container: string, deletion: OriginalDeletion) => ({
      title,
      original_left_in: leftIn(container, deletion),
    });
    const rows = [
      row('Einkaufen', 'L1', 'waits'),
      row('Milch', 'L2', 'waits'),
      row('Brot', 'L1', 'waits'),
      row('Käse', 'L1', 'refused'),
    ];
    expect(originalKeptSentence(rows, nameOf, de)).toBe(
      [[rows[0], rows[2]], [rows[1]], [rows[3]]]
        .map((of) => originalKeptSentence(of, nameOf, de))
        .join(' '),
    );
    const several = (deletion: OriginalDeletion) =>
      originalKeptSentence([row('Brot', 'L1', deletion), row('Käse', 'L1', deletion)], nameOf, de);
    expect(several('waits')).toBe(
      'Verschoben. Diese Originale in „Haushalt“ löscht Aperio, sobald das möglich ist: „Brot“ und „Käse“. Verschiebe sie nicht noch einmal.',
    );
    for (const deletion of ['kept', 'refused', 'failed'] as const) {
      expect(several(deletion)).toMatch(/„Brot“ und „Käse“.*Verschiebe sie nicht|verschiebe sie/);
    }
  });

  it('falls back to the id of a list it cannot name', () => {
    expect(
      originalKeptSentence([{ title: 'Einkaufen', original_left_in: busyIn('L9') }], nameOf, en),
    ).toContain('"L9"');
  });
});

describe('detachedOccurrenceKeptSentence', () => {
  const calendarName = (id: string) => ({ work: 'Arbeit', home: 'Privat' })[id];
  const said = (calendar_id: string, deletion?: OriginalDeletion) =>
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

  it('says that people stayed with the old list, without advice to set them again', () => {
    const stayed: LeftOut = { part: 'assignees' };
    expect(leftOutSentence([{ title: 'Einkaufen', left_out: [stayed] }], de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die zugewiesenen Personen.',
    );
    const rows = [
      { title: 'Einkaufen', left_out: [stayed] },
      { title: 'Milch', left_out: [stayed] },
    ];
    expect(leftOutSentence(rows, en)).toBe(
      'Moved, but not completely: "Einkaufen" without the people assigned to it and "Milch" without the people assigned to it.',
    );
    // The section can be set again all the same.
    expect(leftOutSentence([{ title: 'Einkaufen', left_out: [stayed, section] }], de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die zugewiesenen Personen und den Abschnitt. Grund: der Anbieter ist gerade ausgelastet. Setze das später im Editor erneut.',
    );
  });

  it('names the parts one copy is without, why, and to set them again later', () => {
    const rows = [{ title: 'Einkaufen', left_out: [people, section] }, { title: 'Milch' }];
    expect(leftOutSentence(rows, de)).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die zugewiesenen Personen und den Abschnitt. Grund: der Anbieter ist gerade ausgelastet. Setze das später im Editor erneut.',
    );
    expect(leftOutSentence(rows, en)).toBe(
      '"Einkaufen" was moved, but without the people assigned to it and its section. Reason: the provider is busy right now. Set that again in the editor later.',
    );
  });

  it('names each copy that is short, and says a subtask without its parent stands on its own', () => {
    const rows = [
      { title: 'Einkaufen', left_out: [people] },
      { title: 'Milch', left_out: [{ part: 'parent' as const, cause: busy }] },
    ];
    expect(leftOutSentence(rows, de)).toBe(
      'Verschoben, aber nicht vollständig: „Einkaufen“ ohne die zugewiesenen Personen und „Milch“ ohne die übergeordnete Aufgabe. Grund: der Anbieter ist gerade ausgelastet. Setze das später im Editor erneut. „Milch“ steht jetzt als eigene Aufgabe in der Liste.',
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
      '„Einkaufen“ wurde verschoben, aber ohne die zugewiesenen Personen und den Abschnitt. Grund: der Abschnitt ist voll, der Anbieter lässt dort keine weitere Aufgabe zu. Schaffe im Abschnitt zuerst Platz, dann setze das später im Editor erneut.',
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
      `${originalKeptSentence(rows, nameOf, de)} Die Kopie steht außerdem ohne die zugewiesenen Personen. Setze das später im Editor erneut.`,
    );
  });

  it('says the busy provider of a copy short of a part beside an original that waits', () => {
    const waits = { title: 'Einkaufen', original_left_in: leftIn('L1', 'waits') };
    const said = movedSentence([{ ...waits, left_out: [people] }], nameOf, de);
    expect(said).toContain('ohne die zugewiesenen Personen. Grund: der Anbieter ist gerade ausgelastet.');
  });

  it('names a subtask short of a part after its parent’s kept original', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: busyIn('L1') },
      { title: 'Milch', left_out: [people] },
    ];
    expect(movedSentence(rows, nameOf, de)).toContain(
      'Lösche es dort selbst; verschiebe es nicht noch einmal. „Milch“ wurde verschoben, aber ohne die zugewiesenen Personen. Setze das später',
    );
  });

  it('says several short copies after a kept original as also not complete', () => {
    const rows = [
      { title: 'Einkaufen', original_left_in: busyIn('L1'), left_out: [people] },
      { title: 'Milch', left_out: [people] },
    ];
    expect(movedSentence(rows, nameOf, de)).toBe(
      `${originalKeptSentence(rows, nameOf, de)} Außerdem nicht vollständig: „Einkaufen“ ohne die zugewiesenen Personen und „Milch“ ohne die zugewiesenen Personen. Setze das später im Editor erneut.`,
    );
    expect(movedSentence(rows, nameOf, en)).toBe(
      `${originalKeptSentence(rows, nameOf, en)} Also not complete: "Einkaufen" without the people assigned to it and "Milch" without the people assigned to it. Set that again in the editor later.`,
    );
  });

  it('says nothing for a whole move', () => {
    expect(movedSentence([{ title: 'Einkaufen' }], nameOf, de)).toBeNull();
  });
});

/**
 * A move that stopped at a subtask after the task itself stood in the target: which
 * subtasks are missing and why, which originals stayed, and what to do about them
 * (TODO B14, Toni 2026-12-17: "Anleitung im Satz").
 */
describe('moveStoppedSentence', () => {
  /** The stop at a subtask whose own create failed with `cause`. */
  const stop = (
    cause: WriteError,
    missing: string[] = ['Milch'],
    deeper = false,
  ): FamilyStopped => ({ failure: Facts.partlySaved('subtasks', cause), missing, deeper });
  const busy = Facts.busy();
  const forbidden = Facts.plain('forbidden', 'HTTP 403');
  const lost = Facts.plain('network', 'reset');
  /** The task in the target, its original left with what is under it. */
  const task: MovedRow = {
    title: 'Einkaufen',
    list_id: 'L2',
    original_left_in: leftIn('L1', 'kept'),
  };
  const says = (
    stopped: FamilyStopped,
    rows: MovedRow[] = [task],
    more: { statusLeft?: boolean; inPlace?: boolean } = {},
    t: typeof de = de,
  ) => moveStoppedSentence(rows, stopped, nameOf, t, more);

  it('says what is missing and why, that the original stayed, and what to do', () => {
    expect(says(stop(busy, ['Milch', 'Brot']))).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Unteraufgaben „Milch“ und „Brot“, denn der Anbieter ist gerade ausgelastet. ' +
        'Das Original von „Einkaufen“ in „Haushalt“ hat Aperio stehen lassen, damit nichts verloren geht, was darunter steht. Verschiebe es nicht noch einmal. ' +
        'Öffne später „Einkaufen“ in „Arbeit“ und lege unter „Unteraufgaben“ neu an, was dort fehlt. ' +
        'Lösche erst danach in „Haushalt“ das Original mit allem, was darunter steht.',
    );
    expect(says(stop(busy, ['Milch']), [task], {}, en)).toBe(
      '"Einkaufen" was moved, but without its subtask "Milch", because the provider is busy right now. ' +
        'Aperio left the original of "Einkaufen" in "Haushalt" where it is, so that nothing under it is lost. Do not move it again. ' +
        'Later, open "Einkaufen" in "Arbeit" and add again under "Subtasks" what is missing there. ' +
        'Only then delete the original in "Haushalt" with everything under it.',
    );
  });

  it('says any other cause as well, and "later" only for a busy provider', () => {
    const said = says(stop(forbidden));
    expect(said).toContain('aber ohne die Unteraufgabe „Milch“, denn ');
    expect(said).not.toContain('ausgelastet');
    expect(said).toContain('Öffne „Einkaufen“ in „Arbeit“ und lege');
  });

  it('never says a subtask is missing whose answer was lost', () => {
    const one = says(stop(lost));
    expect(one).toContain('Ob auch die Unteraufgabe „Milch“ angekommen ist, ist unklar, denn ');
    expect(one).not.toContain('ohne die Unteraufgabe');
    expect(one).not.toContain('danach nicht mehr');
    // Those after it were not sent at all.
    expect(says(stop(lost, ['Milch', 'Brot']))).toContain(
      'Die Unteraufgabe „Brot“ wurde danach nicht mehr verschoben.',
    );
    expect(says(stop(lost, ['Milch', 'Brot', 'Käse']))).toContain(
      'Die Unteraufgaben „Brot“ und „Käse“ wurden danach nicht mehr verschoben.',
    );
  });

  it('says where a subtask of a subtask is added', () => {
    const word = 'Was unter einer anderen Unteraufgabe stand, legst du bei dieser an.';
    expect(says(stop(busy, ['Hafermilch'], true))).toContain(`was dort fehlt. ${word} Lösche`);
    expect(says(stop(busy))).not.toContain(word);
  });

  it('says once that originals were left: that of the task stands for those below it', () => {
    const below = { title: 'Brot', list_id: 'L2', original_left_in: leftIn('L1', 'kept') };
    const said = says(stop(busy), [task, below]);
    expect(said).toBe(says(stop(busy)));
  });

  it('names the original of a subtask that came from another list', () => {
    const below = { title: 'Brot', list_id: 'L2', original_left_in: leftIn('L3', 'kept') };
    const said = says(stop(busy), [task, below]);
    expect(said).toContain('Das Original von „Einkaufen“ in „Haushalt“ hat Aperio stehen lassen');
    expect(said).toContain('Das Original von „Brot“ in „Privat“ hat Aperio stehen lassen');
    expect(said).toMatch(
      /Lösche erst danach in „Haushalt“ und „Privat“ die Originale mit allem, was darunter steht\.$/,
    );
  });

  it('says what comes of the originals that go', () => {
    const waits = (title: string) => ({
      title,
      list_id: 'L2',
      original_left_in: leftIn('L1', 'waits'),
    });
    const said = says(stop(busy), [task, waits('Brot'), waits('Käse')]);
    expect(said).toContain(
      'Verschiebe es nicht noch einmal. Verschoben. Diese Originale in „Haushalt“ löscht Aperio, sobald das möglich ist: „Brot“ und „Käse“. Verschiebe sie nicht noch einmal. Öffne später',
    );
  });

  it('has the old one deleted where no original was left on purpose', () => {
    const said = says(stop(busy), [{ title: 'Einkaufen', list_id: 'L2' }]);
    expect(said).not.toContain('Original');
    expect(said).toMatch(/fehlt\. Steht es danach noch in der alten Liste, lösche es dort\.$/);
  });

  it('has nothing added or deleted where the task stayed itself', () => {
    const row = { title: 'Einkaufen', list_id: 'L1' };
    expect(says(stop(busy), [row], { inPlace: true })).toBe(
      '„Einkaufen“ wurde verschoben, aber ohne die Unteraufgabe „Milch“, denn der Anbieter ist gerade ausgelastet. ' +
        'Was fehlt, gehört weiter zu „Einkaufen“, steht aber noch am alten Platz. Verschiebe es später selbst.',
    );
  });

  it('says a copy short of a part before what to do, and a busy provider once', () => {
    const short = { ...task, left_out: [{ part: 'assignees', cause: busy }] as LeftOut[] };
    const said = says(stop(busy), [short]);
    expect(said).toContain(
      'Verschiebe es nicht noch einmal. Die Kopie steht außerdem ohne die zugewiesenen Personen. Setze das später im Editor erneut. Öffne später',
    );
    expect(said.match(/ausgelastet/g)).toHaveLength(1);
    // Said here, as nothing before it named it.
    expect(says(stop(forbidden), [short]).match(/ausgelastet/g)).toHaveLength(1);
  });

  it('says the status the subtasks did not take, right after why', () => {
    // Its "for the same reason" must not lean on another cause (review round 3).
    const short = {
      title: 'Brot',
      list_id: 'L2',
      left_out: [
        { part: 'section', cause: Facts.refused('section-full', 'vikunja-10004') },
      ] as LeftOut[],
    };
    // The moved subtask missed it as well as the one that did not go.
    expect(says(stop(busy), [task, short], { statusLeft: true })).toContain(
      'ist gerade ausgelastet. Deshalb haben die Unteraufgaben den neuen Status von „Einkaufen“ nicht übernommen. Das Original',
    );
    expect(says(stop(busy), [task], { statusLeft: true }, en)).toContain(
      'For the same reason, the subtask did not take the new status of "Einkaufen".',
    );
    expect(says(stop(busy))).not.toContain('Status');
  });
});
