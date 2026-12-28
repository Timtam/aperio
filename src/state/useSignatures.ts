import { useCallback, useEffect, useRef, useState } from 'react';

import { parseSignatures, signatureWriter, type Signature } from '@aperio/shared';

import { getUserPref, setUserPref } from '../api/client';
import { useUserPrefsChanged } from './useUserPrefsChanged';

/**
 * The user's signature blocks, and which one a calendar reaches for.
 *
 * Stored in the SYNCED `user_prefs` rather than in a table of their own —
 * `calendar.<id>.defaultReminders` next door already keeps a JSON list there,
 * and this is the same shape of data: a handful of rows the user edits rarely
 * and reads often. A table would have bought per-row merge across devices at
 * the cost of a migration, three sync events, a snapshot field and fourteen FFI
 * methods, for a list most people will change twice a year.
 *
 * The cost is honest and worth naming: two devices editing DIFFERENT signatures
 * between two sync rounds keep the later write whole, not a merge of both.
 */

const LIST_KEY = 'signatures.list';
/** Which signature a calendar offers. Per calendar, like default reminders. */
const bindingKey = (calendarId: string) => `calendar.${calendarId}.signature`;

const changeStored = signatureWriter(
  () => getUserPref(LIST_KEY),
  (raw) => setUserPref(LIST_KEY, raw),
);

export interface SignatureStore {
  signatures: Signature[];
  loading: boolean;
  /** Change the stored list. Rejects, with nothing written, where the list
   *  could not be read. */
  save: (change: (stored: Signature[]) => Signature[]) => Promise<void>;
  /** The signature bound to `calendarId`, or null when it has none. */
  forCalendar: (calendarId: string) => Signature | null;
  /** Bind (or, with null, unbind) a calendar's signature. */
  bind: (calendarId: string, signatureId: string | null) => Promise<void>;
}

export function useSignatures(calendarIds: readonly string[] = []): SignatureStore {
  const [signatures, setSignatures] = useState<Signature[]>([]);
  const [bindings, setBindings] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(true);
  // The ids as a stable string, so the effect re-runs when the SET changes
  // rather than on every render that rebuilds the array.
  const idsKey = [...calendarIds].sort().join(' ');
  // Bumped when a sync round wrote our keys, so the read below re-runs: the
  // list is read once per mount otherwise, and a signature that arrived from
  // another device would sit in SQLite while this panel showed the old set.
  const [syncedVersion, setSyncedVersion] = useState(0);
  // Bumped by every local write that landed. A re-read that started before it
  // must not put the list from before the write back (the mobile store keeps
  // the same guard).
  const writeGeneration = useRef(0);
  useUserPrefsChanged(
    [LIST_KEY, ...(idsKey === '' ? [] : idsKey.split(' ')).map(bindingKey)],
    () => setSyncedVersion((n) => n + 1),
  );

  useEffect(() => {
    let cancelled = false;
    const generation = writeGeneration.current;
    void (async () => {
      try {
        const raw = await getUserPref(LIST_KEY);
        if (!cancelled && generation === writeGeneration.current) {
          setSignatures(parseSignatures(raw));
        }
        const ids = idsKey === '' ? [] : idsKey.split(' ');
        const pairs = await Promise.all(
          ids.map(async (id) => [id, await getUserPref(bindingKey(id))] as const),
        );
        if (cancelled) return;
        setBindings(
          Object.fromEntries(
            pairs.filter((p): p is [string, string] => !!p[1]),
          ),
        );
      } catch {
        // Backend unreachable — an empty list reads as "none yet", and the
        // next open re-reads. Nothing is written back from a failed read.
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [idsKey, syncedVersion]);

  const save = useCallback(async (change: (stored: Signature[]) => Signature[]) => {
    const next = await changeStored(change);
    writeGeneration.current += 1;
    setSignatures(next);
  }, []);

  const bind = useCallback(
    async (calendarId: string, signatureId: string | null) => {
      setBindings((prev) => {
        const copy = { ...prev };
        if (signatureId) copy[calendarId] = signatureId;
        else delete copy[calendarId];
        return copy;
      });
      // An empty string, not a deletion: the same marker the default-reminder
      // editor writes, so "deliberately none" survives as a stored answer.
      await setUserPref(bindingKey(calendarId), signatureId ?? '');
    },
    [],
  );

  const forCalendar = useCallback(
    (calendarId: string) => {
      const id = bindings[calendarId];
      return signatures.find((s) => s.id === id) ?? null;
    },
    [bindings, signatures],
  );

  return { signatures, loading, save, forCalendar, bind };
}
