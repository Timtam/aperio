import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type * as Client from '../api/client';

// The host rejects a command with `{ code, message }`, no `Error`. "Sync now"
// showed that as "[object Object]" where every other sync sentence reads its
// code.

const syncNow = vi.fn<[], Promise<never>>();

vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({
    mode: { kind: 'none' },
    openSyncSchemaTooOld: vi.fn(),
    openSyncStaleResume: vi.fn(),
  }),
}));
vi.mock('../api/client', async (original) => ({
  ...(await original<typeof Client>()),
  getSyncStatus: () => Promise.resolve(null),
  getSyncConflictsCount: () => Promise.resolve(0),
  syncNow: () => syncNow(),
}));

import i18n from '../i18n';
import { useSync } from './useSync';

describe('a manual sync that failed', () => {
  it.each([
    ['network', 'dialogs.settings.sync.errorNetwork'],
    ['already_running', 'dialogs.settings.sync.errorAlreadyRunning'],
  ])('says %s in words', async (code, key) => {
    syncNow.mockRejectedValueOnce({ code, message: 'the host said so' });
    const { result } = renderHook(() => useSync());
    await act(() => result.current.triggerSync());
    expect(i18n.exists(key)).toBe(true);
    expect(result.current.lastError).toBe(i18n.t(key as never));
    expect(result.current.triggering).toBe(false);
  });

  it("keeps the host's own words for what has no sentence", async () => {
    syncNow.mockRejectedValueOnce({ code: 'protocol', message: 'json: line 3' });
    const { result } = renderHook(() => useSync());
    await act(() => result.current.triggerSync());
    expect(result.current.lastError).toBe('json: line 3');
  });
});
