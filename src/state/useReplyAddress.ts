import { useCallback, useEffect, useState } from 'react';
import {
  knownReplyAddresses,
  parseAddressList,
  REPLY_ADDRESSES_PREF,
  replyToPrefKey,
  withUsedAddress,
} from '@aperio/shared';

import {
  calendarCurrentUserEmail,
  getUserPref,
  ownAddressSuggestion,
  setUserPref,
} from '../api/client';
import { useCalendarStore } from './calendarStoreContext';

/**
 * Where the answers to an invitation sent as a file go (E9): the calendar's
 * own setting, else its account's address; and the addresses to choose from
 * — every account's own, then those used before (a synced list). An account
 * waiting out a wait its provider named offers the address noted last and is
 * asked only where none is known (stage 1b-1b-5a); the calendar itself is
 * asked, as what you opened (G14).
 */
export function useReplyAddress(calendarId: string): {
  /** The address the field opens with; `null` until read, `''` if none. */
  initial: string | null;
  known: string[];
  /** Put `address` in front of the addresses used before. */
  rememberUsed: (address: string) => Promise<void>;
} {
  const { calendars } = useCalendarStore();
  const [initial, setInitial] = useState<string | null>(null);
  const [accountAddresses, setAccountAddresses] = useState<(string | null)[]>([]);
  const [used, setUsed] = useState<string[]>([]);

  useEffect(() => {
    let live = true;
    const quietly = <T,>(p: Promise<T>, fallback: T) => p.catch(() => fallback);
    void Promise.all([
      quietly(getUserPref(replyToPrefKey(calendarId)), null),
      quietly(calendarCurrentUserEmail(calendarId), null),
      quietly(getUserPref(REPLY_ADDRESSES_PREF), null),
    ]).then(([setting, own, list]) => {
      if (!live) return;
      setInitial(setting?.trim() || own?.trim() || '');
      setUsed(parseAddressList(list));
    });
    return () => {
      live = false;
    };
  }, [calendarId]);

  // One calendar per account answers for the account's address.
  const accountKeys = [...new Set(calendars.map((c) => c.account_id))]
    .map((account) => calendars.find((c) => c.account_id === account)?.id)
    .filter((id): id is string => id != null)
    .join('\n');
  useEffect(() => {
    let live = true;
    const ids = accountKeys === '' ? [] : accountKeys.split('\n');
    void Promise.all(ids.map((id) => ownAddressSuggestion(id).catch(() => null))).then(
      (addresses) => {
        if (live) setAccountAddresses(addresses);
      },
    );
    return () => {
      live = false;
    };
  }, [accountKeys]);

  const rememberUsed = useCallback(
    async (address: string) => {
      const next = withUsedAddress(used, address);
      setUsed(next);
      try {
        await setUserPref(REPLY_ADDRESSES_PREF, JSON.stringify(next));
      } catch {
        // A convenience: the address is offered again only on this run.
      }
    },
    [used],
  );

  return { initial, known: knownReplyAddresses(accountAddresses, used), rememberUsed };
}
