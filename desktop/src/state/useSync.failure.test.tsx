import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { hostTold, type SyncStanding } from '@aperio/shared';

import type * as Client from '../api/client';
import { keyed } from '@aperio/shared/testing/removals';
import { aReport, aStanding, failedWith, newsOf } from '@aperio/shared/testing/syncStanding';

// What "Sync now" says of its round, and what follows from any round.

const h = vi.hoisted(() => ({
  standing: null as unknown,
  announce: vi.fn(),
  notify: vi.fn(() => Promise.resolve()),
  nudge: vi.fn(),
  mode: { kind: 'none' },
  tooOld: vi.fn(),
  staleResume: vi.fn(),
}));
const syncNow = vi.fn<[], Promise<unknown>>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string) =>
    Promise.resolve(command === 'get_sync_status' ? h.standing : null),
}));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({
    mode: h.mode,
    openSyncSchemaTooOld: h.tooOld,
    openSyncStaleResume: h.staleResume,
  }),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('./notify', () => ({ notify: h.notify }));
vi.mock('./dataReloadBus', () => ({ nudgeDataReload: h.nudge }));
vi.mock('../api/client', async (original) => ({
  ...(await original<typeof Client>()),
  syncNow: () => syncNow(),
}));

import i18n from '../i18n';
import { useSyncNews, useSyncRound, useSyncStanding } from './useSync';

const refusal = (code: string, message: string) => Object.assign(new Error(message), { code });
const sentence = (key: string) => {
  expect(i18n.exists(`dialogs.settings.sync.${key}`)).toBe(true);
  return i18n.t(`dialogs.settings.sync.${key}` as never) as string;
};
const tell = (standing: SyncStanding, over?: Parameters<typeof newsOf>[1]) =>
  act(async () => hostTold({ kind: 'sync_status', of: newsOf(standing, over) }));

afterEach(() => {
  vi.clearAllMocks();
  h.mode = { kind: 'none' };
});

/** The hook, once it knows how the sync stands. */
async function shown() {
  h.standing = aStanding();
  const { result } = renderHook(() => ({ round: useSyncRound(), standing: useSyncStanding() }));
  await waitFor(() => expect(result.current.standing).not.toBeNull());
  return result;
}

describe('a manual sync that failed', () => {
  it.each([
    ['network', 'errorNetwork'],
    ['already_running', 'errorAlreadyRunning'],
  ])('says %s in words', async (code, key) => {
    syncNow.mockRejectedValueOnce(refusal(code, 'the host said so'));
    const result = await shown();
    await act(() => result.current.round.triggerSync());
    expect(result.current.round.failure).toBe(sentence(key));
    expect(result.current.round.triggering).toBe(false);
  });

  it("keeps the host's own words for what has no sentence", async () => {
    syncNow.mockRejectedValueOnce(refusal('protocol', 'json: line 3'));
    const result = await shown();
    await act(() => result.current.round.triggerSync());
    expect(result.current.round.failure).toBe('json: line 3');
  });

  it('is over once a round went well', async () => {
    syncNow.mockRejectedValueOnce(refusal('already_running', 'one runs'));
    const result = await shown();
    await act(() => result.current.round.triggerSync());
    // That one begins says nothing yet.
    await tell(aStanding({ in_flight: true, tone: 'uploading' }));
    expect(result.current.round.failure).toBe(sentence('errorAlreadyRunning'));
    await tell(aStanding(), { report: aReport({ applied: 3 }) });
    expect(result.current.round.failure).toBeNull();
    expect(result.current.round.lastReport?.applied).toBe(3);
  });

  it('is not what a round of its own failed for', async () => {
    const result = await shown();
    const failed = failedWith('host_key_changed', 'hostKeyChanged', 'adapterSftpHostKeyMismatch');
    await tell(failed);
    expect(result.current.round.failure).toBeNull();
    expect(result.current.standing).toEqual(failed);
  });
});

describe('what follows from a round', () => {
  it('says what the host says, and nothing else', async () => {
    h.standing = aStanding();
    renderHook(() => useSyncNews());
    await tell(aStanding(), { report: aReport() });
    expect(h.announce).not.toHaveBeenCalled();
    expect(h.nudge).not.toHaveBeenCalled();

    const said = keyed('syncStatus.announceSynced');
    await tell(aStanding(), { report: aReport({ applied: 2 }), said });
    expect(h.announce.mock.calls).toEqual([['Synchronisation abgeschlossen.', 'polite']]);
    expect(h.nudge).toHaveBeenCalledTimes(1);

    const failed = failedWith('network', 'noConnection', 'errorNetwork');
    const why = { message: failed.failure };
    await tell(failed, {
      said: [{ key: 'syncStatus.announceFailure', slots: why }],
      urgent: true,
    });
    expect(h.announce).toHaveBeenLastCalledWith(
      'Sync fehlgeschlagen: Netzwerkfehler.',
      'assertive',
    );
  });

  it('notifies of each conflict once', async () => {
    h.standing = aStanding();
    renderHook(() => useSyncNews());
    const conflicted = aStanding({ conflicts: 1, tone: 'conflict', needs_you: true });
    await tell(conflicted, { report: aReport({ conflicts: 1 }) });
    await tell(conflicted, { report: aReport() });
    expect(h.notify).toHaveBeenCalledTimes(1);
  });

  it('opens the notice of an update once no other dialog is open', async () => {
    h.standing = aStanding();
    h.mode = { kind: 'event' };
    const { rerender } = renderHook(() => useSyncNews());
    const outdated = keyed('syncStatus.outdated');
    const tooOld = aStanding({ schema_too_old: true, outdated });
    await tell(tooOld);
    expect(h.tooOld).not.toHaveBeenCalled();
    h.mode = { kind: 'none' };
    rerender();
    expect(h.tooOld).toHaveBeenCalledWith(outdated);
    // Closed, it stays closed.
    h.mode = { kind: 'about' };
    rerender();
    h.mode = { kind: 'none' };
    rerender();
    expect(h.tooOld).toHaveBeenCalledTimes(1);
  });
});
