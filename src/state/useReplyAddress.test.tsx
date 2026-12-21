import { describe, expect, it, vi } from 'vitest';
import { renderHook, waitFor } from '@testing-library/react';

/**
 * The addresses offered for the answers to an invitation sent as a file:
 * each account's own comes from `own_address_suggestion`, which answers a
 * waiting account from what it noted and asks only where nothing is known
 * (stage 1b-1b-5a, Toni 2026-12-21); the calendar the dialog is for is asked
 * as what you opened (G14).
 */

const state = vi.hoisted(() => ({
  asked: [] as string[],
  suggested: [] as string[],
}));

vi.mock('../api/client', () => ({
  getUserPref: async () => null,
  setUserPref: async () => {},
  calendarCurrentUserEmail: async (id: string) => {
    state.asked.push(id);
    return 'me@work.example';
  },
  ownAddressSuggestion: async (id: string) => {
    state.suggested.push(id);
    return id === 'c3' ? null : `me@${id}.example`;
  },
}));
const calendars = [
  { id: 'c1', account_id: 'work' },
  { id: 'c2', account_id: 'work' },
  { id: 'c3', account_id: 'home' },
  { id: 'c4', account_id: 'club' },
];
vi.mock('./calendarStoreContext', () => ({
  useCalendarStore: () => ({ calendars }),
}));

import { useReplyAddress } from './useReplyAddress';

describe('useReplyAddress', () => {
  it("offers each account's suggestion and asks only the calendar opened", async () => {
    const { result } = renderHook(() => useReplyAddress('c2'));
    await waitFor(() => expect(result.current.initial).toBe('me@work.example'));
    await waitFor(() => expect(result.current.known).toEqual(['me@c1.example', 'me@c4.example']));
    expect(state.asked).toEqual(['c2']);
    expect(state.suggested).toEqual(['c1', 'c3', 'c4']);
  });
});
