import { describe, expect, it } from 'vitest';

import {
  familyCopiedSentence,
  familyMovedSentence,
  tasksThere,
  withFamily,
  type FamilyStopped,
  type FamilyThere,
} from '@aperio/shared';
import type { Task } from '../api/types';
import i18n from '../i18n';
import { Facts } from '../testing/coreErrors';

/** A task goes to another list with its whole family (E13). The core moves and
 *  copies it (`host_core::task_family`); what both devices say of it is here. */

const de = i18n.getFixedT('de');
const nameOf = (id: string) => ({ L1: 'Haushalt', L2: 'Arbeit' })[id];

/** `titles` in the target, the first one with `more`. */
const there = (
  titles: string[],
  more: Partial<Task> = {},
  stopped: Partial<FamilyStopped> | null = null,
): FamilyThere => ({
  rows: titles.map((title, i) => ({
    from: title,
    task: { id: `${title}-new`, list_id: 'L2', title, ...(i === 0 ? more : {}) } as Task,
  })),
  stopped: stopped && {
    failure: Facts.partlySaved('subtasks', Facts.busy()),
    missing: ['Milch'],
    detached: false,
    ...stopped,
  },
});
const kept = { original_left_in: { container: 'L1', deletion: 'busy' as const } };

describe('the rows a family is planned with', () => {
  const task = (id: string, more: Partial<Task> = {}) => ({ id, title: id, ...more }) as Task;

  it('has a subtask once, by the id its provider gave it meanwhile', () => {
    const rows = [task('trip'), task('own-1', { title: 'pack' })];
    const family = [task('t-9', { title: 'pack', was: 'own-1' }), task('book')];
    expect(withFamily(rows, family).map((row) => row.id)).toEqual(['trip', 't-9', 'book']);
  });
});

describe('what the move of a family says', () => {
  it('has the tasks that stand in the target, the task itself first', () => {
    expect(tasksThere(there(['Paket', 'Milch'])).map((row) => row.id)).toEqual([
      'Paket-new',
      'Milch-new',
    ]);
  });

  it('is nothing beyond "moved" where all of it went', () => {
    expect(familyMovedSentence(there(['Paket', 'Milch']), nameOf, de)).toBeNull();
  });

  it('names an original that stayed', () => {
    expect(familyMovedSentence(there(['Paket', 'Milch'], kept), nameOf, de)).toBe(
      '„Paket“ wurde verschoben, aber das Original in „Haushalt“ ließ sich nicht entfernen, weil der Anbieter gerade ausgelastet ist. Lösche es dort selbst; verschiebe es nicht noch einmal.',
    );
  });

  it('names the subtasks that did not go, and what to do about them', () => {
    const said = familyMovedSentence(there(['Paket'], kept, {}), nameOf, de);
    expect(said).toContain('„Paket“ wurde verschoben, aber ohne die Unteraufgabe „Milch“, weil');
    expect(said).toContain('lösche erst danach in „Haushalt“ das Original');
    // Once: neither for the original nor as the reason after it.
    expect(said?.match(/ausgelastet/g)).toHaveLength(1);
  });

  it('gives no such advice where one of them lost its parent already', () => {
    const said = familyMovedSentence(there(['Paket'], kept, { detached: true }), nameOf, de);
    expect(said).not.toContain('Unteraufgabe „Milch“');
    expect(said).toContain('Verschiebe es nicht noch einmal.');
  });
});

describe('what the copy of a family says', () => {
  it('is nothing beyond "copied" where all of it stands there', () => {
    expect(familyCopiedSentence(there(['Paket', 'Milch']), de)).toBeNull();
  });

  it('is that it stands only in part where it stopped at a subtask', () => {
    const said = familyCopiedSentence(there(['Paket'], {}, {}), de);
    expect(said).toContain('nur zum Teil gespeichert');
    // A copy leaves every original where it is.
    expect(said).not.toContain('Original');
  });
});
