import { useCallback, useMemo, useRef, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import {
  errorMessage,
  onVisibility,
  sameIds,
  show,
  shownIds,
  visibilityNow,
  type SourceKind,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';

// What this desktop shows of your calendars, task lists and address books
// (`shared/visibility.ts`).

const NONE: ReadonlySet<string> = new Set();

/** Which of `listed` are shown: none until that is `known`. The same set until it is
 *  another. */
export function useShown(
  kind: SourceKind,
  listed: readonly { id: string; read_only?: boolean }[],
): { ids: ReadonlySet<string>; known: boolean } {
  const visibility = useSyncExternalStore(onVisibility, visibilityNow);
  const last = useRef(NONE);
  const now = useMemo(
    () => (visibility === undefined ? NONE : shownIds(visibility, kind, listed)),
    [visibility, kind, listed],
  );
  last.current = sameIds(last.current, now);
  return { ids: last.current, known: visibility !== undefined };
}

/** Show or hide some of them. What cannot be stored shows as it was, and that is said. */
export function useShow(): (kind: SourceKind, ids: string[], shown: boolean) => void {
  const { t } = useTranslation();
  const announce = useAnnouncer();
  return useCallback(
    (kind, ids, shown) =>
      void show(kind, ids, shown).catch((err: unknown) =>
        announce(t('dialogs.settings.notSaved', { reason: errorMessage(err) })),
      ),
    [announce, t],
  );
}
