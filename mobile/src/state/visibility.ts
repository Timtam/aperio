import { useCallback, useMemo, useRef, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import {
  errorMessage,
  hiddenCalendarsOf,
  onVisibility,
  sameIds,
  show,
  shownIds,
  visibilityNow,
  type SourceKind,
  type Visibility,
} from '@aperio/shared';

import { sayAfterFocusMoveEverywhere } from '../a11y/said';
import { refreshRemindersSoon } from '../reminders/scheduler';

// What this phone shows of your calendars, task lists and address books
// (`shared/visibility.ts`).

const NONE: ReadonlySet<string> = new Set();

/** Which of `listed` are shown: none until that is `known`. The same set until it is
 *  another. */
export function useShown(
  kind: SourceKind,
  listed: readonly { id: string; read_only?: boolean }[],
): { ids: ReadonlySet<string>; known: boolean } {
  const visibility = useVisibility();
  const last = useRef(NONE);
  const now = useMemo(
    () => (visibility === undefined ? NONE : shownIds(visibility, kind, listed)),
    [visibility, kind, listed],
  );
  last.current = sameIds(last.current, now);
  return { ids: last.current, known: visibility !== undefined };
}

/** What you chose to show and to hide, `undefined` until it is known. */
export const useVisibility = (): Visibility | undefined =>
  useSyncExternalStore(onVisibility, visibilityNow);

/** The calendars that are hidden: none until that is known. */
export function useHiddenCalendars(): ReadonlySet<string> {
  const visibility = useVisibility();
  const last = useRef(NONE);
  last.current = sameIds(last.current, hiddenIn(visibility));
  return last.current;
}
const hiddenIn = (visibility: Visibility | undefined): ReadonlySet<string> =>
  visibility === undefined ? NONE : hiddenCalendarsOf(visibility);

/** Show or hide some of them. What cannot be stored shows as it was, and that is said. */
export function useShow(): (kind: SourceKind, ids: string[], shown: boolean) => void {
  const { t } = useTranslation();
  return useCallback(
    (kind, ids, shown) =>
      void show(kind, ids, shown)
        .then(() => {
          // A hidden calendar rings no more, and what was planned stands with the system.
          if (kind === 'calendars') refreshRemindersSoon();
        })
        .catch((err: unknown) =>
          sayAfterFocusMoveEverywhere(t('dialogs.settings.notSaved', { reason: errorMessage(err) })),
        ),
    [t],
  );
}
