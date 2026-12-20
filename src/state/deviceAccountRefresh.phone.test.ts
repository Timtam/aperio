// @vitest-environment node
// Node, not jsdom: CI's frontend job has no mobile/node_modules (see
// backgroundRoundLanguage.phone.test.ts).
import { readFileSync } from 'node:fs';

import { beforeEach, describe, expect, it, vi } from 'vitest';

/**
 * After the system granted access to the device's calendars, the phone forces
 * a pass for its device accounts only: a forced pass over every account asked
 * one waiting out a wait its provider named too (stage 1b-1b-5c, G1). The
 * phone has no test runner of its own, so its module runs here.
 */

const state = vi.hoisted(() => ({
  accounts: [] as { id: string; adapter_kind: string }[],
  calls: [] as string[],
}));

vi.mock('../../mobile/src/api/accounts', () => ({
  ADAPTER_KIND_DEVICE_CALENDAR: 'device_calendar',
  listAccounts: async () => state.accounts,
}));
vi.mock('../../mobile/src/api/sync', () => ({
  refreshAccountCache: async (id: string) => {
    state.calls.push(`forced ${id}`);
  },
  refreshExternalCacheInBackground: async () => {
    state.calls.push('automatic');
  },
  refreshExternalCache: async () => {
    state.calls.push('forced all');
  },
}));

import { refreshDeviceAccountCaches } from '../../mobile/src/state/deviceAccountRefresh';

describe('the reload after the device calendars were granted (1b-1b-5c)', () => {
  beforeEach(() => {
    state.calls = [];
  });

  it('forces the device accounts only', async () => {
    state.accounts = [
      { id: 'google-1', adapter_kind: 'google' },
      { id: 'device-1', adapter_kind: 'device_calendar' },
      { id: 'ews-1', adapter_kind: 'ews' },
    ];
    await refreshDeviceAccountCaches();
    expect(state.calls).toEqual(['forced device-1']);
  });

  it('runs an automatic round where there is no device account', async () => {
    state.accounts = [{ id: 'google-1', adapter_kind: 'google' }];
    await refreshDeviceAccountCaches();
    expect(state.calls).toEqual(['automatic']);
  });
});

describe('joining a dataset on the phone (1b-1b-5c)', () => {
  // The component needs React Native to render, so its source is read: the
  // accounts that came with the dataset are warmed by the host in an
  // automatic round (`register_synced_accounts`), and the form forces none.
  it('forces no account', () => {
    const form = readFileSync('mobile/src/components/sync/SyncTargetSchemaForm.tsx', 'utf8');
    expect(form).toMatch(/acceptRemoteDatasetValues\(/);
    expect(form).not.toMatch(/refreshExternalCache\b/);
    expect(form).not.toMatch(/refreshAccountCache\b/);
  });
});
