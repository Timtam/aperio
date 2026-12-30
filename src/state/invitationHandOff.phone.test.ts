import { describe, expect, it, vi } from 'vitest';

/**
 * How the phone hands an invitation file on (DESIGN-invitation-file.md, stage
 * 5), run here because the phone has no test runner: the mail composer with
 * the guests and the file, the share sheet where there is no mail account,
 * and nothing where the device cannot share either.
 *
 * Loaded through a path the type checker does not follow: the desktop's tsc
 * must not pull the phone's module graph in (CI has no mobile packages).
 */
const HAND_OFF_MODULE = '../../mobile/src/state/invitationHandOff';

interface Deps {
  isMailAvailable: () => Promise<boolean>;
  compose: (options: {
    recipients: string[];
    subject: string;
    attachments: string[];
  }) => Promise<{ status: string }>;
  canShare: () => Promise<boolean>;
  share: (content: { url: string; title: string }) => Promise<'shared' | 'dismissed' | 'unknown'>;
}
interface HandOff {
  handInvitationWith: (
    file: { path: string; mail: { recipients: { address: string }[] } },
    subject: string,
    deps: Deps,
  ) => Promise<{ kind: string; message?: string }>;
  fileUri: (path: string) => string;
}

const handOff = async () => (await import(/* @vite-ignore */ HAND_OFF_MODULE)) as HandOff;

const FILE = {
  path: '/data/user/0/app/cache/invitations/1/invite.ics',
  mail: { recipients: [{ address: 'ana@example.org' }, { address: 'bob@example.org' }] },
};

function deps(over: Partial<Deps> = {}): Deps {
  return {
    isMailAvailable: () => Promise.resolve(true),
    canShare: () => Promise.resolve(true),
    compose: vi.fn(() => Promise.resolve({ status: 'sent' })),
    share: vi.fn(() => Promise.resolve('shared' as const)),
    ...over,
  };
}

describe('the phone hands an invitation on', () => {
  it('opens a new mail to the guests with the file attached', async () => {
    const { handInvitationWith } = await handOff();
    const d = deps();
    expect(await handInvitationWith(FILE, 'Planning', d)).toEqual({ kind: 'sent' });
    expect(d.compose).toHaveBeenCalledWith({
      recipients: ['ana@example.org', 'bob@example.org'],
      subject: 'Planning',
      attachments: ['file:///data/user/0/app/cache/invitations/1/invite.ics'],
    });
    expect(d.share).not.toHaveBeenCalled();
  });

  it('says what the composer reports, and that Android reports nothing', async () => {
    const { handInvitationWith } = await handOff();
    const as = (status: string) => deps({ compose: () => Promise.resolve({ status }) });
    expect(await handInvitationWith(FILE, 'x', as('saved'))).toEqual({ kind: 'draft' });
    expect(await handInvitationWith(FILE, 'x', as('cancelled'))).toEqual({ kind: 'abandoned' });
    expect(await handInvitationWith(FILE, 'x', as('undetermined'))).toEqual({ kind: 'taken' });
  });

  it('offers the file through the share sheet where there is no mail account', async () => {
    const { handInvitationWith } = await handOff();
    const d = deps({ isMailAvailable: () => Promise.resolve(false) });
    expect(await handInvitationWith(FILE, 'Planning', d)).toEqual({ kind: 'shared' });
    expect(d.share).toHaveBeenCalledWith({
      url: 'file:///data/user/0/app/cache/invitations/1/invite.ics',
      title: 'Planning',
    });
    const dismissed = deps({
      isMailAvailable: () => Promise.resolve(false),
      share: () => Promise.resolve('dismissed' as const),
    });
    expect(await handInvitationWith(FILE, 'Planning', dismissed)).toEqual({ kind: 'abandoned' });
    // Android's sheet says nothing of what became of the file (review round
    // 3, finding 10).
    const silent = deps({
      isMailAvailable: () => Promise.resolve(false),
      share: () => Promise.resolve('unknown' as const),
    });
    expect(await handInvitationWith(FILE, 'Planning', silent)).toEqual({ kind: 'offered' });
  });

  it('says so where the device can neither mail nor share', async () => {
    const { handInvitationWith } = await handOff();
    const d = deps({
      isMailAvailable: () => Promise.resolve(false),
      canShare: () => Promise.resolve(false),
    });
    expect(await handInvitationWith(FILE, 'Planning', d)).toEqual({ kind: 'unsupported' });
    expect(d.share).not.toHaveBeenCalled();
  });

  it('says so where nothing opened', async () => {
    const { handInvitationWith } = await handOff();
    const d = deps({ compose: () => Promise.reject(new Error('no activity')) });
    const failed = { kind: 'failed', message: 'no activity' };
    expect(await handInvitationWith(FILE, 'Planning', d)).toEqual(failed);
  });

  it('leaves a URI as it is', async () => {
    const { fileUri } = await handOff();
    expect(fileUri('file:///x/invite.ics')).toBe('file:///x/invite.ics');
  });
});
