import { describe, expect, it } from 'vitest';

import { replyOutcomeSentence, type ReplyOutcome } from '@aperio/shared';
import i18n from '../i18n';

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
