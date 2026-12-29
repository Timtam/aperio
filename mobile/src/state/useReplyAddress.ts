import { useCallback, useEffect, useState } from 'react';
import { hostCall, type ReplyAddress } from '@aperio/shared';

import { scheduleBackgroundPush } from '../api/syncTriggers';

/** Where the answers to an invitation sent as a file go: the address the field starts
 *  with, and those to choose from. */
export function useReplyAddress(calendarId: string): {
  /** `null` until read. */
  address: ReplyAddress | null;
  known: readonly string[];
  /** Offer it first the next time. */
  rememberUsed: (address: string) => Promise<void>;
} {
  const [address, setAddress] = useState<ReplyAddress | null>(null);
  const [known, setKnown] = useState<readonly string[]>([]);

  // Two questions: an account that takes its time holds only the second up.
  useEffect(() => {
    let live = true;
    void hostCall('reply_address', { calendar_id: calendarId })
      .catch(() => ({ first: '', own: null }))
      .then((it) => live && setAddress(it));
    return () => {
      live = false;
    };
  }, [calendarId]);
  useEffect(() => {
    let live = true;
    void hostCall('known_reply_addresses')
      .catch(() => [])
      .then((them) => live && setKnown(them));
    return () => {
      live = false;
    };
  }, []);

  const rememberUsed = useCallback(async (used: string) => {
    try {
      await hostCall('used_reply_address', { address: used });
      scheduleBackgroundPush();
    } catch {
      // A convenience: it is not offered first the next time.
    }
  }, []);

  return { address, known, rememberUsed };
}
