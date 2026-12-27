import { describe, expect, it, vi } from 'vitest';

import { waitingWords, type Task, type WaitingFacts } from '@aperio/shared';
import i18n from '../i18n';
import { aChange, aContact, anEvent, aTask } from '../testing/pendingChanges';

/** What an action says once a save of it waits (`shared/taskSave.ts`), in
 *  German as both devices say it. */

const t = i18n.getFixedT('de') as (key: string, values?: Record<string, unknown>) => string;
const SAID = '„Einkaufen“ auf heute verschoben.';

const ACCOUNTS = [
  { id: 'google', display_name: 'Google' },
  { id: 'work', display_name: 'Arbeit' },
];
const task = (over: Partial<Task> = {}): Task =>
  aTask({ id: 't1', list_id: 'l1', pending: 'not_sent', ...over });
const change = (over: Parameters<typeof aChange>[0] = {}) =>
  aChange({ item_id: 't1', list_id: 'l1', account_id: 'google', state: 'waiting', ...over });
const words = (over: Partial<WaitingFacts['list']> = {}) =>
  waitingWords(async () => ({
    list: { accounts: [], changes: [change()], ...over },
    accounts: ACCOUNTS,
  }));
const lane = (over: Partial<WaitingFacts['list']['accounts'][number]>) => ({
  accounts: [{ account_id: 'google', paused: false, hold: null, next_at_ms: null, ...over }],
});

