import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { readErrorMessage, type ShownBook } from '@aperio/shared';

import { contactBooks } from '../api/client';
import { useCalendarStore } from './calendarStoreContext';
import { useDialogState } from './dialogStateContext';

/** The last answer, so that a view that opens again has its rows at once. It
 *  goes with every `dataVersion`. */
let last: { key: string; version: number; books: ShownBook[] } | null = null;

const kept = (key: string, version: number): ShownBook[] | null =>
  last?.key === key && last.version === version ? last.books : null;

const NOTHING: ShownBook[] = [];

/**
 * The contacts of the address books that are ticked, by book. `hidden` are the
 * others, for a search; `error` says why there are none.
 *
 * A directory can hold some 2000 people. The listbox takes them as long as its
 * options carry neither `aria-setsize` nor `content-visibility: auto`: those
 * two froze Chromium with NVDA, not the number of rows.
 */
export function useContacts() {
  const { t, i18n } = useTranslation();
  const { contactLists, selectedContactListIds, contactListsLoading } =
    useCalendarStore();
  const { dataVersion } = useDialogState();

  // A new array only where what is hidden changed.
  const hiddenKey = JSON.stringify(
    contactLists.map((list) => list.id).filter((id) => !selectedContactListIds.has(id)),
  );
  const hidden = useMemo(() => JSON.parse(hiddenKey) as string[], [hiddenKey]);
  const key = `${i18n.language} ${hiddenKey}`;

  const [books, setBooks] = useState<ShownBook[]>(() => kept(key, dataVersion) ?? NOTHING);
  const [loading, setLoading] = useState(() => kept(key, dataVersion) === null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const known = kept(key, dataVersion);
    if (known) {
      setBooks(known);
      setLoading(false);
    }
    // Until the books are known, none is: one that is not ticked would show.
    if (contactListsLoading) return;
    let cancelled = false;
    if (!known) setLoading(true);
    contactBooks(hidden)
      .then((read) => {
        if (cancelled) return;
        last = { key, version: dataVersion, books: read };
        setBooks(read);
        setError(null);
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(readErrorMessage(err, t));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [contactListsLoading, key, hidden, dataVersion, t]);

  return { books, loading, error, hidden };
}
