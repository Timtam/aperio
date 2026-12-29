import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderHook, waitFor } from '@testing-library/react';

import { hostTold } from '@aperio/shared';

vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../api/client', () => ({
  getContactsSyncStatus: async () => ({ last_synced_at: null, in_flight: true }),
  syncContactsNow: async () => true,
}));

import { registerDataReloadSink } from './dataReloadBus';
import { useContactSync } from './useContactSync';

afterEach(() => registerDataReloadSink(null));

/** A pass over the contacts may have found a new address book. The contacts ask for every
 *  book but those not ticked: they must not before the new one is known, or a directory
 *  nobody ticked is read in full. */
describe('the end of a pass over the contacts', () => {
  it('has the address books read before the contacts', async () => {
    const asked: (readonly string[])[] = [];
    registerDataReloadSink((scopes) => void asked.push(scopes));
    const { result } = renderHook(useContactSync);
    await waitFor(() => expect(result.current.status?.in_flight).toBe(true));
    hostTold({
      kind: 'contacts_synced',
      of: { last_synced_at: '2026-12-29T06:00:00Z', in_flight: false },
    });
    expect(asked).toEqual([['contact_lists', 'contacts']]);
    await waitFor(() => expect(result.current.status?.in_flight).toBe(false));
  });
});