describe('what an action says of a save that waits', () => {
  it('adds nothing where every save arrived, and asks nothing', async () => {
    const read = vi.fn();
    const { withWaiting, deletedOrWaiting } = waitingWords(read);
    expect(await withWaiting(SAID, [task({ pending: null }), null, undefined], t)).toBe(SAID);
    expect(await deletedOrWaiting('Gelöscht.', null, t)).toBe('Gelöscht.');
    expect(read).not.toHaveBeenCalled();
  });

  it('names the account and what the save waits for', async () => {
    const kept = `${SAID} Auf diesem Gerät gespeichert. Aperio schickt es an Google, `;
    const said = (over: Partial<WaitingFacts['list']>) => words(over).withWaiting(SAID, [task()], t);
    expect(await said({})).toBe(`${kept}sobald Google antwortet.`);
    expect(await said(lane({ hold: 'offline' }))).toBe(`${kept}sobald Google antwortet.`);
    expect(await said(lane({ hold: 'sign_in' }))).toBe(
      `${kept}sobald du dich bei Google neu angemeldet hast.`,
    );
    // Stopped by the user goes first: signing in again would not send it.
    expect(await said(lane({ paused: true, hold: 'sign_in' }))).toBe(
      `${kept}sobald du Google fortsetzt.`,
    );
    // It is another account's calendar that a moved series is read in first.
    const split = [change({ since: 'unread', hold: 'sign_in', of_split: true })];
    expect(await said({ changes: split })).toContain('sobald sich die Serie lesen lässt.');
    const unread = [change({ since: 'unread', hold: 'sign_in' })];
    expect(await said({ changes: unread })).toBe(
      `${kept}sobald sich die Serie im alten Kalender lesen lässt.`,
    );
  });

  it('says it without a name where the account is not known', async () => {
    const plain =
      `${SAID} Auf diesem Gerät gespeichert. Aperio schickt es weiter, ` +
      'sobald der Anbieter antwortet.';
    expect(await words({ changes: [] }).withWaiting(SAID, [task()], t)).toBe(plain);
    // A change that is over, or one of the same id in another list, is not
    // what this save waits for.
    const others = [change({ state: 'refused' }), change({ list_id: 'l9' })];
    expect(await words({ changes: others }).withWaiting(SAID, [task()], t)).toBe(plain);
    const unread = waitingWords(() => Promise.reject(new Error('no list')));
    expect(await unread.withWaiting(SAID, [task()], t)).toBe(plain);
  });

  it('counts what waits of an action on several tasks', async () => {
    const saved = [task(), task({ id: 't2' }), task({ id: 't3', pending: null })];
    const changes = [change(), change({ item_id: 't2' })];
    expect(await words({ changes }).withWaiting('3 Aufgaben verschoben.', saved, t)).toBe(
      '3 Aufgaben verschoben. 2 Änderungen sind bisher nur auf diesem Gerät gespeichert. ' +
        'Aperio schickt sie weiter, sobald Google antwortet.',
    );
    // Two accounts: neither is named alone.
    const two = [change(), change({ item_id: 't2', account_id: 'work' })];
    expect(await words({ changes: two }).withWaiting(SAID, saved, t)).toContain(
      'sobald die Anbieter antworten.',
    );
    // One task of a batch still reads as one of several.
    expect(await words().withWaiting(SAID, [task()], t, { many: true })).toContain(
      '1 Änderung ist bisher nur auf diesem Gerät gespeichert.',
    );
  });

  it('counts a task once that one action saved twice', async () => {
    // Moved to another list, and then given another status there.
    const saved = [task(), task({ status: 'completed' })];
    expect(await words().withWaiting(SAID, saved, t, { many: true })).toContain(
      '1 Änderung ist bisher nur auf diesem Gerät gespeichert.',
    );
    // It stood by the second time: nothing of it waits any more.
    const stands = [task(), task({ id: '7', was: 't1', pending: null })];
    expect(await words().withWaiting(SAID, stands, t)).toBe(SAID);
  });

  it('says nothing of a change that failed before', async () => {
    const saved = [task({ pending: 'not_saved' })];
    expect(await words({ changes: [change({ state: 'refused' })] }).withWaiting(SAID, saved, t)).toBe(
      SAID,
    );
  });

  it('never says "saved on this device" of one that went out without a clear answer', async () => {
    const unsure = task({ pending: 'unconfirmed' });
    const said = (over: Parameters<typeof change>[0], many?: boolean) =>
      words({ changes: [change({ unsure: true, ...over })] }).withWaiting(SAID, [unsure], t, { many });
    expect(await said({})).toBe(
      `${SAID} Ob es angekommen ist, ist noch unklar. Aperio sieht nach, sobald Google antwortet.`,
    );
    const partly = { class: 'network', leftover: 'partly-saved', step: 'assignees' } as const;
    expect(await said({ reason: partly })).toBe(
      `${SAID} Bisher ist nur ein Teil gespeichert. Aperio schickt den Rest, ` +
        'sobald Google antwortet.',
    );
    expect(await said({}, true)).toContain('1 Änderung ist noch nicht bestätigt. Aperio sieht nach');
  });

  it('names no reason for all where they wait for different things', async () => {
    const saved = [task(), task({ id: 't2' })];
    const mixed = 'sobald es geht. Worauf sie warten, steht in den Einstellungen';
    const changes = [change(), change({ item_id: 't2', account_id: 'work' })];
    const paused = { ...lane({ paused: true }), changes };
    expect(await words(paused).withWaiting(SAID, saved, t)).toContain(mixed);
    // One of them for you, the other for the provider.
    const asks = [task(), task({ id: 't2', pending: 'question' })];
    expect(await words({ changes }).withWaiting(SAID, asks, t)).toContain(mixed);
  });

  it('sends the reader to the list where a change waits for a decision', async () => {
    expect(await words().withWaiting(SAID, [task({ pending: 'question' })], t)).toBe(
      `${SAID} Auf diesem Gerät gespeichert. Aperio schickt es weiter, ` +
        'sobald du unter „Ausstehende Änderungen“ entschieden hast.',
    );
  });

  it('says that it asks first where somebody gets mail', async () => {
    const event = (id: string, pending: 'not_sent' | 'deleting' | 'question' = 'not_sent') =>
      anEvent({ id, calendar_id: 'cal-1', pending });
    const mails = (over: Parameters<typeof change>[0] = {}) =>
      change({ kind: 'edit_event', item_id: 'e1', list_id: 'cal-1', mails: 'guests', ...over });
    const { withWaiting } = words({ changes: [mails()] });
    expect(await withWaiting('Gespeichert.', [event('e1')], t)).toBe(
      'Gespeichert. Auf diesem Gerät gespeichert. Aperio schickt es an Google, sobald Google ' +
        'antwortet. Bevor Aperio die Änderung sendet, fragt es dich, denn die Teilnehmer ' +
        'bekommen dazu Post.',
    );
    const several = [event('e1'), event('e2')];
    expect(await withWaiting('Verschoben.', several, t)).toMatch(
      / Wo Teilnehmer dazu Post bekommen, fragt Aperio dich vorher\.$/,
    );
    // It asks already: the sentence before says where.
    const asked = words({ changes: [mails({ state: 'question', asks_for_mail: true })] });
    expect(await asked.withWaiting('Gespeichert.', [event('e1', 'question')], t)).toMatch(
      /entschieden hast\.$/,
    );
    const declines = words({ changes: [mails({ kind: 'delete_event', mails: 'organizer' })] });
    expect(await declines.deletedOrWaiting('Weg.', event('e1', 'deleting'), t)).toMatch(
      /^„Zahnarzt“ wird gelöscht, sobald Google antwortet\. Bevor .* deine Absage\.$/,
    );
  });

  it('names what the first of several changes of one task waits for', async () => {
    // The second one waits for the first alone, and says nothing of the sign-in.
    const changes = [change({ hold: 'sign_in' }), change({ behind_another: true })];
    expect(await words({ changes }).withWaiting(SAID, [task()], t)).toContain(
      'sobald du dich bei Google neu angemeldet hast.',
    );
  });

  it('says it of a contact as it does of a task', async () => {
    const changes = [change({ kind: 'delete_contact', item_id: 'contact-1', list_id: 'book-1' })];
    const { withWaiting, deletedOrWaiting } = words({ changes });
    expect(await withWaiting('Gespeichert.', [aContact({ pending: 'not_sent' })], t)).toContain(
      'sobald Google antwortet.',
    );
    const gone = (pending?: 'deleting') => deletedOrWaiting('Weg.', aContact({ pending }), t);
    expect(await gone('deleting')).toBe('„Ada Lovelace“ wird gelöscht, sobald Google antwortet.');
    expect(await gone()).toContain('Du hast „Ada Lovelace“ inzwischen wieder gespeichert.');
  });

  it('says of one occurrence that only this one goes', async () => {
    const id = 'event-1::rid::2026-12-24T08:30:00Z';
    const of = { kind: 'delete_event', item_id: id, list_id: 'cal-1' } as const;
    const { deletedOrWaiting } = words({ changes: [change(of)] });
    const shown = anEvent({ id, title: 'Yoga', pending: 'deleting' });
    expect(await deletedOrWaiting('Weg.', shown, t)).toBe(
      'Dieser Einzeltermin von „Yoga“ wird gelöscht, sobald Google antwortet.',
    );
  });

  it('says of a series cut short what it says of any save that waits', async () => {
    const of = { kind: 'edit_event', item_id: 'event-1', list_id: 'cal-1' } as const;
    const cut = (pending: 'not_sent' | null, back: string[] = []) => ({
      outcome: 'truncated' as const,
      shown: anEvent({ title: 'Yoga', pending, deletions_not_restored: back }),
    });
    const say = (done: ReturnType<typeof cut>, over: Parameters<typeof change>[0] = {}) =>
      words({ changes: [change({ ...of, ...over })] }).followingDeletedOrWaiting(
        done,
        'Yoga',
        true,
        t,
        'de',
      );
    const ended = t('dialogs.event.thisAndFutureDeleted', { title: 'Yoga' });
    const told = t('dialogs.event.thisAndFutureCancelled', { title: 'Yoga' });
    expect(told).not.toBe(ended);
    expect(await say(cut(null))).toBe(told);
    // Nobody has been told of one that waits, and Aperio asks before they are.
    const waits = await say(cut('not_sent'), { mails: 'guests' });
    expect(waits.startsWith(`${ended} Auf diesem Gerät gespeichert. Aperio schickt es an Google, `))
      .toBe(true);
    expect(waits).toContain('Bevor');
    const back = await say(cut(null, ['2026-08-17T09:00:00Z']));
    expect(back.startsWith(`${told} Ein gelöschtes Vorkommen hat Exchange `)).toBe(true);
  });

  it('says of a deletion that asks that it waits for you', async () => {
    const shown = task({ title: 'Einkaufen', pending: 'deletion_question' });
    const asks = words({ changes: [change({ kind: 'delete_task', state: 'question' })] });
    expect(await asks.deletedOrWaiting('„Einkaufen“ gelöscht.', shown, t)).toBe(
      '„Einkaufen“ wird gelöscht, sobald du unter „Ausstehende Änderungen“ entschieden hast.',
    );
  });

  it('says of a deletion that waits that the task goes later, not that it is gone', async () => {
    const shown = task({ title: 'Einkaufen', pending: 'deleting' });
    expect(await words().deletedOrWaiting('„Einkaufen“ gelöscht.', shown, t)).toBe(
      '„Einkaufen“ wird gelöscht, sobald Google antwortet.',
    );
  });

  it('says of a deletion that failed that the task saved again meanwhile is kept', async () => {
    for (const pending of ['not_sent', 'unconfirmed', undefined] as const) {
      const shown = task({ title: 'Einkaufen', pending });
      expect(await words().deletedOrWaiting('„Einkaufen“ gelöscht.', shown, t)).toBe(
        'Du hast „Einkaufen“ inzwischen wieder gespeichert. ' +
          'Aperio versucht das Löschen deshalb nicht noch einmal.',
      );
    }
  });
});
