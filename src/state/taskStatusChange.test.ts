import { describe, expect, it } from 'vitest';

import {
  installHost,
  isProviderBusy,
  statusPressed,
  subtaskAdded,
  taskDeleted,
} from '@aperio/shared';
import type { StatusChanged, StatusPress, Task } from '@aperio/shared';

import i18n from '../i18n';
import { Facts } from '../testing/coreErrors';
import { hostThat } from '../testing/host';
import { aTask } from '../testing/pendingChanges';
import { statusNotTaken, statusTaken, TASK_GONE, written } from '../testing/taskStatus';
import { waitingHost } from '../testing/waiting';

/**
 * What is said of a status change and of the family that went along, on both
 * surfaces: one that does not fully work is never silent (it once was, in the
 * console alone), and never says that nothing was changed where something of
 * the family may have (decision 277).
 */

const t = i18n.getFixedT('de');
installHost(hostThat(waitingHost));

const ROOT = aTask({ id: 'root', title: 'Umzug' });
const KID = aTask({ id: 'kid', title: 'Kartons', parent_id: 'root', status: 'completed' });
const waiting = (task: Task): Task => ({ ...task, pending: 'not_sent' });
const BUSY = Facts.busy();
const LOST = Facts.plain('network', 'connection reset');
const FORBIDDEN = Facts.plain('forbidden', 'no access');

const press = (answer: StatusChanged): Promise<StatusPress> =>
  statusPressed(Promise.resolve(answer), 'Umzug', () => 'DONE.', t);
const said = async (answer: StatusChanged) => (await press(answer)).sentence();

const FAMILY_NOT_ALL = 'Nicht jede Aufgabe darüber oder darunter';
const NOT_CHANGED = '„Umzug" konnte nicht geändert werden: ';

