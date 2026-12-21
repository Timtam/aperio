import { describe, expect, it } from 'vitest';

import {
  afterAnnouncing,
  leadingCause,
  namedByPassEnd,
  passEndSentence,
  refreshErrorRowText,
  toAnnounce,
  withheldPhrase,
  withheldSince,
  withSpoken,
  type ContainerRefreshError,
  type FailingAccount,
  type RefreshCause,
} from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de');
const en = i18n.getFixedT('en');

const RANK: Record<RefreshCause, number> = { other: 0, busy: 1, auth: 2, access: 3 };
const row = (account_id: string, cause: RefreshCause) => ({ account_id, cause, rank: RANK[cause] });
const failing = (name: string, cause: RefreshCause): FailingAccount => ({
  account_id: name.toLowerCase(),
  name,
  cause,
  rank: RANK[cause],
});

describe('which cause a surface for several accounts leads with', () => {
  it('reads the core rank off, access before auth before anything else', () => {
    expect(leadingCause([])).toBeNull();
    expect(leadingCause([row('a', 'other'), row('b', 'auth')])).toBe('auth');
    expect(leadingCause([row('a', 'auth'), row('b', 'access'), row('c', 'other')])).toBe('access');
  });
});

describe('what a growth announcement still has to name', () => {
  it('names a new failure and one that grew worse, never one that eased', () => {
    const said = new Map([
      ['a', RANK.other],
      ['b', RANK.access],
    ]);
    const now = [row('a', 'auth'), row('b', 'other'), row('c', 'other')];
    expect(toAnnounce(now, said).map((r) => r.account_id)).toEqual(['a', 'c']);
  });

  it('keeps the most severe cause said while an account fails, and forgets one that cleared', () => {
    const said = new Map([
      ['a', RANK.access],
      ['gone', RANK.auth],
    ]);
    const next = afterAnnouncing([row('a', 'other'), row('b', 'auth')], said);
    expect([...next]).toEqual([
      ['a', RANK.access],
      ['b', RANK.auth],
    ]);
    // Easing back and worsening again to what was said is not news.
    expect(toAnnounce([row('a', 'access')], next)).toEqual([]);
  });

  it('does not name again what the closing sentence already named', () => {
    const said = withSpoken(new Map(), [failing('Work', 'access')]);
    expect(toAnnounce([row('work', 'access')], said)).toEqual([]);
  });

  it('still says a cause that grew worse, which the closing sentence does not name', () => {
    // "except: Work" names the account, not that its password failed now.
    const before = new Map([['work', RANK.other]]);
    const said = withSpoken(before, [failing('Work', 'auth')]);
    expect(toAnnounce([row('work', 'auth')], said).map((r) => r.account_id)).toEqual(['work']);
  });

  it('counts as named only what the sentence named', () => {
    const all = [failing('Arbeit', 'auth')];
    expect(namedByPassEnd({ failing: all, all_failed: false })).toEqual(all);
    // "Nothing could be updated" names nobody: the warning with its cause
    // still follows.
    expect(namedByPassEnd({ failing: all, all_failed: true })).toEqual([]);
    expect(namedByPassEnd(null)).toEqual([]);
  });
});

describe('the sentence that ends a warm pass', () => {
  it('names the accounts left not current, in name order', () => {
    const outcome = {
      failing: [failing('Zuhause', 'other'), failing('Arbeit', 'access')],
      all_failed: false,
    };
    expect(passEndSentence(outcome, de)).toBe(
      'Externe Daten aktualisiert, außer: Arbeit und Zuhause.',
    );
    expect(passEndSentence(outcome, en)).toBe(
      'External data updated, except: Arbeit and Zuhause.',
    );
  });

  it('says plainly when nothing is left undone', () => {
    expect(passEndSentence({ failing: [], all_failed: false }, de)).toBe(
      'Externe Daten aktualisiert.',
    );
  });

  it('claims nothing when the outcome could not be read', () => {
    expect(passEndSentence(null, de)).toBe('Aktualisierung externer Daten beendet.');
  });

  it('does not claim an update when every account failed', () => {
    expect(passEndSentence({ failing: [failing('Arbeit', 'other')], all_failed: true }, de)).toBe(
      'Externe Daten konnten nicht aktualisiert werden.',
    );
  });

  it('only ends the refresh when nothing was read and nothing is confirmed yet', () => {
    // A cold-start blip: no warning follows, and nothing shows it.
    expect(passEndSentence({ failing: [], all_failed: true }, de)).toBe(
      'Aktualisierung externer Daten beendet.',
    );
  });
});

