import { afterEach, describe, expect, it, vi } from 'vitest';

import { installHost, invitationOf, isMailAddress, replyAddressOffers } from '@aperio/shared';

import i18n from '../i18n';
import { offered } from '@aperio/shared/testing/invitationSend';
import { anEvent } from '@aperio/shared/testing/items';
import { refused } from '@aperio/shared/testing/removals';

const t = (key: string, vars?: Record<string, unknown>): string => i18n.t(key, vars);

describe('the address for the answers', () => {
  it('is read as one mail address', () => {
    expect(isMailAddress(' me@example.com ')).toBe(true);
    expect(isMailAddress('Me <me@example.com>')).toBe(false);
    expect(isMailAddress('me at example.com')).toBe(false);
    expect(isMailAddress('')).toBe(false);
  });

  it('is offered where it holds what is typed', () => {
    const known = ['me@example.com', 'team@example.com'];
    expect(replyAddressOffers(known, 'team')).toEqual(['team@example.com']);
    // The one already in the field is not offered again.
    expect(replyAddressOffers(known, 'me@example.com')).toEqual([]);
    expect(replyAddressOffers(known, '')).toEqual(known);
  });
});

describe('the invitation you ask for', () => {
  const asked = vi.fn<[string, string], Promise<string>>();
  const hostSays = (answer: unknown) => {
    asked.mockResolvedValue(JSON.stringify(answer));
    const before = installHost((name, args) => asked(name, args));
    stop = () => void installHost(before);
  };
  let stop = () => {};
  afterEach(() => {
    stop();
    asked.mockReset();
  });
  const OCCURRENCE = anEvent({
    id: 'ev-1@2026-12-14T09:00:00.000Z',
    series_id: 'ev-1',
    occurrence_start: '2026-12-14T09:00:00.000Z',
  } as Parameters<typeof anEvent>[0]);

  it('is that of the series', async () => {
    const mail = offered('Jetzt verschicken?');
    hostSays({ ok: { step: 'done', ...mail } });
    const answer = await invitationOf(OCCURRENCE, t, 'de');
    expect(answer).toEqual({ offers: [expect.objectContaining(mail)] });
    const [name, args] = asked.mock.calls[0];
    expect([name, JSON.parse(args)]).toEqual([
      'invitation_of',
      { id: 'ev-1', calendar_id: OCCURRENCE.calendar_id },
    ]);
  });

  it('says why there is none', async () => {
    hostSays({ ok: refused('Der Termin ist weg.') });
    expect(await invitationOf(OCCURRENCE, t, 'de')).toEqual({ why: 'Der Termin ist weg.' });
    hostSays({ error: { code: 'internal', message: 'kaputt' } });
    const broken = await invitationOf(OCCURRENCE, t, 'de');
    expect('why' in broken && broken.why).toMatch(/^Das hat nicht geklappt/);
  });
});
