import { describe, expect, it } from 'vitest';

import { editorWords, waitingWords } from '@aperio/shared';
import type { EditorSaved, Task, TaskSaved } from '@aperio/shared';

import i18n from '../i18n';
import { coreError, Facts } from '../testing/coreErrors';
import { aTask } from '../testing/pendingChanges';
import { subtasksStopped, taskStands } from '../testing/taskEdit';
import { familyStopped } from '../testing/taskFamily';
import { written } from '../testing/taskStatus';

/**
 * What a task's editor does once its one save is through, on both surfaces:
 * it closes with a word, stays open where nothing was saved, and shows a
 * notice in place of the form where saving again would write something twice
 * (decisions 273 and 277).
 */

const t = i18n.getFixedT('de');
const { editorSaved } = editorWords(
  waitingWords(async () => ({ list: { accounts: [], changes: [] }, accounts: [] })),
);

const ROOT = aTask({ id: 'root', title: 'Umzug' });
const KID = aTask({ id: 'kid', title: 'Kartons', parent_id: 'root' });
const waits = (task: Task): Task => ({ ...task, pending: 'not_sent' });
const BUSY = Facts.busy();
const LOST = Facts.plain('network', 'connection reset');
const FORBIDDEN = Facts.plain('forbidden', 'no access');
const PARTLY = Facts.partlySaved('assignees', FORBIDDEN);

const save = (answer: Promise<TaskSaved>, subtasks: string[] = []): Promise<EditorSaved> =>
  editorSaved(answer, { done: 'DONE.', subtasks, containerName: () => 'Privat' }, t);
const stands = (more: Partial<TaskSaved> = {}, subtasks: string[] = []) =>
  save(Promise.resolve(taskStands(ROOT, more)), subtasks);
/** What it does, and says. */
const outcome = async (saving: Promise<EditorSaved>) => {
  const saved = await saving;
  return { kind: saved.kind, said: await saved.sentence() };
};

describe('a saved task editor', () => {
  it('closes with its own word where all of it came through', async () => {
    expect(await outcome(stands())).toEqual({ kind: 'done', said: 'DONE.' });
    const all = { followed: written({ saved: [KID] }), subtasks: [KID] };
    expect(await outcome(stands(all, ['Kartons']))).toEqual({ kind: 'done', said: 'DONE.' });
  });

  it('says what waits: the task alone, or how many with it', async () => {
    const alone = await outcome(save(Promise.resolve(taskStands(waits(ROOT)))));
    expect(alone.kind).toBe('done');
    expect(alone.said).toMatch(/^DONE\. Auf diesem Gerät gespeichert\. /);
    const both = await outcome(
      save(Promise.resolve(taskStands(waits(ROOT), { subtasks: [waits(KID)] })), ['Kartons']),
    );
    expect(both.kind).toBe('done');
    expect(both.said).toContain('2 Änderungen');
  });

  it('stays open where nothing of it was saved', async () => {
    const { kind, said } = await outcome(save(Promise.reject(coreError(BUSY)), ['Kartons']));
    expect(kind).toBe('failed');
    expect(said).toContain('ausgelastet');
    // The form keeps the subtask, and saving again creates it.
    expect(said).not.toContain('Kartons');
  });

  it('shows a notice where the task was saved in part, and names the subtasks not made', async () => {
    const { kind, said } = await outcome(
      save(Promise.reject(coreError(PARTLY)), ['Kartons', 'Farbe']),
    );
    expect(kind).toBe('notice');
    expect(said).toMatch(
      /Diese 2 Unteraufgaben wurden nicht angelegt: „Kartons["“] und „Farbe["“]\.$/,
    );
  });

  it('says of a task saved in part what of its family did not follow', async () => {
    const { kind, said } = await outcome(
      stands({ own_failure: PARTLY, followed: written({ failures: [LOST] }) }),
    );
    expect(kind).toBe('notice');
    expect(said).toContain('Nicht jede Aufgabe darüber oder darunter');
    expect(said).not.toContain('DONE.');
  });

  it('says what of the family did not take the status, beside its own word', async () => {
    const { kind, said } = await outcome(stands({ followed: written({ failures: [BUSY] }) }));
    expect(kind).toBe('notice');
    expect(said).toMatch(/^DONE\. Nicht jede Aufgabe darüber oder darunter/);
  });

  it('says where a move into another list stopped, and nothing as done', async () => {
    const rows = [{ from: ROOT.id, task: { ...ROOT, id: 'new', list_id: 'L2' } }];
    const there = familyStopped({ rows, stopped: null }, Facts.partlySaved('subtasks', BUSY), [
      'Kartons',
    ]);
    const { kind, said } = await outcome(stands({ there, others: 1 }));
    expect(kind).toBe('notice');
    expect(said).toContain('Kartons');
    expect(said).not.toContain('DONE.');
    expect(said).toContain('nicht übernommen');
  });

  it('says the statuses were taken where the section stopped after them', async () => {
    const { kind, said } = await outcome(
      stands({
        there: familyStopped(taskStands(ROOT).there, Facts.partlySaved('subtasks', BUSY), ['Kartons']),
        others: 1,
        followed: written({ failures: [LOST] }),
      }),
    );
    expect(kind).toBe('notice');
    expect(said).toContain('Kartons');
    expect(said).toContain('gehört weiter zu');
    expect(said).toContain('Nicht jede Aufgabe darüber oder darunter');
    expect(said).not.toContain('nicht übernommen');
  });
});

describe('new subtasks that did not all follow', () => {
  const again = async (failure: typeof BUSY, ...missing: string[]) => {
    const saved = await stands({ subtasks: [KID], ...subtasksStopped(failure, ...missing) }, [
      'Kartons',
      ...missing,
    ]);
    return {
      kind: saved.kind,
      left: saved.kind === 'again' ? saved.subtasks : null,
      task: saved.kind === 'again' ? saved.task.id : null,
      said: await saved.sentence(),
    };
  };

  it('keeps the editor open on the task as it stands, with those left', async () => {
    const { said, ...rest } = await again(FORBIDDEN, 'Farbe', 'Pinsel');
    expect(rest).toEqual({ kind: 'again', task: 'root', left: ['Farbe', 'Pinsel'] });
    expect(said).toContain('„Umzug“ wurde angelegt, die Unteraufgaben');
    expect(said).toContain('Du bearbeitest jetzt die angelegte Aufgabe');
  });

  it('does not create one again that stands in part or may stand', async () => {
    for (const failure of [PARTLY, LOST]) {
      const { left, said } = await again(failure, 'Farbe', 'Pinsel');
      expect(left).toEqual(['Pinsel']);
      expect(said).toContain('Farbe');
    }
  });

  it('closes where none is left, and says to check the last one', async () => {
    for (const failure of [PARTLY, LOST]) {
      const { kind, said } = await again(failure, 'Farbe');
      expect(kind).toBe('notice');
      expect(said).toMatch(/rüfe/);
    }
  });

  it('says to try later where the provider was busy', async () => {
    const { left, said } = await again(BUSY, 'Farbe');
    expect(left).toEqual(['Farbe']);
    expect(said).toContain('später');
  });

  it('says what of the family did not follow either', async () => {
    const saved = await stands(
      { followed: written({ failures: [LOST] }), ...subtasksStopped(FORBIDDEN, 'Farbe') },
      ['Farbe'],
    );
    expect(await saved.sentence()).toContain('Nicht jede Aufgabe darüber oder darunter');
  });
});
