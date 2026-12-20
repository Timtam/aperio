import { describe, expect, it } from 'vitest';

import { replyOutcomeSentence, replyOutcomesSentence, type ReplyOutcome } from '@aperio/shared';
import i18n from '../i18n';
import { Facts } from '../testing/coreErrors';

/**
 * An answer older than the one entered last (RFC 5546 §2.1.5: the newer
 * version, then the later stamp) is said and not entered — in the order the
 * guest gave the answers, not the order the files were opened.
 */

const de = i18n.getFixedT('de') as unknown as (key: string, vars?: Record<string, unknown>) => string;
const en = i18n.getFixedT('en') as unknown as (key: string, vars?: Record<string, unknown>) => string;
const when = (iso: string) => `[${iso}]`;

const OLDER: ReplyOutcome = {
  guest: 'Lea',
  address: 'lea@example.org',
  status: 'accepted',
  title: 'Jour fixe',
  result: { kind: 'older' },
};

describe('replyOutcomeSentence — an older answer', () => {
  it('says the newer one stands', () => {
    expect(replyOutcomeSentence(OLDER, de, when)).toBe(
      'Lea hat zu „Jour fixe“ schon eine neuere Antwort gegeben. Diese ältere ist nicht eingetragen.',
    );
    expect(replyOutcomeSentence(OLDER, en, when)).toBe(
      'Lea has already sent a newer reply to “Jour fixe”. This older one was not entered.',
    );
  });

  it('names the occurrence it was for', () => {
    expect(
      replyOutcomeSentence({ ...OLDER, occurrence: '2026-12-08T09:00:00Z' }, de, when),
    ).toBe(
      'Lea hat für [2026-12-08T09:00:00Z] zu „Jour fixe“ schon eine neuere Antwort gegeben. Diese ältere ist nicht eingetragen.',
    );
  });
});

describe('replyOutcomeSentence — an answer the provider did not take (stage 2-3e)', () => {
  const turnedAway = (result: ReplyOutcome['result']): ReplyOutcome => ({ ...OLDER, result });

  it('says a busy provider in words, and to try again later', () => {
    const busy = turnedAway({ kind: 'provider_failed', error: Facts.busy({ waitSecs: 30 }) });
    expect(replyOutcomeSentence(busy, de, when)).toBe(
      'Die Antwort von Lea zu „Jour fixe“ ließ sich nicht eintragen: der Anbieter ist gerade ' +
        'ausgelastet. Versuche es später noch einmal.',
    );
    expect(replyOutcomeSentence(busy, en, when)).toBe(
      'The reply from Lea to “Jour fixe” could not be entered: the provider is busy right now. ' +
        'Try again later.',
    );
  });

  it("says any other error of the provider's by its reason, never its log text", () => {
    const lost = turnedAway({ kind: 'provider_failed', error: Facts.plain('network', 'offline') });
    expect(replyOutcomeSentence(lost, de, when)).toBe(
      'Die Antwort von Lea zu „Jour fixe“ ließ sich nicht eintragen: die Verbindung zum Anbieter ' +
        'ist gescheitert (offline).',
    );
    const refused = turnedAway({
      kind: 'provider_failed',
      error: Facts.refused('server-refused', 'HTTP 412'),
    });
    expect(replyOutcomeSentence(refused, de, when)).not.toMatch(/server-refused|class|\{/);
  });

  it('ends every sentence, so that several are said one after the other', () => {
    const store = turnedAway({ kind: 'failed', message: 'the reply gives no answer' });
    expect(replyOutcomeSentence(store, de, when)).toBe(
      'Die Antwort von Lea zu „Jour fixe“ ließ sich nicht eintragen: the reply gives no answer.',
    );
    expect(replyOutcomesSentence([store, OLDER], de, when)).toBe(
      'Die Antwort von Lea zu „Jour fixe“ ließ sich nicht eintragen: the reply gives no answer. ' +
        'Lea hat zu „Jour fixe“ schon eine neuere Antwort gegeben. Diese ältere ist nicht eingetragen.',
    );
  });
});
