import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { say, watchDayNotes, type DayNote } from '@aperio/shared';

/**
 * What the days of a list were marked with, to hang on their headings. Twin of the
 * desktop's.
 *
 * `symbols` is for the eye alone, and hidden from a screen reader; `spoken` goes into the
 * name the heading has anyway, so that it costs no stop of its own.
 */
export function useDayLogSummaries(dayKeys: readonly string[]): {
  symbolsFor: (day: string) => string;
  spokenFor: (day: string) => string | null;
} {
  const { t } = useTranslation();
  const [notes, setNotes] = useState<ReadonlyMap<string, DayNote>>(new Map());
  const days = [...dayKeys].sort();
  const from = days.at(0);
  const to = days.at(-1);
  useEffect(
    () => (from && to ? watchDayNotes(from, to, setNotes) : undefined),
    [from, to],
  );

  const symbolsFor = useCallback((day: string) => notes.get(day)?.symbols ?? '', [notes]);
  const spokenFor = useCallback(
    (day: string) => {
      const note = notes.get(day);
      return note ? say(note.spoken, t) : null;
    },
    [notes, t],
  );
  return { symbolsFor, spokenFor };
}
