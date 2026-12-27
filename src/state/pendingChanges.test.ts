import { describe, expect, it } from 'vitest';

import {
  accountRemovalMessage,
  decidedSentence,
  discardedSentence,
  pendingAccountState,
  pendingActions,
  pendingButtonName,
  pendingCannotKeep,
  pendingChoices,
  pendingDiscardMessage,
  pendingEditorNote,
  pendingGlyph,
  pendingGroups,
  pendingNewsSentence,
  pendingNeedsYou,
  pendingParts,
  pendingReason,
  pendingStateText,
  pendingStatus,
  pendingSubject,
  pendingSuffix,
  pendingSummary,
  pendingTitle,
  retriedSentence,
  settingsBadge,
  standsNowSentence,
  type BookedMeeting,
  type CalendarEvent,
  type ContactField,
  type EventPart,
  type MeetingField,
  type PendingAccount,
  type PendingChange,
  type PendingChanges,
  type PendingMark,
  type PendingNews,
  type PendingWords,
  type Task,
} from '@aperio/shared';
import i18n from '../i18n';
import {
  aChange,
  aContact,
  aContactEdit,
  aMeeting,
  aMeetingEdit,
  anAnswer,
  anEdit,
  anEvent,
  anEventEdit,
  aTask,
} from '../testing/pendingChanges';

/** The words of the pending changes (`shared/pendingChanges.ts`), in German as
 *  both devices say them. */

const KINDS = [
  'create_task',
  'edit_task',
  'delete_task',
  'next_turn',
  'turn_record',
  'create_contact',
  'edit_contact',
  'delete_contact',
  'create_event',
  'edit_event',
  'delete_event',
  'answer_event',
  'edit_meeting',
  'delete_meeting',
] as const;
const NEWS = ['landed', 'question', 'refused', 'given_up'] as const;
const t = i18n.getFixedT('de') as PendingWords['t'];
const words: PendingWords = {
  t,
  language: 'de',
  moment: (ms) => `${ms} Uhr`,
  day: (key) => `Tag ${key}`,
  scale: 'three',
  names: {
    section: (id) => (id === 's1' ? 'Einkauf' : undefined),
    colour: (id) => (id === 'c1' ? 'Rot' : undefined),
    list: (id) => ({ 'list-1': 'Privat', 'list-2': 'Arbeit' })[id],
    calendar: (id) => ({ 'cal-1': 'Familie', 'cal-2': 'Büro' })[id],
  },
};
const google = (over: Partial<PendingAccount> = {}): PendingAccount => ({
  account_id: 'google',
  paused: false,
  hold: null,
  next_at_ms: null,
  ...over,
});

describe('a task, contact or event with a pending change', () => {
  it('says so after its name, and shows a mark', () => {
    const marks: [PendingMark, string, string][] = [
      ['not_sent', ', noch nicht gesendet', '⇡'],
      ['unconfirmed', ', noch nicht bestätigt', '⇡'],
      ['deleting', ', wird gelöscht', '✕'],
      ['question', ', wartet auf deine Entscheidung', '?'],
      ['deletion_question', ', Löschung wartet auf deine Entscheidung', '?'],
      ['not_saved', ', Speichern fehlgeschlagen', '!'],
    ];
    for (const [pending, said, seen] of marks) {
      expect(pendingSuffix(t, { pending })).toBe(said);
      expect(pendingGlyph({ pending })).toBe(seen);
    }
    expect(pendingSuffix(t, {})).toBe('');
    expect(pendingGlyph({ pending: null })).toBeNull();
  });

  it('says it in a sentence in its editor', () => {
    expect(pendingEditorNote(t, { pending: 'not_sent' }, 'task')).toBe(
      'Deine letzte Änderung an dieser Aufgabe ist noch nicht beim Anbieter angekommen. ' +
        'Hier siehst du sie schon.',
    );
    const marks = ['not_sent', 'unconfirmed', 'deleting', 'question', 'deletion_question'] as const;
    for (const pending of [...marks, 'not_saved'] as const) {
      expect(pendingEditorNote(t, { pending }, 'task')).toMatch(/Aufgabe.*\.$/);
      expect(pendingEditorNote(t, { pending }, 'contact')).toMatch(/Kontakt.*\.$/);
      expect(pendingEditorNote(t, { pending }, 'event')).toMatch(/Termin.*\.$/);
    }
    expect(pendingEditorNote(t, { pending: null }, 'task')).toBeNull();
  });
});

