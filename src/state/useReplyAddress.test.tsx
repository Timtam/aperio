import { describe, expect, it, vi } from 'vitest';
import { renderHook, waitFor } from '@testing-library/react';
import { installHost } from '@aperio/shared';

import { hostThat } from '../testing/host';

/** The addresses for the answers to an invitation sent as a file. An account that takes
 *  its time must not hold up what the field starts with, nor the other way round. */

vi.mock('../../mobile/src/api/syncTriggers', () => ({ scheduleBackgroundPush: vi.fn() }));

const PHONE = '../../mobile/src/state/useReplyAddress';

describe.each([
  ['the desktop', './useReplyAddress'],
  ['the phone', PHONE],
])('useReplyAddress of %s', (_, path) => {
  it('shows each answer when it is there', async () => {
    const { useReplyAddress } = (await import(
      /* @vite-ignore */ path
    )) as typeof import('./useReplyAddress');
    let answer = (_known: string[]) => {};
    installHost(
      hostThat({
        reply_address: ({ calendar_id }) => ({ first: `team@${calendar_id}`, own: 'me@c2' }),
        known_reply_addresses: () => new Promise((resolve) => (answer = resolve)),
      }),
    );
    const { result } = renderHook(() => useReplyAddress('c2'));
    expect(result.current.address).toBeNull();
    await waitFor(() =>
      expect(result.current.address).toEqual({ first: 'team@c2', own: 'me@c2' }),
    );
    expect(result.current.known).toEqual([]);
    answer(['me@c2', 'me@c4']);
    await waitFor(() => expect(result.current.known).toEqual(['me@c2', 'me@c4']));
  });

  it('starts with an empty field where nothing is answered', async () => {
    const { useReplyAddress } = (await import(
      /* @vite-ignore */ path
    )) as typeof import('./useReplyAddress');
    installHost(hostThat({}));
    const { result } = renderHook(() => useReplyAddress('c2'));
    await waitFor(() => expect(result.current.address).toEqual({ first: '', own: null }));
    // A convenience only: that it could not be noted stops nothing.
    await result.current.rememberUsed('me@c2');
  });
});