describe('a pressed status, as said', () => {
  it('names the task, and how many others went along', async () => {
    const alone = await press(statusTaken(ROOT, 'completed'));
    expect(alone).toMatchObject({ status: 'completed', stands: true, failed: false });
    expect(await alone.sentence()).toBe('DONE.');
    expect(await said(statusTaken(ROOT, 'completed', { saved: [KID] }))).toBe(
      'DONE. Eine weitere Aufgabe wurde mit aktualisiert.',
    );
  });

  it('says of a task that had the status already only that it has it', async () => {
    expect(await said({ status: 'completed', others: 0, written: written() })).toBe('DONE.');
  });

  it('counts those that went along where it had the status already itself', async () => {
    const answer = { status: 'completed', others: 1, written: written({ saved: [KID] }) } as const;
    expect(await said(answer)).toBe('DONE. Eine weitere Aufgabe wurde mit aktualisiert.');
  });

  it('says what of it waits', async () => {
    const root = waiting(ROOT);
    const answer = { status: 'completed', others: 0, written: written({ saved: [root] }) } as const;
    expect(await said(answer)).toMatch(/^DONE\. .+/);
  });

  it('says why the task itself did not change, and nothing of it as done', async () => {
    const pressed = await press(statusNotTaken('completed', BUSY));
    expect(pressed).toMatchObject({ stands: false, failed: true });
    const sentence = await pressed.sentence();
    expect(sentence).toContain(NOT_CHANGED);
    expect(sentence).toContain('ausgelastet');
    expect(sentence).not.toContain('DONE.');
  });

  it('says the same of a press the core did not take at all', async () => {
    const pressed = await statusPressed(Promise.reject(BUSY), 'Umzug', () => 'DONE.', t);
    expect(pressed).toMatchObject({ status: null, stands: false, failed: true });
    expect(await pressed.sentence()).toBe(await said(statusNotTaken('completed', BUSY)));
  });

  it('never says nothing was changed where its family changed, or may have', async () => {
    const busy = await said(statusNotTaken('completed', BUSY));
    const followed = await said(statusNotTaken('completed', BUSY, { saved: [KID] }));
    const lost = await said(statusNotTaken('completed', BUSY, { failures: [LOST] }));
    for (const sentence of [followed, lost]) {
      expect(sentence).toContain(NOT_CHANGED);
      expect(sentence).not.toBe(busy);
    }
    expect(followed).toMatch(/zum Teil|teilweise/);
  });

  it('names the refusal, and that a relative may have changed, once its answer was lost (TODO B14)', async () => {
    expect(await said(statusNotTaken('completed', FORBIDDEN, { failures: [LOST] }))).toBe(
      '„Umzug" konnte nicht geändert werden: Diese Änderung ist nicht angekommen, denn der ' +
        'Anbieter erlaubt es nicht (no access). Ob eine andere Aufgabe darüber oder darunter den ' +
        'neuen Status übernommen hat, ist unklar, denn die Verbindung zum Anbieter ist gescheitert ' +
        '(connection reset). Prüfe, was angekommen ist.',
    );
  });

  it('counts what of the family did not follow, and says why and to try later', async () => {
    const pressed = await press(statusTaken(ROOT, 'completed', { failures: [BUSY] }));
    expect(pressed).toMatchObject({ stands: true, failed: true });
    const sentence = await pressed.sentence();
    expect(sentence).not.toMatch(/views\.tasks/);
    expect(sentence).toContain(
      'DONE. 0 von 1 weiteren Aufgaben mit aktualisiert, eine fehlgeschlagen.',
    );
    expect(sentence).toContain('ausgelastet');
    expect(sentence).toMatch(/später noch einmal/);
  });

  it('says a task saved in part with its status as changed', async () => {
    // Vikunja: its fields and its done went out, then the assignees were turned
    // away.
    const pressed = await press(
      statusNotTaken('completed', Facts.partlySaved('assignees', BUSY), { saved: [KID] }),
    );
    expect(pressed).toMatchObject({ stands: true, failed: true });
    expect(await pressed.sentence()).not.toContain(NOT_CHANGED);
    // Not where the status itself was turned away.
    const status = await press(statusNotTaken('completed', Facts.partlySaved('status', BUSY)));
    expect(status.stands).toBe(false);
    expect(await status.sentence()).toContain(NOT_CHANGED);
  });

  it('says then what of the family did not follow, but not one that has the status', async () => {
    const partly = Facts.partlySaved('assignees', BUSY);
    expect(await said(statusNotTaken('completed', partly, { failures: [BUSY] }))).toContain(
      FAMILY_NOT_ALL,
    );
    expect(await said(statusNotTaken('completed', partly, { failures: [partly] }))).not.toContain(
      FAMILY_NOT_ALL,
    );
  });

  it('says what of the family waits after the failure of another', async () => {
    const answer = statusNotTaken('completed', BUSY, { saved: [waiting(KID)] });
    const arrived = statusNotTaken('completed', BUSY, { saved: [KID] });
    const [waits, stands] = [await said(answer), await said(arrived)];
    expect(waits.startsWith(stands)).toBe(true);
    expect(waits.length).toBeGreaterThan(stands.length);
  });
});

describe('a subtask that came or went, as said', () => {
  it('says that it stands, and a task above it that did not follow', async () => {
    const task = aTask({ id: 'new', title: 'Kartons' });
    const plain = await subtaskAdded({ task, above: written() }, t);
    expect(plain).toBe(t('dialogs.task.subtasks.added', { title: 'Kartons' }));
    const behind = await subtaskAdded({ task, above: written({ failures: [BUSY] }) }, t);
    expect(behind).toContain(plain);
    expect(behind).toContain(FAMILY_NOT_ALL);
  });

  it('says that it waits, and the task above it with it', async () => {
    const task = waiting(aTask({ id: 'new', title: 'Kartons' }));
    const one = await subtaskAdded({ task, above: written() }, t);
    const both = await subtaskAdded({ task, above: written({ saved: [waiting(ROOT)] }) }, t);
    expect(both).not.toBe(one);
    expect(both).toContain('2');
  });

  it('says that a task is gone or waits to be, and what became of those above', async () => {
    expect(await taskDeleted(TASK_GONE, 'GONE.', t)).toBe('GONE.');
    const behind = { waits: null, above: written({ failures: [BUSY] }) };
    expect(await taskDeleted(behind, 'GONE.', t)).toContain(`GONE. ${FAMILY_NOT_ALL}`);
    const shown: Task = { ...KID, pending: 'deleting' };
    const waits = await taskDeleted({ waits: shown, above: written() }, 'GONE.', t);
    expect(waits).not.toContain('GONE.');
    expect(waits).toContain('Kartons');
  });
});

it('reads a failure the core hands back like one it rejects with', () => {
  // It comes inside an answer, as the bare object.
  expect(isProviderBusy(BUSY)).toBe(true);
});