describe('the news of the changes that waited', () => {
  const news = (
    state: 'landed' | 'question' | 'refused' | 'given_up',
    kind: PendingNews['kind'] = 'edit_task',
    reason: PendingNews['reason'] = null,
  ) => ({
    id: state,
    item: state,
    account_id: 'google',
    account_name: null,
    kind,
    of_a_move: false,
    of_split: false,
    new_part_stays: false,
    origin: null as PendingNews['origin'],
    state,
    title: 'Milch',
    occurrence: null as PendingNews['occurrence'],
    reason,
    back: [] as PendingNews['back'],
  });
  const said = (...of: ReturnType<typeof news>[]) => pendingNewsSentence(of, words);
  const WHERE = 'Mehr dazu in den Einstellungen unter „Ausstehende Änderungen“.';

  it('names the one task, and counts several', () => {
    expect(said()).toBeNull();
    expect(said(news('landed'))).toEqual({
      text: 'Die Änderung an „Milch“ ist beim Anbieter angekommen.',
      urgent: false,
    });
    expect(said(news('landed', 'delete_task'))?.text).toBe(
      '„Milch“ ist jetzt auch beim Anbieter gelöscht.',
    );
    expect(said(news('landed'), news('landed', 'delete_task'))?.text).toBe(
      '2 Änderungen sind beim Anbieter angekommen.',
    );
  });

  it('names the original of a moved event as that', () => {
    const over = (state: 'landed' | 'refused') =>
      said({ ...news(state, 'delete_event'), title: 'Yoga', of_a_move: true })?.text;
    expect(over('landed')).toContain('„Yoga (Original)“');
    expect(over('refused')).toContain('„Yoga (Original)“');
  });

  it('names the original of a moved task as that', () => {
    const over = (state: 'landed' | 'refused') =>
      said({ ...news(state, 'delete_task'), of_a_move: true })?.text;
    expect(over('landed')).toBe('„Milch (Original)“ ist jetzt auch beim Anbieter gelöscht.');
    expect(over('refused')).toContain('„Milch (Original)“');
  });

  it('names the occurrence that became an event of its own with its day, too', () => {
    const occurrence = new Date(2026, 11, 24, 9, 30).toISOString();
    const item = { ...news('refused', 'delete_event'), title: 'Yoga', of_a_move: true };
    expect(said({ ...item, occurrence })?.text).toContain(
      '„Yoga am Tag 2026-12-24 (Original)“',
    );
  });

  it('names the day of one occurrence: its siblings are called the same', () => {
    const occurrence = new Date(2026, 11, 24, 9, 30).toISOString();
    const over = (state: 'landed' | 'refused', kind: PendingNews['kind']) =>
      said({ ...news(state, kind), title: 'Yoga', occurrence })?.text;
    expect(over('landed', 'delete_event')).toBe(
      '„Yoga am Tag 2026-12-24“ ist jetzt auch beim Anbieter gelöscht.',
    );
    expect(over('refused', 'edit_event')).toBe(
      'Deine Änderung an „Yoga am Tag 2026-12-24“ ist nicht gespeichert, weil der Anbieter sie ' +
        `abgelehnt hat. ${WHERE}`,
    );
  });

  it('names the deleted occurrences that came back with a series', () => {
    const back = [3, 10].map((day) => new Date(2026, 7, day, 9).toISOString());
    const series = { ...news('landed', 'edit_event'), title: 'Yoga', back };
    const came =
      '„Yoga“ ist gespeichert. 2 gelöschte Vorkommen hat Exchange dabei zurückgebracht, und ' +
      'Aperio konnte sie nicht wieder löschen: 3. August 2026 und 10. August 2026. Lösche sie ' +
      'bitte einzeln.';
    expect(said(series)).toEqual({ text: came, urgent: false });
    expect(said(series, news('landed'))?.text).toBe(
      `Die Änderung an „Milch“ ist beim Anbieter angekommen. ${came}`,
    );
  });

  it('says what needs you first, in one announcement, and where it is', () => {
    expect(said(news('landed'), news('refused'), news('question', 'delete_task'))).toEqual({
      text:
        'Die Löschung von „Milch“ wartet auf deine Entscheidung. ' +
        'Deine Änderung an „Milch“ ist nicht gespeichert, weil der Anbieter sie abgelehnt hat. ' +
        `Die Änderung an „Milch“ ist beim Anbieter angekommen. ${WHERE}`,
      urgent: true,
    });
    expect(said(news('given_up'))).toEqual({
      text: `Deine Änderung an „Milch“ wird nicht mehr gesendet, weil das Konto entfernt wurde. ${WHERE}`,
      urgent: true,
    });
  });

  it('says why it is not saved, and that a part of it is', () => {
    const over = (reason: PendingNews['reason']) => said(news('refused', 'edit_task', reason))?.text;
    expect(over({ class: 'not_found' })).toBe(
      'Deine Änderung an „Milch“ ist nicht gespeichert, weil es beim Anbieter nicht mehr ' +
        `zu finden ist. ${WHERE}`,
    );
    // Deleted here, and its whole list there: no change to save.
    expect(said(news('refused', 'delete_task', { class: 'not_found' }))?.text).toBe(
      'Die Löschung von „Milch“ ist nicht angekommen, weil es beim Anbieter nicht mehr ' +
        `zu finden ist. ${WHERE}`,
    );
    // The original of a moved task, with a subtask still under it.
    const below = { class: 'conflict', refusal: 'subtasks-below' } as const;
    expect(said({ ...news('refused', 'delete_task', below), of_a_move: true })?.text).toBe(
      `„Milch (Original)“ ist nicht gelöscht, weil darunter noch eine Unteraufgabe steht. ${WHERE}`,
    );
    const partly = { class: 'network', leftover: 'partly-saved', step: 'assignees' } as const;
    expect(over(partly)).toBe(`Deine Änderung an „Milch“ ist nur zum Teil gespeichert. ${WHERE}`);
    expect(said(news('refused'), news('refused', 'edit_task', partly))?.text).toBe(
      `2 Änderungen sind nicht oder nur zum Teil gespeichert. ${WHERE}`,
    );
    expect(said(news('refused'), news('refused'))?.text).toBe(
      `2 Änderungen sind nicht gespeichert. ${WHERE}`,
    );
  });

  it('says of a new contact that it arrived without its photo', () => {
    const bare = { class: 'forbidden', leftover: 'partly-saved', step: 'photo' } as const;
    const ada = { ...news('landed', 'create_contact', bare), title: 'Ada' };
    const emmy = { ...ada, title: 'Emmy' };
    expect(said(ada)).toEqual({
      text: '„Ada“ wurde nun auch beim Anbieter angelegt, aber ohne das Foto.',
      urgent: false,
    });
    expect(said(ada, emmy)?.text).toBe(
      '„Ada“ und „Emmy“ wurden nun auch beim Anbieter angelegt, aber ohne ihre Fotos.',
    );
    expect(said(news('landed'), ada)?.text).toBe(
      'Die Änderung an „Milch“ ist beim Anbieter angekommen. ' +
        '„Ada“ wurde nun auch beim Anbieter angelegt, aber ohne das Foto.',
    );
    // One you moved keeps its original for that.
    const from = { origin: { list_id: 'list-2', of_series: false } };
    expect(said({ ...ada, ...from })?.text).toBe(
      '„Ada“ wurde verschoben, aber ohne das Foto. Deshalb steht das Original noch im ' +
        'alten Kontaktbuch.',
    );
    expect(said({ ...ada, ...from }, { ...emmy, ...from })?.text).toBe(
      '„Ada“ und „Emmy“ wurden verschoben, aber ohne ihre Fotos. Deshalb stehen die Originale ' +
        'noch im alten Kontaktbuch.',
    );
    const landed = aChange({ ...ada, changed_at_ms: 7 });
    expect(pendingStateText(landed, google(), words)).toBe(
      'Beim Anbieter angekommen, aber ohne das Foto: 7 Uhr.',
    );
  });

  it('tells of what you moved, and of an occurrence that is to be an event of its own', () => {
    const moved = (state: (typeof NEWS)[number], reason: PendingNews['reason'] = null) =>
      said({
        ...news(state, 'create_task', reason),
        origin: { list_id: 'list-2', of_series: false },
      })?.text;
    expect(moved('landed')).toBe('„Milch“ ist jetzt auch beim Anbieter verschoben.');
    expect(moved('refused')).toBe(
      `„Milch“ ist nicht verschoben, weil der Anbieter es abgelehnt hat. ${WHERE}`,
    );
    expect(moved('refused', { class: 'not_found' })).toBe(
      '„Milch“ ist nicht verschoben, weil Aperio beim Anbieter nicht mehr findet, wohin es ' +
        `soll. ${WHERE}`,
    );
    const own = (state: (typeof NEWS)[number]) =>
      said({ ...news(state, 'create_event'), origin: { list_id: 'c', of_series: true } })?.text;
    expect(own('landed')).toBe('„Milch“ ist jetzt auch beim Anbieter ein eigener Termin.');
    expect(own('refused')).toBe(
      `„Milch“ ist kein eigener Termin geworden, weil der Anbieter es abgelehnt hat. ${WHERE}`,
    );
  });

  it('has words for every state and kind in both languages', () => {
    const from = (of_series: boolean) => ({ list_id: 'list-2', of_series });
    const changes = [
      ...KINDS.map((kind) => aChange({ kind })),
      aChange({ kind: 'create_task', origin: from(false) }),
      aChange({ kind: 'create_event', origin: from(false) }),
      aChange({ kind: 'create_event', origin: from(true) }),
      ...(['gone', 'cancelled', 'times', { dates: 1 }, { dates: 2 }, 'unread'] as const).flatMap(
        (since) => [
          aChange({ kind: 'create_event', origin: from(false), since }),
          aChange({ kind: 'create_event', of_split: true, since }),
        ],
      ),
      aChange({ kind: 'create_event', of_split: true }),
      aChange({ kind: 'edit_event', of_split: true }),
      aChange({ kind: 'edit_event', of_split: true, since: 'uncut' }),
      aChange({ kind: 'edit_event', of_split: true, since: 'uncut_told' }),
      aChange({ kind: 'edit_event', of_split: true, since: 'times' }),
      aChange({ kind: 'edit_event', of_split: true, since: { dates: 1 } }),
      aChange({ kind: 'edit_event', of_split: true, since: { dates: 2 } }),
    ];
    for (const language of ['de', 'en']) {
      const say = i18n.getFixedT(language) as PendingWords['t'];
      const inIt = { ...words, t: say, language };
      for (const change of changes) {
        const { mine, theirs } = pendingChoices(change, say);
        const news = NEWS.flatMap((state) =>
          [null, { class: 'not_found' }, { class: 'conflict' }].map((why) => {
            const reason = why as PendingChange['reason'];
            const news = { state, reason, back: [], new_part_stays: false };
            const one = { ...change, ...news, item: change.id };
            const [single, several] = [[one], [one, one]].map((of) => pendingNewsSentence(of, inIt));
            return `${single?.text} ${several?.text}`;
          }),
        );
        const subject = pendingSubject(change);
        // Aperio has nowhere to show a meeting whose event is gone.
        const open = subject === 'meeting' ? '' : say(`pendingChanges.open.${subject}`);
        const summary = pendingSummary(change, google(), inIt);
        const said = [...news, mine, theirs, open, summary, pendingDiscardMessage(change, inIt)];
        // A text that is missing reads as its key.
        expect(said.filter((text) => /pendingChanges\.|undefined/.test(text))).toEqual([]);
      }
    }
  });

  it('says of a cut that was turned away whether the new part stays', () => {
    const cut = (new_part_stays: boolean, reason: PendingNews['reason'] = null) => ({
      ...news('refused', 'edit_event', reason),
      of_split: true,
      new_part_stays,
    });
    const goes = 'Aperio löscht den neuen Teil dort wieder.';
    const stays = 'Der neue Teil bleibt neben ihr stehen.';
    for (const reason of [null, { class: 'conflict' }] as const) {
      expect(said(cut(false, reason))?.text).toContain(goes);
      expect(said(cut(true, reason))?.text).toContain(stays);
    }
    const gone = said(cut(true, { class: 'not_found' }))?.text;
    expect(gone).toContain('Der neue Teil bleibt stehen.');
  });

  it('tells of a task that was to be created beside the one you completed', () => {
    expect(said(news('landed', 'next_turn'))?.text).toBe(
      'Die nächste Fälligkeit von „Milch“ ist beim Anbieter angelegt.',
    );
    expect(said(news('refused', 'turn_record'))?.text).toBe(
      'Der Erledigt-Eintrag von „Milch“ ist nicht angelegt, weil der Anbieter es abgelehnt hat. ' +
        WHERE,
    );
    expect(said(news('refused', 'next_turn', { class: 'not_found' }))?.text).toContain(
      'weil Aperio die Liste beim Anbieter nicht mehr findet',
    );
  });
});

describe('an account that is removed', () => {
  it('is asked about with what has not arrived there', () => {
    const account = { id: 'google', display_name: 'Arbeit' };
    const asked = (...changes: ReturnType<typeof aChange>[]) =>
      accountRemovalMessage(account, { accounts: [], changes }, t);
    const plain = accountRemovalMessage(account, null, t);
    expect(plain).toMatch(/^Konto „Arbeit“ wirklich entfernen\?/);
    const over = (['landed', 'refused', 'given_up'] as const).map((state) => aChange({ state }));
    expect(asked(...over, aChange({ account_id: 'other' }))).toBe(plain);
    expect(asked(aChange())).toBe(
      `${plain} Dort ist noch 1 Änderung nicht angekommen. Aperio sendet sie dann nicht mehr; ` +
        'unter „Ausstehende Änderungen“ kannst du sie weiter nachlesen.',
    );
    expect(asked(aChange({ state: 'question' }), aChange({ state: 'sending' }))).toContain(
      'Dort sind noch 2 Änderungen nicht angekommen.',
    );
    // The end of an old series goes with its new part, wherever that is.
    const old = (account_id: string) => ({ old_series: { account_id, paused: false } });
    const split = { kind: 'create_event', of_split: true, account_id: 'other' } as const;
    expect(asked(aChange({ ...split, ...old(account.id) }))).toBe(asked(aChange()));
    expect(asked(aChange({ ...split, ...old('third') }))).toBe(plain);
  });
});