describe('the one line for a withheld account', () => {
  const error = (
    scope: string,
    cause: RefreshCause,
    last_success_at: string | null,
  ): ContainerRefreshError => ({
    scope,
    container_id: '',
    container_name: null,
    error: 'access-not-granted',
    last_success_at,
    cause,
  });

  it('names each withheld family once, and nothing else', () => {
    const errors = [
      error('task_lists', 'access', null),
      error('calendars', 'access', null),
      error('contacts', 'other', null),
    ];
    // Only the device account is ever withheld; its task lists are the
    // phone's reminders, named as every other device-access text names them.
    expect(withheldPhrase(errors, de)).toBe('die Kalender und die Erinnerungen');
    expect(withheldPhrase([error('events', 'other', null)], de)).toBe('die Daten dieses Kontos');
  });

  it('dates the data by the oldest withheld success', () => {
    const errors = [
      error('calendars', 'access', '2026-09-20T10:00:00Z'),
      error('task_lists', 'access', '2026-09-18T08:00:00Z'),
      error('contacts', 'other', '2026-01-01T00:00:00Z'),
    ];
    expect(withheldSince(errors)).toBe('2026-09-18T08:00:00Z');
    expect(withheldSince([error('calendars', 'access', null)])).toBeNull();
    // Reminders never read: the line must not date them by the calendars.
    expect(
      withheldSince([
        error('calendars', 'access', '2026-09-18T08:00:00Z'),
        error('task_lists', 'access', null),
      ]),
    ).toBeNull();
  });
});

describe('a busy provider on the refresh surfaces (decisions 271, 272)', () => {
  it('ranks busy between anything else and a login problem', () => {
    expect(leadingCause([row('a', 'other'), row('b', 'busy')])).toBe('busy');
    expect(leadingCause([row('a', 'busy'), row('b', 'auth')])).toBe('auth');
    // other to busy is news; busy to other is not; busy to auth is.
    expect(toAnnounce([row('w', 'busy')], new Map([['w', RANK.other]]))).toHaveLength(1);
    expect(toAnnounce([row('w', 'other')], new Map([['w', RANK.busy]]))).toHaveLength(0);
    expect(toAnnounce([row('w', 'auth')], new Map([['w', RANK.busy]]))).toHaveLength(1);
  });

  it('says a busy row in words, never its recorded token', () => {
    const clamp = (raw: string) => `<${raw}>`;
    const busy = { cause: 'busy' as const, error: 'access denied: provider-busy: http-429' };
    expect(refreshErrorRowText(busy, 'Der Anbieter ist ausgelastet.', clamp)).toBe(
      'Der Anbieter ist ausgelastet.',
    );
    expect(refreshErrorRowText({ cause: 'other', error: 'down' }, 'x', clamp)).toBe('<down>');
  });

  it('has every busy sentence in both languages, the phone saying when it tries again', () => {
    for (const key of [
      'sidebar.tree.refreshErrorBusy',
      'dialogs.accounts.refreshErrors.announceBusy',
      'dialogs.accounts.refreshErrors.busyHint',
      'dialogs.accounts.refreshErrors.busyEntry',
      'refreshErrors.announceBusy',
      'refreshErrors.bannerBusy',
      'refreshErrors.busyHint',
      'refreshErrors.busyEntry',
    ]) {
      expect(i18n.exists(key, { lng: 'de' }), key).toBe(true);
      expect(i18n.exists(key, { lng: 'en' }), key).toBe(true);
      expect(de(key), key).not.toBe(en(key));
      // No duration (decision 278), in either language.
      expect(de(key), key).not.toMatch(/\d/);
      expect(en(key), key).not.toMatch(/\d/);
    }
    expect(de('refreshErrors.busyHint')).toMatch(/wenn du die App wieder öffnest/);
    expect(de('dialogs.accounts.refreshErrors.busyHint')).toMatch(/von selbst erneut/);
    // Both devices try again by themselves; neither says when (review round
    // 2 of #344: reopening the app asks nothing while a named wait holds).
    for (const key of [
      'refreshErrors.announceBusy',
      'dialogs.accounts.refreshErrors.announceBusy',
    ]) {
      expect(de(key), key).toMatch(/von selbst erneut/);
      expect(en(key), key).toMatch(/tries again by itself/);
    }
    // A named wait is sat out first (stage 1b-1b-4), on both devices.
    for (const key of ['refreshErrors.busyHint', 'dialogs.accounts.refreshErrors.busyHint']) {
      expect(de(key), key).toMatch(/Wartezeit genannt, erst wenn sie vorbei ist/);
      expect(en(key), key).toMatch(/if the provider named a wait, only once it is over/);
    }
  });
});
