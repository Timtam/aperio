import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';

import { useSettings, useSettingsKnown } from './useSettings';
import { today, turned, VIEWS, type ViewId } from './viewMath';
import { ViewStateContext, type ViewStateValue } from './viewStateContext';

/**
 * Active-view state + navigation shortcuts.
 *
 * - `view` — the active calendar/task view.
 * - `anchor` — the date the view is centred on (the focused day in
 *   WeekView, the visible month in MonthView, etc.).
 * - `jumpToToday`, `prevPeriod`, `nextPeriod`, `setView`, `setAnchor` —
 *   intent-level navigation. The shortcut layer (`useViewShortcuts`)
 *   binds Ctrl+1..6, Ctrl+T, Ctrl+Left/Right to them.
 *
 * The view and anchor persist in `localStorage` so the app reopens where
 * the user left it. Anchor persistence intentionally only stores the
 * date — never reusing yesterday's day at midnight surprises nobody.
 */

const STORAGE_KEY = 'aperio.view.v1';
interface PersistedView {
  view?: ViewId;
  anchor?: string;
  focusedCalendarId?: string | null;
  /** A copy of what you set, which the host tells only after the first view was
   *  drawn: without it that would show the day before, and then jump to today. */
  startOnToday?: boolean;
}

function readPersisted(): PersistedView {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    return JSON.parse(raw) as PersistedView;
  } catch {
    return {};
  }
}

function isValidView(v: unknown): v is ViewId {
  return typeof v === 'string' && (VIEWS as readonly string[]).includes(v);
}

export function ViewStateProvider({ children }: { children: ReactNode }) {
  const initial = readPersisted();
  const [view, setViewState] = useState<ViewId>(() =>
    isValidView(initial.view) ? initial.view : 'week',
  );
  const [anchor, setAnchorState] = useState<Date>(() => {
    // The last-opened day, unless the app is to open on today.
    if (!initial.startOnToday && initial.anchor) {
      const d = new Date(initial.anchor);
      if (!Number.isNaN(d.getTime())) return d;
    }
    return today();
  });
  const [focusedCalendarId, setFocusedCalendarId] = useState<string | null>(
    () =>
      typeof initial.focusedCalendarId === 'string'
        ? initial.focusedCalendarId
        : null,
  );
  // Only for the next launch: the day you are looking at stays.
  const known = useSettingsKnown();
  const set = useSettings();
  const startOnToday = known ? set.startOnToday : (initial.startOnToday ?? false);

  useEffect(() => {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({
          view,
          anchor: anchor.toISOString(),
          focusedCalendarId,
          // The next launch chooses its day before the settings are read.
          startOnToday,
        }),
      );
    } catch {
      // Quota / private mode — non-fatal.
    }
  }, [view, anchor, focusedCalendarId, startOnToday]);

  // Counts the user's requests for another period (Back, Today, Forward,
  // Ctrl+←/→, Ctrl+T), so a view can say the period it now shows.
  const [pageTurn, setPageTurn] = useState(0);
  const setView = useCallback((v: ViewId) => setViewState(v), []);
  const setAnchor = useCallback((d: Date) => setAnchorState(d), []);
  const jumpToToday = useCallback(() => {
    setAnchorState(today());
    setPageTurn((n) => n + 1);
  }, []);
  const goPrev = useCallback(() => {
    setAnchorState((d) => turned(view, d, true));
    setPageTurn((n) => n + 1);
  }, [view]);
  const goNext = useCallback(() => {
    setAnchorState((d) => turned(view, d, false));
    setPageTurn((n) => n + 1);
  }, [view]);
  const enterFocus = useCallback(
    (calendarId: string) => setFocusedCalendarId(calendarId),
    [],
  );
  const exitFocus = useCallback(() => setFocusedCalendarId(null), []);

  const value = useMemo<ViewStateValue>(
    () => ({
      view,
      anchor,
      pageTurn,
      setView,
      setAnchor,
      jumpToToday,
      goPrev,
      goNext,
      focusedCalendarId,
      enterFocus,
      exitFocus,
    }),
    [
      view,
      anchor,
      pageTurn,
      setView,
      setAnchor,
      jumpToToday,
      goPrev,
      goNext,
      focusedCalendarId,
      enterFocus,
      exitFocus,
    ],
  );

  return (
    <ViewStateContext.Provider value={value}>
      {children}
    </ViewStateContext.Provider>
  );
}