describe('where a change stands', () => {
  const partly = {
    class: 'network',
    leftover: 'partly-saved',
    step: 'assignees',
    cause: { class: 'forbidden', refusal: 'server-refused' },
  } as const;

  it('names what holds it, and when Aperio tries again', () => {
    const said = (hold: PendingChange['hold']) =>
      pendingStateText(aChange({ next_at_ms: 5, hold }), google(), words);
    expect(said('busy')).toBe(
      'Noch nicht gesendet, weil der Anbieter ausgelastet ist. Nächster Versuch: 5 Uhr.',
    );
    expect(said('offline')).toContain('nicht erreichbar');
    expect(said('sign_in')).toContain('neue Anmeldung');
    expect(said(null)).toBe('Noch nicht gesendet. Nächster Versuch: 5 Uhr.');
    // Its account is not in the list any more.
    expect(pendingStateText(aChange(), undefined, words)).toBe('Noch nicht gesendet.');
  });

  it('says what else it waits for before that', () => {
    const behind = aChange({ behind_another: true, hold: 'busy' });
    expect(pendingStateText(behind, google(), words)).toBe(
      'Wartet, bis eine andere Änderung daran angekommen ist.',
    );
    // The original of a moved task goes after those of its subtasks.
    const moved = { of_a_move: true, behind_another: true };
    expect(pendingStateText(aChange({ ...moved, kind: 'delete_task' }), google(), words)).toBe(
      'Wartet, bis eine andere Änderung daran oder an einer Unteraufgabe angekommen ist.',
    );
    expect(pendingStateText(aChange({ ...moved, kind: 'delete_event' }), google(), words)).toBe(
      'Wartet, bis eine andere Änderung daran angekommen ist.',
    );
    expect(pendingStateText(aChange({ hold: 'busy' }), google({ paused: true }), words)).toBe(
      'Noch nicht gesendet, weil du dieses Konto pausiert hast.',
    );
  });

  it('says of a deletion taken back that it is not sent again', () => {
    const kept = aChange({ kind: 'delete_task', unsure: true, taken_back: true, next_at_ms: 5 });
    expect(pendingStateText(kept, google(), words)).toBe(
      'Du hast „Milch kaufen“ danach wieder gespeichert. Aperio sieht nach, ob die Löschung ' +
        'schon angekommen ist, und schickt sie nicht noch einmal. Nächster Versuch: 5 Uhr.',
    );
    const said = (hold: PendingChange['hold'], paused = false) =>
      pendingStateText({ ...kept, hold, next_at_ms: null }, google({ paused }), words);
    expect(said('sign_in')).toContain('noch einmal. Der Anbieter verlangt');
    expect(said('offline', true)).toContain('noch einmal. Pausiert: ');
  });

  it('names what the last try met where that holds nothing', () => {
    const met = aChange({ reason: { class: 'network' }, next_at_ms: 5 });
    expect(pendingStateText(met, google(), words)).toBe(
      'Noch nicht gesendet, denn die Verbindung zum Anbieter ist gescheitert. ' +
        'Nächster Versuch: 5 Uhr.',
    );
  });

  it('never says of one that went out that it was not sent', () => {
    const said = (over: Partial<PendingChange>, paused = false) =>
      pendingStateText(aChange({ unsure: true, ...over }), google({ paused }), words);
    const unclear =
      'Ob die letzte Anfrage angekommen ist, ist unklar. ' +
      'Bevor Aperio die Änderung noch einmal schickt, sieht es nach.';
    expect(said({ reason: { class: 'network' } })).toBe(unclear);
    expect(said({ hold: 'offline' })).toBe(`${unclear} Der Anbieter ist nicht erreichbar.`);
    expect(said({ hold: 'offline' }, true)).toBe(
      `${unclear} Pausiert: Aperio schickt nichts, bis du das Konto fortsetzt.`,
    );
    expect(said({ reason: partly })).toBe(
      'Bisher ist nur ein Teil gespeichert. ' +
        'Aperio sieht nach, was noch fehlt, und schickt den Rest.',
    );
    const summary = (over: Partial<PendingChange>, paused = false) =>
      pendingSummary(aChange({ unsure: true, ...over }), google({ paused }), words);
    expect(summary({})).toBe('Aufgabe ändern, unklar, ob angekommen');
    expect(summary({}, true)).toBe('Aufgabe ändern, unklar, ob angekommen, pausiert');
    expect(summary({ reason: partly })).toBe('Aufgabe ändern, nur zum Teil gespeichert');
    expect(summary({ state: 'question' })).toBe('Aufgabe ändern, wartet auf deine Entscheidung');
  });

  it('names what is over, and why it was refused', () => {
    const over = (state: 'sending' | 'landed' | 'given_up' | 'refused', reason = null as never) =>
      pendingStateText(aChange({ state, reason, changed_at_ms: 7 }), google(), words);
    expect(over('sending')).toBe('Wird gerade gesendet.');
    expect(over('landed')).toBe('Beim Anbieter angekommen: 7 Uhr.');
    expect(over('given_up')).toBe('Aufgegeben, weil das Konto entfernt wurde.');
    expect(over('refused')).toBe('Nicht gespeichert: Der Anbieter hat die Änderung abgelehnt.');
    expect(over('refused', { class: 'forbidden' } as never)).toBe(
      'Nicht gespeichert, denn der Anbieter erlaubt es nicht.',
    );
    const below = { class: 'conflict', detail: 'x', refusal: 'subtasks-below' };
    expect(over('refused', below as never)).toBe(
      'Nicht gespeichert, denn darunter steht noch eine Unteraufgabe, und manche Anbieter löschen die mit.',
    );
    // Part of it stands: the reason is that of the rest.
    const some = aChange({ state: 'refused', reason: partly });
    expect(pendingStateText(some, google(), words)).toBe(
      'Nur zum Teil gespeichert, denn der Server hat es abgelehnt.',
    );
    expect(pendingSummary(some, google(), words)).toBe('Aufgabe ändern, nur zum Teil gespeichert');
    expect(pendingDiscardMessage(some, words)).toBe(
      'Was der Anbieter von deiner Änderung an „Milch kaufen“ abgelehnt hat, geht verloren. ' +
        'Was schon gespeichert ist, bleibt.',
    );
  });

  it('asks what the question is about', () => {
    const theirs = anEdit({ theirs: aTask({ title: 'Brot' }), their_fields: ['title'] });
    const ask = (over: Partial<PendingChange>) =>
      pendingStateText(aChange({ state: 'question', what: theirs, ...over }), google(), words);
    expect(ask({})).toContain('Was soll gelten?');
    expect(ask({ kind: 'delete_task' })).toContain('trotzdem gelöscht');
    expect(ask({ account_changed: true })).toContain('Gehört diese Änderung noch dorthin?');
    // Before all else: nobody can decide about what cannot be read.
    expect(ask({ what: null, account_changed: true })).toContain('andere Version von Aperio');
    // Of what is to be created there is never a copy to compare with.
    for (const account_changed of [true, false]) {
      expect(ask({ kind: 'next_turn', what: anEdit(), account_changed })).toContain(
        'Gehört diese Änderung noch dorthin?',
      );
    }
    // Of a new one something is there that may be it. Asked first is whether the account
    // is still the one.
    const fresh = { kind: 'create_task', what: anEdit() } as const;
    expect(ask(fresh)).toContain('Soll Aperio deins trotzdem anlegen?');
    expect(ask({ ...fresh, account_changed: true })).toContain('noch dorthin?');
    // Where Aperio cannot look for it, it says so instead of naming one it found.
    const reason = { class: 'unsupported' } as never;
    expect(ask({ ...fresh, reason })).toContain('Aperio kann dort nicht selbst danach suchen');
    // The task is not there: neither "changed there" nor "delete it anyway".
    for (const kind of ['edit_task', 'delete_task'] as const) {
      expect(ask({ kind, what: anEdit() })).toMatch(/^Aperio findet „Milch kaufen“ beim Anbieter/);
    }
  });

  it('asks about what became of a series that waits to be moved', () => {
    const of = { kind: 'create_event', origin: { list_id: 'c', of_series: false } } as const;
    const asked = (since: PendingChange['since'], over: Partial<PendingChange> = {}) =>
      pendingStateText(
        aChange({ ...of, state: 'question', what: anEventEdit(), since, ...over }),
        google(),
        words,
      );
    const moved = 'Seit du die Serie „Zahnarzt“ verschoben hast, ';
    const lost = 'Das kann Aperio nicht mitnehmen. Soll die Serie trotzdem umziehen?';
    expect(asked('gone')).toBe(
      `${moved}ist sie aus dem alten Kalender verschwunden. ` +
        'Soll Aperio sie im neuen Kalender trotzdem anlegen?',
    );
    expect(asked('cancelled')).toBe(
      '„Zahnarzt“ wurde im alten Kalender abgesagt, nachdem du es verschoben hast. ' +
        'Soll es trotzdem umziehen?',
    );
    expect(asked('times')).toContain('ihre Zeiten oder ihre Wiederholung geändert.');
    expect(asked({ dates: 1 })).toBe(
      `${moved}wurde im alten Kalender einer ihrer Termine geändert oder gelöscht. ${lost}`,
    );
    expect(asked({ dates: 3 })).toBe(
      `${moved}wurden im alten Kalender 3 ihrer Termine geändert oder gelöscht. ${lost}`,
    );
    // Asked first is whether the account is still the one. The same answer is for both.
    const both = asked({ dates: 3 }, { account_changed: true });
    expect(both).toMatch(/noch dorthin\? Seit du die Serie/);
    expect(both).toContain(lost);
    for (const since of [null, 'unread'] as const) {
      expect(asked(since)).toContain('Soll Aperio deins trotzdem anlegen?');
      expect(asked(since, { account_changed: true })).toMatch(/noch dorthin\?$/);
    }
    const answers = (since: PendingChange['since']) =>
      pendingChoices(aChange({ ...of, since }), t);
    const move = { mine: 'Trotzdem verschieben', theirs: 'Nicht verschieben' };
    expect(answers('times')).toEqual(move);
    expect(answers('cancelled')).toEqual(move);
    expect(answers({ dates: 2 })).toEqual(move);
    // One that is gone there is created here, and not moved any more.
    expect(answers('gone')).toEqual(answers(null));
    expect(answers('gone')).toEqual({ mine: 'Trotzdem anlegen', theirs: 'Nicht anlegen' });
    expect(answers('unread')).toEqual(answers(null));
  });

  it('asks about what stands of a new series you gave up', () => {
    const from = { list_id: 'cal-2', of_series: false };
    for (const over of [{}, { origin: from }, { of_split: true }]) {
      const asks = aChange({
        ...{ kind: 'create_event', state: 'question', since: 'in_part', in_part: true },
        ...{ what: anEventEdit(), ...over },
      });
      expect(pendingStateText(asks, google(), words)).toBe(
        'Die Serie „Zahnarzt“ steht beim Anbieter erst zum Teil: Was du an einzelnen Terminen ' +
          'geändert oder gelöscht hast, fehlt dort vielleicht noch. Soll Aperio sie dort wieder ' +
          'löschen, oder soll sie so stehen bleiben?',
      );
      const choices = { mine: 'So stehen lassen', theirs: 'Beim Anbieter löschen' };
      expect(pendingChoices(asks, t)).toEqual(choices);
      const none = { accounts: [google()], changes: [] };
      const said = (mine: boolean) => decidedSentence(asks, mine, none, words);
      expect(said(true)).toBe('Die Serie bleibt beim Anbieter, wie sie dort steht.');
      expect(said(false)).toBe('Die Serie wird beim Anbieter wieder gelöscht.');
      const told = { ...asks, since: 'in_part_told' } as const;
      expect(pendingStateText(told, google(), words)).toContain('bekommen sie eine Absage');
      expect(pendingChoices(told, t)).toEqual(choices);
    }
  });

  it('asks about what became of a series that waits to be split', () => {
    const of = { kind: 'create_event', of_split: true, what: anEventEdit() } as const;
    const asked = (since: PendingChange['since'], over: Partial<PendingChange> = {}) =>
      pendingStateText(aChange({ ...of, state: 'question', since, ...over }), google(), words);
    const split = 'Seit du die Serie „Zahnarzt“ geteilt hast, ';
    expect(asked('gone')).toBe(
      `${split}ist sie aus ihrem Kalender verschwunden. Soll Aperio den neuen Teil trotzdem anlegen?`,
    );
    expect(asked({ dates: 3 })).toBe(
      `${split}wurden beim Anbieter 3 der Termine geändert oder gelöscht, die jetzt zum neuen ` +
        'Teil gehören. Das kann Aperio nicht mitnehmen. Soll Aperio die Serie trotzdem teilen?',
    );
    const answers = (over: Partial<PendingChange>) => pendingChoices(aChange({ ...of, ...over }), t);
    const both = { mine: 'Trotzdem teilen', theirs: 'Nicht teilen' };
    expect(answers({ since: 'times' })).toEqual(both);
    expect(answers({ since: 'gone' })).toEqual({ mine: 'Trotzdem anlegen', theirs: 'Nicht anlegen' });

    // The new part stands, and the old one was not cut.
    const uncut = { kind: 'edit_event', since: 'uncut' } as const;
    expect(asked('uncut', uncut)).toBe(
      'Der neue Teil der Serie „Zahnarzt“ ist schon angelegt, aber der alte ist beim Anbieter ' +
        'nicht beendet. Soll Aperio den neuen Teil wieder löschen, oder sollen beide stehen bleiben?',
    );
    const told = { ...uncut, since: 'uncut_told' } as const;
    expect(asked('uncut_told', told)).toContain('bekommen die Gäste eine Absage');
    for (const since of [uncut, told]) {
      expect(answers(since)).toEqual({ mine: 'Beide stehen lassen', theirs: 'Neuen Teil löschen' });
      // Neither answer sends the change, so nobody gets mail for that.
      const mails = { ...since, mails: 'guests' } as const;
      expect(asked(since.since, mails)).toBe(asked(since.since, since));
    }

    // It is about to be cut, and something of the old one changed since.
    const cut = { kind: 'edit_event' } as const;
    const there = { ...cut, what: anEventEdit({ theirs: anEvent() }) } as const;
    expect(asked({ dates: 1 }, there)).toContain('wurde beim Anbieter einer der Termine geändert');
    expect(asked({ dates: 3 }, there)).toContain('wurden beim Anbieter 3 der Termine geändert');
    expect(asked('times', there)).toContain('die Zeiten oder die Wiederholung des alten Teils');
    expect(answers({ ...cut, since: { dates: 1 } })).toEqual({
      mine: 'Alten Teil trotzdem beenden',
      theirs: 'Alten Teil nicht beenden',
    });
  });

  it('names no old calendar where a series that is split cannot be read', () => {
    const said = (over: Partial<PendingChange>) =>
      pendingStateText(
        aChange({ kind: 'create_event', of_split: true, since: 'unread', ...over }),
        google(),
        words,
      );
    expect(said({ hold: 'offline' })).toBe(
      'Noch nicht gesendet, weil der Anbieter nicht erreichbar ist.',
    );
    expect(said({})).toBe(
      'Noch nicht gesendet, weil Aperio die Serie vorher noch einmal lesen muss.',
    );
    expect(said({ reason: { class: 'network' } as never })).toMatch(
      /konnte die Serie noch nicht lesen: die Verbindung zum Anbieter ist gescheitert\.$/,
    );
  });

  it('names the old calendar where a series cannot be read there', () => {
    const said = (over: Partial<PendingChange>) =>
      pendingStateText(
        aChange({ kind: 'create_event', since: 'unread', ...over }),
        google(),
        words,
      );
    const why = 'Noch nicht gesendet, weil der Anbieter des alten Kalenders ';
    expect(said({ hold: 'offline' })).toBe(`${why}nicht erreichbar ist.`);
    expect(said({ hold: 'busy' })).toBe(`${why}ausgelastet ist.`);
    expect(said({ hold: 'sign_in' })).toBe(`${why}eine neue Anmeldung verlangt.`);
    expect(said({ hold: 'offline', unsure: true })).toMatch(
      / Der Anbieter des alten Kalenders ist nicht erreichbar\.$/,
    );
    expect(said({})).toContain('vorher noch einmal im alten Kalender lesen muss.');
    expect(said({ reason: { class: 'network' } as never })).toMatch(
      /im alten Kalender noch nicht lesen: die Verbindung zum Anbieter ist gescheitert\.$/,
    );
  });

  it('says beforehand that it asks because somebody gets mail', () => {
    const waits = (over: Partial<PendingChange>) =>
      pendingStateText(aChange({ kind: 'edit_event', ...over }), google(), words);
    const plain = waits({});
    expect(waits({ mails: 'guests' })).toBe(
      `${plain} Bevor Aperio die Änderung sendet, fragt es dich, ` +
        'denn die Teilnehmer bekommen dazu Post.',
    );
    expect(waits({ kind: 'delete_event', mails: 'guests' })).toContain('bekommen dann eine Absage.');
    expect(waits({ kind: 'delete_event', mails: 'organizer' })).toContain('bekommt dann deine Absage.');
    // One that is on its way is not asked about any more.
    expect(waits({ state: 'sending', mails: 'guests' })).toBe(waits({ state: 'sending' }));
  });

  it('asks whether the mail may go out, and who gets it', () => {
    const asks = (over: Partial<PendingChange>) => {
      const change = { kind: 'edit_event', state: 'question', mails: 'guests', ...over } as const;
      return pendingStateText(aChange(change), google(), words);
    };
    const mail = { asks_for_mail: true };
    expect(asks(mail)).toBe(
      'Die Teilnehmer von „Zahnarzt“ bekommen Post, wenn deine Änderung hinausgeht. ' +
        'Soll Aperio sie jetzt senden?',
    );
    expect(asks({ ...mail, kind: 'delete_event' })).toMatch(/^Die Teilnehmer von .* eine Absage/);
    expect(asks({ ...mail, kind: 'delete_event', mails: 'organizer' })).toMatch(/^Der Organisator/);
    // Whoever would have got it is not in it any more.
    const nobody = { ...mail, mails: null, what: anEventEdit({ theirs: anEvent() }) };
    expect(asks(nobody)).toMatch(/^Deine Änderung .* niemand mehr .* jetzt senden\?$/);
    expect(asks({ ...nobody, kind: 'delete_event' })).toMatch(/ jetzt löschen\?$/);
    // Somebody else changed it as well: that is the question, the mail goes with your answer.
    const theirs = anEvent({ title: 'Zahnärztin' });
    const kept = anEventEdit({ theirs, their_fields: ['title'], can_keep_mine: true });
    const both = asks({ what: kept });
    expect(both).toMatch(/Was soll gelten\? Sendest du deine Änderung, bekommen die Teilnehmer Post\.$/);
    const cannot = anEventEdit({ theirs, their_fields: ['title'] });
    expect(asks({ what: cannot })).toMatch(/Was soll gelten\?$/);
    // Who was invited since is told of the mail with their names, once.
    const invited = anEvent({ attendees: ['ada@example.com'] });
    const what = anEventEdit({ theirs: invited, their_fields: ['attendees'], can_keep_mine: true });
    expect(asks({ what })).toMatch(/benachrichtigen\. Was soll gelten\?$/);
  });

  it('says of a meeting that goes whose it is, and asks before its guests get mail', () => {
    const goes = aChange({ kind: 'delete_meeting' });
    expect(pendingTitle(goes, words)).toBe('Meeting zu Planung');
    // Where the event was not known any more, its name is not.
    expect(pendingTitle({ ...goes, title: '' }, words)).toBe('Meeting');
    expect(pendingSummary(goes, google(), words)).toBe('Meeting löschen, noch nicht gesendet');
    expect(pendingParts(goes, words)).toEqual([]);
    expect(pendingActions(goes)).toMatchObject({ retry: true, discard: true, open: false });
    expect(pendingStateText({ ...goes, mails: 'guests' }, google(), words)).toContain(
      'Bevor Aperio das Meeting beim Anbieter löscht, fragt es dich, ' +
        'denn die Teilnehmer bekommen dann eine Absage.',
    );
    const asks = { ...goes, state: 'question', mails: 'guests', asks_for_mail: true } as const;
    expect(pendingStateText(asks, google(), words)).toBe(
      'Die Teilnehmer von „Meeting zu Planung“ bekommen eine Absage, wenn du es löschst. ' +
        'Soll Aperio es jetzt löschen?',
    );
  });

  it('says of a meeting that follows its event what it takes over', () => {
    const follows = aChange({ kind: 'edit_meeting' });
    const parts = (what?: Parameters<typeof aMeetingEdit>[0]) =>
      pendingParts({ ...follows, what: aMeetingEdit(what) }, words);
    expect(pendingTitle(follows, words)).toBe('Meeting zu Planung');
    expect(pendingSummary(follows, google(), words)).toBe('Meeting ändern, noch nicht gesendet');
    expect(parts()).toEqual(['Titel: vorher „Planung“, neu „Planung Herbst“.']);
    // Its beginning and its end are one, on this device's clock.
    const at = (day: number, hour: number) => new Date(2026, 11, day, hour).toISOString();
    const [before, after] = [
      aMeeting({ start: at(1, 9), end: at(1, 10) }),
      aMeeting({ start: at(2, 23), end: at(3, 1) }),
    ];
    const [time, ...others] = parts({ before, after, fields: ['start', 'end'] });
    expect(time).toMatch(/^Zeit: vorher .*, 09:00 bis 10:00, neu .*, 23:00 bis .*, 01:00\.$/);
    expect(others).toEqual([]);
    // What it was told before is not known of every meeting.
    const unknown = aMeeting({ title: '' });
    expect(parts({ before: unknown, after, fields: ['title', 'start', 'end'] })).toEqual([
      'Titel: geändert.',
      'Zeit: geändert.',
    ]);
    expect(pendingActions(follows)).toMatchObject({ retry: true, discard: true, open: false });
    expect(pendingStateText({ ...follows, mails: 'guests' }, google(), words)).toContain(
      'Bevor Aperio das Meeting beim Anbieter ändert, fragt es dich, ' +
        'denn die Teilnehmer bekommen dazu Post.',
    );
    // Its event is saved, whatever becomes of the meeting.
    expect(pendingDiscardMessage(follows, words)).toBe(
      '„Meeting zu Planung“ wird beim Anbieter nicht mehr geändert. ' +
        'Dein Termin bleibt, wie du ihn gespeichert hast.',
    );
    expect(pendingStateText({ ...follows, unsure: true }, google(), words)).toBe(
      'Ob die letzte Anfrage angekommen ist, ist unklar. ' +
        'Deshalb schickt Aperio sie noch einmal.',
    );
  });

  it('says how the meeting of a series repeats, and which of its dates are different', () => {
    const follows = aChange({ kind: 'edit_meeting' });
    const at = (day: number, hour: number) => new Date(2026, 11, day, hour).toISOString();
    const times = { start: at(7, 9), end: at(7, 10) };
    const timezone = new Intl.DateTimeFormat().resolvedOptions().timeZone;
    const series = {
      ...times,
      repeat: { rrule: 'FREQ=WEEKLY;INTERVAL=1;BYDAY=MO', timezone },
    };
    const parts = (
      before: Partial<BookedMeeting>,
      after: Partial<BookedMeeting>,
      fields: MeetingField[],
    ) => {
      const what = aMeetingEdit({ before: aMeeting(before), after: aMeeting(after), fields });
      return pendingParts({ ...follows, what }, words);
    };
    expect(parts(times, series, ['repeat'])).toEqual([
      'Wiederholung: vorher nichts, neu jeden Montag.',
    ]);
    const review = { title: 'Review', start: at(22, 9), end: at(22, 10) };
    const later = { title: 'Planung', start: at(28, 11), end: at(28, 12) };
    const apart = [
      { slot: at(14, 9), held: null },
      { slot: at(21, 9), held: review },
      { slot: at(28, 9), held: later },
    ];
    expect(parts(series, { ...series, apart }, ['occurrences'])).toEqual([
      'Einzelne Termine: vorher nichts, neu Tag 2026-12-14 entfällt; ' +
        'Tag 2026-12-21 wird zu „Review“, Tag 2026-12-22, 09:00 bis 10:00; ' +
        'Tag 2026-12-28 wird zu Tag 2026-12-28, 11:00 bis 12:00.',
    ]);
    // More than anybody wants to hear one by one.
    const many = [1, 2, 3, 4, 5, 6].map((day) => ({ slot: at(day, 9), held: null }));
    expect(parts(series, { ...series, apart: many }, ['occurrences'])).toEqual([
      'Einzelne Termine: geändert.',
    ]);
  });

  it('says of your answer to an invitation where it goes, and why it asks', () => {
    const says = (over: Partial<PendingChange>) =>
      pendingStateText(aChange({ kind: 'answer_event', ...over }), google(), words);
    expect(says({ mails: 'organizer' })).toMatch(/fragt es dich, denn sie geht an den Organisator\.$/);
    const mail = { state: 'question', mails: 'organizer', asks_for_mail: true } as const;
    expect(says(mail)).toBe(
      'Deine Antwort auf die Einladung „Zahnarzt“ geht an den Organisator. ' +
        'Soll Aperio sie jetzt senden?',
    );
    const since = (theirs: CalendarEvent, mails: PendingChange['mails'] = null) =>
      says({ state: 'question', mails, what: anAnswer({ theirs, can_keep_mine: true }) });
    const moved = anEvent({ start: new Date(2026, 11, 24, 8, 30).toISOString() });
    expect(since(moved)).toBe(
      'Seit du die Einladung „Zahnarzt“ beantwortet hast, wurde der Termin beim Anbieter ' +
        'geändert. Soll Aperio deine Antwort trotzdem senden?',
    );
    expect(since(moved, 'organizer')).toMatch(/senden\? Sendest du sie, bekommt sie der Organisator\.$/);
    expect(since(anEvent({ cancelled: true }))).toContain('wurde der Termin abgesagt');
  });

  it('says why yours cannot be kept, unless the question does', () => {
    const why = (over: Partial<PendingChange>) =>
      pendingCannotKeep(aChange({ state: 'question', ...over }), words);
    expect(why({ what: anEdit() })).toBeNull();
    expect(why({ what: anEdit(), account_changed: true })).toMatch(/^Aperio findet „Milch kaufen“ beim/);
    const there = anEdit({ theirs: aTask(), can_keep_mine: true });
    expect(why({ what: there, account_changed: true })).toBeNull();
    expect(why({ what: null })).toBeNull();
    expect(pendingCannotKeep(aChange(), words)).toBeNull();
  });

  it('never shows the hole of a provider text it did not keep', () => {
    for (const reason of [
      { class: 'invalid_input', refusal: 'server-refused' },
      { class: 'forbidden' },
      { class: 'unsupported' },
      { class: 'network' },
      { class: 'not_found' },
      { class: 'conflict' },
      { class: 'internal' },
    ] as const) {
      const said = pendingReason(reason, t);
      expect(said, JSON.stringify(reason)).not.toMatch(/\{|undefined|null|:\s*$|^\s*$/);
    }
  });
});

describe('an entry of the list', () => {
  it('says what it does, where it stands and when it goes', () => {
    const change = aChange({ next_at_ms: 5 });
    expect(pendingSummary(change, google(), words)).toBe(
      'Aufgabe ändern, noch nicht gesendet, nächster Versuch 5 Uhr',
    );
    expect(pendingSummary(aChange(), google({ paused: true }), words)).toBe(
      'Aufgabe ändern, pausiert',
    );
    const original = aChange({ kind: 'delete_event', of_a_move: true });
    expect(pendingSummary(original, google(), words)).toBe(
      'Original eines verschobenen Termins löschen, noch nicht gesendet',
    );
    expect(pendingSummary({ ...original, kind: 'delete_task' }, google(), words)).toBe(
      'Original einer verschobenen Aufgabe löschen, noch nicht gesendet',
    );
    const occurrence = new Date(2026, 11, 24, 9, 30).toISOString();
    expect(pendingSummary({ ...original, occurrence }, google(), words)).toBe(
      'Termin einer Serie löschen, der jetzt ein eigener Termin ist, noch nicht gesendet',
    );
    // A pause holds only what waits.
    expect(
      pendingSummary(
        aChange({ kind: 'delete_task', state: 'question' }),
        google({ paused: true }),
        words,
      ),
    ).toBe('Aufgabe löschen, wartet auf deine Entscheidung');
  });

  it('stands under its account, what needs you first and the newest before the older', () => {
    const changes = [
      aChange({ id: 'landed', state: 'landed' }),
      aChange({ id: 'old' }),
      aChange({ id: 'new' }),
      aChange({ id: 'gone', account_id: 'x', account_name: 'Altes Konto', state: 'given_up' }),
      aChange({ id: 'asks', state: 'question' }),
      aChange({ id: 'other', account_id: 'nextcloud' }),
    ];
    const accounts = [
      { id: 'nextcloud', display_name: 'Nextcloud' },
      { id: 'google', display_name: 'Google' },
      { id: 'quiet', display_name: 'Ohne' },
    ];
    const groups = pendingGroups({ accounts: [], changes }, accounts);
    expect(groups.map(({ label, items }) => [label, items.map(({ id }) => id)])).toEqual([
      ['Nextcloud', ['other']],
      ['Google', ['asks', 'new', 'old', 'landed']],
      ['Altes Konto', ['gone']],
    ]);
  });

  it('offers what can be done with it', () => {
    const can = (over: Partial<PendingChange>) => {
      const actions = pendingActions(aChange(over));
      const offered = Object.entries(actions).filter(([, may]) => may);
      return offered.map(([key]) => key).sort();
    };
    expect(can({ state: 'waiting' })).toEqual(['discard', 'open', 'retry']);
    expect(can({ state: 'sending' })).toEqual(['open']);
    expect(can({ state: 'landed' })).toEqual(['open']);
    expect(can({ state: 'landed', kind: 'delete_task' })).toEqual([]);
    expect(can({ state: 'landed', kind: 'edit_contact' })).toEqual(['open']);
    expect(can({ state: 'landed', kind: 'delete_contact' })).toEqual([]);
    expect(can({ state: 'landed', kind: 'edit_event' })).toEqual(['open']);
    expect(can({ state: 'landed', kind: 'delete_event' })).toEqual([]);
    expect(can({ state: 'waiting', kind: 'create_task' })).toEqual(['discard', 'open', 'retry']);
    expect(can({ state: 'landed', kind: 'create_task' })).toEqual(['open']);
    // Turned away, it is shown nowhere else.
    expect(can({ state: 'refused', kind: 'create_task', item_id: null })).toEqual([
      'discard',
      'retry',
    ]);
    // The task it knows is the completed one, not what is created.
    expect(can({ state: 'landed', kind: 'next_turn' })).toEqual([]);
    expect(can({ state: 'refused', kind: 'turn_record' })).toEqual(['discard', 'retry']);
    expect(can({ state: 'given_up' })).toEqual(['remove']);
    expect(can({ state: 'refused' })).toEqual(['discard', 'open', 'retry']);
    // What this version cannot read it cannot send either.
    expect(can({ state: 'refused', what: null })).toEqual(['discard', 'open']);
    expect(can({ state: 'question', what: null, item_id: null })).toEqual(['discard']);
    expect(can({ state: 'question' })).toEqual(['decide', 'open']);
    expect(can({ state: 'question', what: anEdit({ can_keep_mine: true }) })).toEqual([
      'decide',
      'keepMine',
      'open',
    ]);
    // Asked for the mail alone: send it or give it up.
    const mail = { mails: 'guests', asks_for_mail: true } as const;
    const what = anEventEdit({ can_keep_mine: true });
    expect(can({ kind: 'edit_event', state: 'question', what, ...mail })).toEqual([
      'discard',
      'keepMine',
      'open',
    ]);
  });
});

describe('the way to the list', () => {
  const states = ['waiting', 'sending', 'question', 'refused', 'given_up', 'landed'] as const;
  const list = {
    accounts: [],
    changes: states.map((state) => aChange({ id: state, state })),
  };
  const none = { accounts: [], changes: [aChange({ state: 'landed' })] };

  it('says how many changes there are, how many wait for you and how many failed', () => {
    expect(pendingButtonName(list, t)).toBe(
      'Ausstehende Änderungen, 5 Änderungen, 1 wartet auf deine Entscheidung, 2 fehlgeschlagen',
    );
    const one = { accounts: [], changes: [aChange()] };
    expect(pendingButtonName(one, t)).toBe('Ausstehende Änderungen, 1 Änderung');
    expect(pendingButtonName(none, t)).toBe('Ausstehende Änderungen');
    expect(pendingButtonName(null, t)).toBe('Ausstehende Änderungen');
  });

  it('says when the next of them goes, what waits for you and what failed', () => {
    const changes = [
      aChange({ next_at_ms: 9 }),
      aChange({ next_at_ms: 5 }),
      aChange({ next_at_ms: null }),
    ];
    expect(pendingStatus({ accounts: [], changes }, words)).toBe(
      '3 Änderungen stehen aus. Nächster Versuch: 5 Uhr.',
    );
    expect(pendingStatus(list, words)).toBe(
      '2 Änderungen stehen aus. 1 Änderung wartet auf deine Entscheidung. ' +
        '2 Änderungen sind fehlgeschlagen.',
    );
    expect(pendingStatus(none, words)).toBe('');
    expect(pendingStatus(null, words)).toBe('');
  });

  it('marks the settings where something needs you or failed', () => {
    expect(pendingNeedsYou(list)).toBe(3);
    expect(pendingNeedsYou({ accounts: [], changes: [aChange()] })).toBe(0);
    expect(pendingNeedsYou(null)).toBe(0);
    expect(settingsBadge(undefined, 0)).toBeUndefined();
    expect(settingsBadge(undefined, 1)).toBe('1');
    expect(settingsBadge(2, 1)).toBe('3');
    // The device sync does not work at all: that outweighs a number.
    expect(settingsBadge('!', 1)).toBe('!');
  });
});

describe('what a change changes', () => {
  it('says from what to what, a day with its time as one', () => {
    const what = anEdit({
      before: aTask(),
      after: aTask({
        title: 'Brot kaufen',
        scheduled_date: '2026-12-24',
        scheduled_time: '09:00:00',
        scheduled_end_time: '09:30:00',
        section_id: 's1',
      }),
      fields: ['title', 'scheduled-date', 'scheduled-time', 'scheduled-end', 'section'],
    });
    expect(pendingParts(aChange({ what }), words)).toEqual([
      'Titel: vorher „Milch kaufen“, neu „Brot kaufen“.',
      'Geplant für: vorher nichts, neu Tag 2026-12-24, 09:00 bis 09:30.',
      'Abschnitt: vorher nichts, neu Einkauf.',
    ]);
  });

  it('sets your own text off, and says none where there is none', () => {
    const what = anEdit({
      after: aTask({ description: ' Bitte zurückrufen.\n' }),
      fields: ['description'],
    });
    expect(pendingParts(aChange({ what }), words)).toEqual([
      'Beschreibung: vorher nichts, neu „Bitte zurückrufen.“.',
    ]);
  });

  it('has the words of the task editor for reminders and repeats', () => {
    const repeat = {
      interval: 1,
      day_of_week: null,
      day_of_month: null,
      end: null,
      anchor: 'from_date',
      placement: 'schedule',
      fixed_dates: null,
    } as const;
    const what = anEdit({
      before: aTask({
        recurrence: { ...repeat, frequency: 'weekly' },
        reminders: [],
        deadline_reminder_days: null,
      }),
      after: aTask({
        recurrence: { ...repeat, frequency: 'weekly', interval: 2, day_of_week: ['monday'] },
        reminders: [{ kind: { type: 'relative', minutes_before: 0 } }],
        deadline_reminder_days: 2,
      } as Partial<Task>),
      fields: ['deadline-reminder', 'recurrence', 'reminders'],
    });
    expect(pendingParts(aChange({ what }), words)).toEqual([
      'Frühe Erinnerung: vorher Standard (global), neu 2 Tage vorher.',
      'Wiederholung: vorher wöchentlich, neu alle 2 Wochen am Montag.',
      'Erinnerungen: vorher nichts, neu Bei Fälligkeit.',
    ]);
  });

  it('names the two levels where the app has two', () => {
    const what = anEdit({ theirs: aTask({ priority: 'low' }), their_fields: ['priority'] });
    const say = (change: PendingChange) => pendingParts(change, { ...words, scale: 'two' });
    expect(say(aChange())).toEqual(['Wichtig: vorher nein, neu ja.']);
    // What the provider changed is nothing those two levels tell apart.
    expect(say(aChange({ state: 'question', what }))).toEqual([
      'Priorität: von dir und beim Anbieter geändert.',
    ]);
  });

  it('says only that it changed where the values have no words here', () => {
    const what = anEdit({
      after: aTask({ section_id: 'unknown', parent_id: 'p' }),
      fields: ['section', 'parent', 'recurrence'],
    });
    expect(pendingParts(aChange({ what }), words)).toEqual([
      'Abschnitt: geändert.',
      'Übergeordnete Aufgabe: geändert.',
      'Wiederholung: geändert.',
    ]);
    const theirs = aTask({ parent_id: 'q' });
    const both = { ...what, fields: ['parent' as const], theirs, their_fields: ['parent' as const] };
    expect(pendingParts(aChange({ state: 'question', what: both }), words)).toEqual([
      'Übergeordnete Aufgabe: von dir und beim Anbieter geändert.',
    ]);
  });

  it('says what else is different there once the account is another', () => {
    const what = anEdit({
      theirs: aTask({ title: 'Steuererklärung', priority: 'low' }),
      their_fields: ['title', 'priority'],
    });
    const change = aChange({ state: 'question', what });
    expect(pendingParts({ ...change, account_changed: true }, words)).toEqual([
      'Titel: vorher „Milch kaufen“, beim Anbieter „Steuererklärung“.',
      'Priorität: vorher Mittel, von dir Hoch, beim Anbieter Niedrig.',
    ]);
    expect(pendingParts(change, words)).toHaveLength(1);
  });

  it('names the provider beside yours where you decide', () => {
    const what = anEdit({ theirs: aTask({ priority: 'low' }), their_fields: ['priority'] });
    expect(pendingParts(aChange({ state: 'question', what }), words)).toEqual([
      'Priorität: vorher Mittel, von dir Hoch, beim Anbieter Niedrig.',
    ]);
  });

  it('of a deletion says what somebody else changed there', () => {
    const what = anEdit({
      after: null,
      fields: [],
      theirs: aTask({ title: 'Brot kaufen' }),
      their_fields: ['title'],
    });
    const change = aChange({ kind: 'delete_task', state: 'question', what });
    expect(pendingParts(change, words)).toEqual([
      'Titel: vorher „Milch kaufen“, beim Anbieter „Brot kaufen“.',
    ]);
    expect(pendingParts(aChange({ kind: 'delete_task' }), words)).toEqual([]);
    expect(pendingParts(aChange({ what: null }), words)).toEqual([]);
  });

  it('says of a contact what its editor calls it', () => {
    const labelled = (value: string, label?: string) => ({ value, label });
    const what = aContactEdit({
      before: aContact({ phone_numbers: ['030 1', labelled('0170 2', 'cell')] }),
      after: aContact({
        display_name: 'Ada King',
        organization: ' Engines ',
        phone_numbers: [labelled('030 1', 'work'), labelled('0170 2', 'Ferienhaus')],
        birthday: '1815-12-10',
        addresses: [
          { label: 'home', street: 'Weg 1\nHof', postal_code: '10115', city: 'Berlin' },
          { country: 'Italien' },
        ],
      }),
      fields: ['name', 'organization', 'phone-numbers', 'birthday', 'addresses'],
    });
    expect(pendingParts(aChange({ kind: 'edit_contact', what }), words)).toEqual([
      'Name: vorher „Ada Lovelace“, neu „Ada King“.',
      'Organisation: vorher nichts, neu „Engines“.',
      'Telefonnummern: vorher 030 1 und 0170 2 (Mobil), neu 030 1 (Dienstlich) und 0170 2 (Ferienhaus).',
      'Geburtstag: vorher nichts, neu Tag 1815-12-10.',
      'Postanschriften: vorher nichts, neu „Weg 1, Hof, 10115 Berlin“ und „Italien“.',
    ]);
  });

  it('says of a contact only that it changed where the words are the same', () => {
    const what = aContactEdit({ after: aContact({ family_name: 'Lovelace' }), fields: ['name'] });
    expect(pendingParts(aChange({ kind: 'edit_contact', what }), words)).toEqual(['Name: geändert.']);
  });

  it('says of a moved contact from which address book to which', () => {
    const from = { list_id: 'privat', of_series: false };
    const what = aContactEdit({ after: aContact({ notes: 'London' }), fields: ['notes'] });
    const moved = aChange({ kind: 'create_contact', list_id: 'arbeit', origin: from, what });
    const books: Record<string, string> = { privat: 'Privat', arbeit: 'Arbeit' };
    const inIt = { ...words, names: { ...words.names, book: (id: string) => books[id] } };
    const way = 'Aus dem Kontaktbuch „Privat“ in das Kontaktbuch „Arbeit“.';
    expect(pendingParts(moved, inIt)[0]).toBe(way);
    // Where a book has no name here, nothing is said of the way.
    expect(pendingParts(moved, words)).not.toContain(way);
    expect(pendingTitle(moved, words)).not.toMatch(/undefined/);
    expect(pendingDiscardMessage(moved, words)).toContain('bleibt, wo es war');
  });

  it('names the members of a group, and counts many', () => {
    const group = (count: number) =>
      aContact({
        members: Array.from({ length: count }, (_, at) => ({
          name: at === 0 ? 'Ada' : null,
          email: `m${at}@example.com`,
        })),
      });
    const what = aContactEdit({ before: group(2), after: group(12), fields: ['members'] });
    expect(pendingParts(aChange({ kind: 'edit_contact', what }), words)).toEqual([
      'Mitglieder: vorher Ada und m1@example.com, neu 12 Mitglieder.',
    ]);
  });

  it('of a contact you decide about names what is there now', () => {
    const theirs = aContact({ notes: 'London' });
    const what = aContactEdit({ theirs, their_fields: ['notes'], can_keep_mine: true });
    const asks = aChange({ kind: 'edit_contact', state: 'question', what });
    expect(pendingParts(asks, words)).toEqual([
      'Notizen: vorher nichts, von dir „Turin“, beim Anbieter „London“.',
    ]);
    expect(pendingStateText(asks, google(), words)).toMatch(/^Seit du gespeichert hast, wurde „Ada/);
    const gone = aContactEdit({ after: null, fields: [], theirs, their_fields: ['notes'] });
    const deletion = aChange({ kind: 'delete_contact', state: 'question', what: gone });
    expect(pendingParts(deletion, words)).toEqual([
      'Notizen: vorher nichts, beim Anbieter „London“.',
    ]);
    expect(pendingStateText(deletion, google(), words)).toContain('trotzdem gelöscht');
  });

  it('says of a moved original where nobody can see what was changed', () => {
    const theirs = aContact({ notes: null });
    const asks = (their_fields: ContactField[]) => {
      const what = aContactEdit({ after: null, fields: [], theirs, their_fields });
      const moved = { state: 'question', of_a_move: true, what } as const;
      return pendingStateText(aChange({ kind: 'delete_contact', ...moved }), google(), words);
    };
    expect(asks([])).toContain('kann Aperio hier nicht sehen');
    expect(asks(['notes'])).not.toContain('nicht sehen');
  });

  it('says of an event what its editor calls it', () => {
    const what = anEventEdit({
      after: anEvent({
        title: 'Kieferorthopäde',
        location: ' Praxis ',
        description: 'Karte mitnehmen',
        reminders: [{ kind: { type: 'relative', minutes_before: 15 } }],
        color_label: 'c1',
      } as Partial<CalendarEvent>),
      fields: ['title', 'location', 'description', 'reminders', 'color'],
    });
    expect(pendingParts(aChange({ kind: 'edit_event', what }), words)).toEqual([
      'Titel: vorher „Zahnarzt“, neu „Kieferorthopäde“.',
      'Ort: vorher nichts, neu „Praxis“.',
      'Beschreibung: vorher nichts, neu „Karte mitnehmen“.',
      'Erinnerungen: vorher nichts, neu 15 Minuten vor Beginn.',
      'Farb-Label: geändert.',
    ]);
  });

  it('says when an event takes place, and how often', () => {
    const moved = (over: Partial<CalendarEvent>, fields: EventPart[] = ['time']) => {
      const what = anEventEdit({ after: anEvent(over), fields });
      return pendingParts(aChange({ kind: 'edit_event', what }), words);
    };
    const was = 'Zeit: vorher Tag 2026-12-24, 09:30 bis 10:30, neu';
    const day = (date: number) => new Date(2026, 11, date).toISOString();
    expect(moved({ end: new Date(2026, 11, 24, 11, 0).toISOString() })).toEqual([
      `${was} Tag 2026-12-24, 09:30 bis 11:00.`,
    ]);
    expect(moved({ end: new Date(2026, 11, 25, 1, 0).toISOString() })).toEqual([
      `${was} Tag 2026-12-24, 09:30 bis Tag 2026-12-25, 01:00.`,
    ]);
    expect(moved({ end: day(25) })).toEqual([
      `${was} Tag 2026-12-24, 09:30 bis Tag 2026-12-25, 00:00.`,
    ]);
    expect(moved({ all_day: true, start: day(24), end: day(25) })).toEqual([
      `${was} Tag 2026-12-24.`,
    ]);
    expect(moved({ all_day: true, start: day(24), end: day(27) })).toEqual([
      `${was} Tag 2026-12-24 bis Tag 2026-12-26.`,
    ]);
    const weekly = { rrule: 'FREQ=WEEKLY;BYDAY=TH', exceptions: [] };
    const [said] = moved({ recurrence: weekly, tzid: 'Europe/Berlin' }, ['repeat']);
    expect(said).toMatch(/^Wiederholung: vorher nichts, neu .*Donnerstag.*\.$/);
  });

  it('names what insisting takes back', () => {
    const at = (day: number) => new Date(2026, 11, day, 9, 30).toISOString();
    const times = (day: number) => ({ start: at(day), end: new Date(2026, 11, day, 10).toISOString() });
    const what = anEventEdit({
      before: anEvent({ ...times(24), location: null }),
      after: anEvent({ ...times(24), location: 'Praxis' }),
      fields: ['location', 'time'],
      theirs: anEvent(times(25)),
      their_fields: ['time'],
      can_keep_mine: true,
    });
    const asks = aChange({ kind: 'edit_event', state: 'question', what });
    expect(pendingParts(asks, words)).toEqual([
      'Ort: vorher nichts, neu „Praxis“.',
      'Zeit: beim Anbieter Tag 2026-12-25, 09:30 bis 10:00, mit deiner Änderung wieder ' +
        'Tag 2026-12-24, 09:30 bis 10:00.',
    ]);
  });

  it('of an event somebody was invited to meanwhile asks with their names', () => {
    const guests = ['ada@example.com', 'Bob <bob@example.com>'];
    const theirs = anEvent({ attendees: guests });
    const what = anEventEdit({ theirs, their_fields: ['attendees'], can_keep_mine: true });
    const asks = aChange({ kind: 'edit_event', state: 'question', what });
    expect(pendingStateText(asks, google(), words)).toBe(
      'Seit du gespeichert hast, wurde zu „Zahnarzt“ jemand eingeladen: ada@example.com und ' +
        'Bob <bob@example.com>. Sendest du deine Änderung, kann der Anbieter die Teilnehmer ' +
        'benachrichtigen. Was soll gelten?',
    );
    // Guests of before are no news, and a deletion asks as any other does.
    const before = anEvent({ attendees: [guests[0]] });
    const known = aChange({ ...asks, what: { ...what, before } });
    expect(pendingStateText(known, google(), words)).toMatch(/passt nicht zusammen/);
    const gone = anEventEdit({ after: null, fields: [], theirs, their_fields: ['attendees'] });
    const deletion = aChange({ kind: 'delete_event', state: 'question', what: gone });
    expect(pendingStateText(deletion, google(), words)).toContain('trotzdem gelöscht');
    // You did not delete an original: you moved the event.
    expect(pendingStateText({ ...deletion, of_a_move: true }, google(), words)).toBe(
      '„Zahnarzt (Original)“ wurde beim Anbieter geändert, seit du den Termin verschoben hast. ' +
        'Soll es trotzdem gelöscht werden?',
    );
    const occurrence = new Date(2026, 11, 24, 9, 30).toISOString();
    const detached = { ...deletion, of_a_move: true, occurrence };
    expect(pendingStateText(detached, google(), words)).toBe(
      '„Zahnarzt am Tag 2026-12-24 (Original)“ wurde beim Anbieter geändert, seit daraus ein ' +
        'eigener Termin geworden ist. Soll es trotzdem gelöscht werden?',
    );
  });

  it('says what you answered, and what of the event is another by now', () => {
    const answer = aChange({ kind: 'answer_event' });
    const yours = 'Deine Antwort: vorher Keine Antwort, neu Zugesagt.';
    expect(pendingParts(answer, words)).toEqual([yours]);
    const start = new Date(2026, 11, 24, 8, 30).toISOString();
    const what = anAnswer({ theirs: anEvent({ start }), their_fields: ['time'] });
    expect(pendingParts({ ...answer, state: 'question', what }, words)).toEqual([
      'Zeit: vorher Tag 2026-12-24, 09:30 bis 10:30, beim Anbieter Tag 2026-12-24, 08:30 bis 10:30.',
      yours,
    ]);
  });

  it('of a task you moved says from which list to which', () => {
    const what = anEdit({ after: aTask({ scheduled_date: '2026-12-24' }), fields: [] });
    const moved = (list_id: string) =>
      pendingParts(
        aChange({ kind: 'create_task', what, origin: { list_id, of_series: false } }),
        words,
      );
    expect(moved('list-2')).toEqual([
      'Von der Liste „Arbeit“ in die Liste „Privat“.',
      'Geplant für: Tag 2026-12-24.',
    ]);
    // Its list is gone here.
    expect(moved('list-3')).toEqual(['Geplant für: Tag 2026-12-24.']);
  });

  it('of an event you moved says from which calendar to which', () => {
    const moved = (from: string, of_series = false) => {
      const origin = { list_id: from, of_series };
      const what = anEventEdit({ fields: [] });
      const change = aChange({ kind: 'create_event', list_id: 'cal-1', what, origin });
      return pendingParts(change, words);
    };
    expect(moved('cal-2')).toEqual(['Aus dem Kalender „Büro“ in den Kalender „Familie“.']);
    expect(moved('cal-2', true)).toEqual(moved('cal-2'));
    // It became an event of its own where it was.
    expect(moved('cal-1', true)).toEqual([]);
    // Its calendar is gone here.
    expect(moved('cal-3')).toEqual([]);
  });

  it('of a task to be created says its days', () => {
    const creates = (over: Partial<Task>) => {
      const what = anEdit({ after: aTask(over), fields: [] });
      return pendingParts(aChange({ kind: 'next_turn', what }), words);
    };
    expect(creates({})).toEqual([]);
    const days = { scheduled_date: '2026-12-24', scheduled_time: '09:30:00' };
    expect(creates({ ...days, deadline_date: '2026-12-31' })).toEqual([
      'Geplant für: Tag 2026-12-24, 09:30.',
      'Spätestens bis: Tag 2026-12-31.',
    ]);
    expect(creates({ resurface_date: '2027-01-02' })).toEqual([
      'Taucht wieder auf am: Tag 2027-01-02.',
    ]);
    // So of one you created yourself.
    const what = anEdit({ after: aTask({ ...days }), fields: [] });
    expect(pendingParts(aChange({ kind: 'create_task', what }), words)).toEqual([
      'Geplant für: Tag 2026-12-24, 09:30.',
    ]);
  });
});

describe('what the buttons say', () => {
  it('names what giving a change up costs', () => {
    const costs = (over: Partial<PendingChange>) => pendingDiscardMessage(aChange(over), words);
    expect(costs({})).toBe(
      'Deine Änderung an „Milch kaufen“ wird nicht mehr gesendet. ' +
        'Aperio zeigt dann wieder den Stand des Anbieters.',
    );
    expect(costs({ unsure: true })).toMatch(/schon angekommen\.$/);
    // Of what a part stands, it says what is asked next.
    expect(costs({ kind: 'create_event', unsure: true, in_part: true })).toBe(
      '„Zahnarzt“ wird nicht angelegt, und auf diesem Gerät geht es verloren. Ein Teil davon ' +
        'steht aber schon beim Anbieter. Aperio fragt dich dann, ob er dort wieder gelöscht ' +
        'werden soll.',
    );
    expect(costs({ kind: 'delete_task' })).toBe('„Milch kaufen“ wird nicht mehr gelöscht.');
    expect(costs({ state: 'refused' })).toBe(
      'Deine Änderung an „Milch kaufen“ geht verloren. Der Anbieter hat sie abgelehnt.',
    );
    for (const state of ['waiting', 'refused'] as const) {
      expect(costs({ kind: 'next_turn', state })).toBe(
        'Die nächste Fälligkeit von „Milch kaufen“ wird nicht angelegt.',
      );
      expect(costs({ kind: 'create_task', state })).toBe(
        '„Milch kaufen“ wird nicht angelegt, und auf diesem Gerät geht es verloren.',
      );
    }
  });

  it('says where something you moved is again once you give that up', () => {
    const costs = (over: Partial<PendingChange>) => pendingDiscardMessage(aChange(over), words);
    for (const state of ['waiting', 'refused'] as const) {
      const from = { list_id: 'list-2', of_series: false };
      expect(costs({ kind: 'create_task', state, origin: from })).toBe(
        '„Milch kaufen“ wird nicht verschoben und bleibt, wo es war. ' +
          'Unteraufgaben, die noch mit umziehen sollten, bleiben ebenfalls dort. ' +
          'Was du seitdem daran geändert hast, geht verloren.',
      );
      expect(costs({ kind: 'create_event', state, origin: from })).toBe(
        '„Zahnarzt“ wird nicht verschoben und bleibt, wo es war. ' +
          'Was du seitdem daran geändert hast, geht verloren.',
      );
      const origin = { ...from, of_series: true };
      expect(costs({ kind: 'create_event', state, origin })).toBe(
        '„Zahnarzt“ wird kein eigener Termin und steht wieder in der Serie, wie es war. ' +
          'Was du seitdem daran geändert hast, geht verloren.',
      );
    }
  });

  it('names both answers to a question', () => {
    const choices = (kind: PendingChange['kind']) => pendingChoices(aChange({ kind }), t);
    const provider = 'Stand des Anbieters behalten';
    expect(choices('edit_task')).toEqual({ mine: 'Meine Änderung senden', theirs: provider });
    expect(choices('delete_task')).toEqual({ mine: 'Trotzdem löschen', theirs: provider });
    expect(choices('next_turn')).toEqual({ mine: 'Trotzdem anlegen', theirs: 'Nicht anlegen' });
    expect(choices('create_task')).toEqual(choices('next_turn'));
    expect(choices('edit_contact')).toEqual(choices('edit_task'));
    expect(choices('delete_contact')).toEqual(choices('delete_task'));
    expect(choices('edit_event')).toEqual(choices('edit_task'));
    expect(choices('delete_event')).toEqual(choices('delete_task'));
    expect(choices('answer_event')).toEqual({ mine: 'Trotzdem senden', theirs: 'Nicht senden' });
  });

  it('names what goes out with the mail it asks for', () => {
    for (const [language, send, remove] of [
      ['de', 'Jetzt senden', 'Jetzt löschen'],
      ['en', 'Send now', 'Delete now'],
    ] as const) {
      const say = i18n.getFixedT(language) as PendingWords['t'];
      const mine = (kind: PendingChange['kind']) =>
        pendingChoices(aChange({ kind, mails: 'guests', asks_for_mail: true }), say).mine;
      expect([mine('edit_event'), mine('delete_event')]).toEqual([send, remove]);
    }
  });

  it('says where a change stands after you sent it, or that it is gone', () => {
    expect(retriedSentence(aChange({ state: 'landed' }), words)).toContain('angekommen');
    expect(retriedSentence(null, words)).toBe('Diese Änderung steht nicht mehr aus.');
  });

  it('says where a change stands that could not be handled', () => {
    const said = (list: PendingChanges | null) => standsNowSentence('change-1', list, words);
    const holding = (over: Partial<PendingChange>) => ({ accounts: [], changes: [aChange(over)] });
    expect(said(holding({ state: 'sending' }))).toBe('Wird gerade gesendet.');
    expect(said(holding({ id: 'other' }))).toBe('Diese Änderung steht nicht mehr aus.');
    expect(said(null)).toBe('Diese Änderung steht nicht mehr aus.');
    // An account you stopped is why.
    expect(said({ ...holding({}), accounts: [google({ paused: true })] })).toContain('pausiert');
  });

  it('says that yours goes out only where it does', () => {
    const said = (over: Partial<PendingChange>, paused = false) => {
      const list = { accounts: [google({ paused })], changes: [aChange(over)] };
      return decidedSentence(aChange(over), true, list, words);
    };
    const goes = 'Deine Änderung wird gesendet.';
    expect(said({})).toBe(goes);
    expect(said({ state: 'sending' })).toBe(goes);
    expect(said({ state: 'landed' })).toBe(goes);
    expect(said({ id: 'other' })).toBe(goes);
    expect(said({}, true)).toBe('Noch nicht gesendet, weil du dieses Konto pausiert hast.');
    expect(said({ hold: 'offline' })).toContain('nicht erreichbar');
    expect(said({ behind_another: true })).toMatch(/^Wartet, bis/);
    expect(said({ state: 'question' })).toContain('gelesen');
    expect(said({ state: 'refused' })).toMatch(/^Nicht gespeichert/);
  });

  it('says what becomes of both parts of a series that could not be split', () => {
    const cut = { kind: 'edit_event', of_split: true, what: anEventEdit() } as const;
    const list = (over: Partial<PendingChange>) => ({
      accounts: [google()],
      changes: [aChange({ ...cut, ...over })],
    });
    const none = { accounts: [google()], changes: [] };
    for (const since of ['uncut', 'uncut_told'] as const) {
      const said = (mine: boolean) =>
        decidedSentence(aChange({ ...cut, state: 'question', since }), mine, none, words);
      expect(said(true)).toBe('Beide Teile bleiben stehen.');
      expect(said(false)).toBe('Der neue Teil wird wieder gelöscht.');
    }
    // The old part is not ended, and what becomes of the new one is asked next.
    const dates = aChange({ ...cut, state: 'question', since: { dates: 2 } });
    const next = list({ state: 'question', since: 'uncut' });
    expect(decidedSentence(dates, false, next, words)).toMatch(/oder sollen beide stehen bleiben\?$/);
    expect(decidedSentence(dates, false, none, words)).toBe('Der Stand des Anbieters bleibt.');
    expect(decidedSentence(dates, true, none, words)).toBe('Deine Änderung wird gesendet.');
    // Nor is anything discarded where the end of the old part is given up.
    const dropped = aChange({ ...cut, state: 'waiting' });
    expect(discardedSentence(dropped, next, words)).toBe(decidedSentence(dates, false, next, words));
    expect(discardedSentence(dropped, none, words)).toBe('Änderung verworfen.');
  });

  it('says that a new part waits for the account of its old series', () => {
    const split = { kind: 'create_event', of_split: true, what: anEventEdit() } as const;
    const said = (paused: boolean) => {
      const old_series = { account_id: 'other', paused };
      return pendingStateText(aChange({ ...split, since: 'unread', old_series }), google(), words);
    };
    expect(said(true)).toBe('Noch nicht gesendet, weil du das Konto der alten Serie pausiert hast.');
    expect(said(false)).toMatch(/weil Aperio die Serie vorher noch einmal lesen muss\.$/);
  });

  it('drops no end of a series that may have arrived', () => {
    const cut = { kind: 'edit_event', of_split: true, what: anEventEdit() } as const;
    const canDrop = (over: Partial<PendingChange>) =>
      pendingActions(aChange({ ...cut, state: 'waiting', ...over })).discard;
    expect(canDrop({})).toBe(true);
    expect(canDrop({ unsure: true })).toBe(false);
    expect(canDrop({ unsure: true, of_split: false })).toBe(true);
    expect(canDrop({ unsure: true, kind: 'create_event' })).toBe(true);
  });

  it('says what holds an account, and nothing where nothing does', () => {
    expect(pendingAccountState(google(), words)).toBeNull();
    expect(pendingAccountState(google({ paused: true, hold: 'busy' }), words)).toBe(
      'Pausiert: Aperio schickt nichts, bis du das Konto fortsetzt.',
    );
    expect(pendingAccountState(google({ hold: 'busy', next_at_ms: 5 }), words)).toBe(
      'Der Anbieter ist ausgelastet. Nächster Versuch: 5 Uhr.',
    );
  });
});
