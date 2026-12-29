import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { hostTold } from '@aperio/shared';

import type * as Client from '../api/client';

// A refusal of the host says what it was in its code, and "Sync now" reads that
// like every other sync sentence.

const syncNow = vi.fn<[], Promise<never>>();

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

const refusal = (code: string, message: string) => Object.assign(new Error(message), { code });

describe('a manual sync that failed', () => {
  it.each([
    ['network', 'dialogs.settings.sync.errorNetwork'],
    ['already_running', 'dialogs.settings.sync.errorAlreadyRunning'],
  ])('says %s in words', async (code, key) => {
    syncNow.mockRejectedValueOnce(refusal(code, 'the host said so'));
    const { result } = renderHook(() => useSync());
    await act(() => result.current.triggerSync());
    expect(i18n.exists(key)).toBe(true);
    expect(result.current.lastError).toBe(i18n.t(key as never));
    expect(result.current.triggering).toBe(false);
  });

  it('says what ended a round of its own in words too', () => {
    const { result } = renderHook(() => useSync());
    const error = 'authentication failed: host key mismatch for nas:22';
    act(() =>
      hostTold({
        kind: 'sync_status',
        of: {
          configured: true,
          in_flight: false,
          last_synced_at: null,
          interval_minutes: 5,
          e2e_enabled: false,
          schema_too_old: false,
          min_app_version_required: null,
          sustained_failure: false,
          stale_device_since: null,
          last_error_code: 'host_key_changed',
          report: null,
          error,
        },
      }),
    );
    const key = 'dialogs.settings.sync.adapterSftpHostKeyMismatch';
    expect(result.current.lastError).toBe(i18n.t(key as never));
  });

  it("keeps the host's own words for what has no sentence", async () => {
    syncNow.mockRejectedValueOnce(refusal('protocol', 'json: line 3'));
    const { result } = renderHook(() => useSync());
    await act(() => result.current.triggerSync());
    expect(result.current.lastError).toBe('json: line 3');
  });
});
