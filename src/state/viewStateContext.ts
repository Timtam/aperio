import { createContext, useContext, useEffect } from 'react';

import {
  VIEWS,
  type TimeStepMinutes,
  type ViewId,
  type WeekStart,
} from './viewMath';

/**
 * Active-view state context + consumer hooks. Split out of
 * `ViewStateProvider` so that component file exports only its
 * component (Fast Refresh). The provider implementation lives there.
 */
export interface ViewStateValue {
  view: ViewId;
  anchor: Date;
  /**
   * Counts the user's requests for another period: Back, Today and Forward
   * (toolbar, Ctrl+←/→, Ctrl+T, and the week grid's ↑/↓, which step a
   * week). A view watches it to say the period it now shows when nothing
   * focused in it says so (`usePageTurnAnnouncement`). Other anchor moves —
   * a day step in a grid, a jump from search — do not count.
   */
  pageTurn: number;
  setView: (v: ViewId) => void;
  setAnchor: (d: Date) => void;
  jumpToToday: () => void;
  goPrev: () => void;
  goNext: () => void;
  /**
   * Active "drill-in" calendar. When set, every view reads only this
   * calendar's events; the sidebar's own checkbox selection is
   * preserved verbatim and restored when focus exits. `null` is the
   * default "show all the sidebar's selected calendars" mode.
   */
  focusedCalendarId: string | null;
  enterFocus: (calendarId: string) => void;
  exitFocus: () => void;
  /**
   * First day of the displayed week (0 = Sunday … 6 = Saturday), a synced
   * user preference (`view.weekStart`, DESIGN.md §5.2). Defaults to Monday.
   * A week carries the number of the ISO week most of its days fall in
   * (`cal_core::calendar_week`).
   */
  weekStartsOn: WeekStart;
  setWeekStartsOn: (d: WeekStart) => void;
  /**
   * When on, every view opens on TODAY at each app launch instead of
   * restoring the last-opened day. A synced user preference
   * (`view.startOnToday`); defaults to off (restore last day). Only the
   * launch seed is affected — navigating away during the session works
   * normally.
   */
  startOnToday: boolean;
  setStartOnToday: (v: boolean) => void;
  /**
   * Show cancelled events (RFC 5545 STATUS:CANCELLED / EWS IsCancelled /
   * Graph isCancelled) in the calendar, or hide them. A synced user preference
   * (`view.showCancelledEvents`); defaults to ON (show, for Outlook
   * consistency). Reminders for cancelled events are ALWAYS suppressed
   * core-side, independent of this toggle.
   */
  showCancelledEvents: boolean;
  setShowCancelledEvents: (v: boolean) => void;
  /** {@link showCancelledEvents} as the host has it stored: it leaves the
   *  cancelled ones out by that, so the events are read again as it changes. */
  storedShowCancelledEvents: boolean;
  /**
   * Show and announce calendar weeks: the number in the week and month views
   * and in the toolbar date, and the spoken week when the active day moves
   * into another week. A synced user preference (`view.weekNumbers`);
   * defaults to ON. Seen and spoken switch together; the K key says the week
   * on request either way.
   */
  weekNumbers: boolean;
  setWeekNumbers: (v: boolean) => void;
  /**
   * Offer HIDDEN (deselected) but writable calendars / task lists as assignment
   * targets in the editors + move/copy pickers. Synced user preferences
   * (`pickers.showHiddenCalendarTargets` / `pickers.showHiddenTaskListTargets`);
   * both default ON. Off = only currently-visible containers are pickable (an
   * item's own container is always kept, and read-only ones are never offered).
   */
  /** Minutes one press of a time field's spinner moves. Synced, because it
   *  describes how the user likes to enter times, not this screen. */
  timeStepMinutes: TimeStepMinutes;
  setTimeStepMinutes: (minutes: TimeStepMinutes) => void;
  showHiddenCalendarTargets: boolean;
  setShowHiddenCalendarTargets: (v: boolean) => void;
  showHiddenTaskListTargets: boolean;
  setShowHiddenTaskListTargets: (v: boolean) => void;
}

export const ViewStateContext = createContext<ViewStateValue | null>(null);

export function useViewState(): ViewStateValue {
  const ctx = useContext(ViewStateContext);
  if (!ctx) {
    throw new Error('useViewState must be used inside <ViewStateProvider>');
  }
  return ctx;
}

/**
 * Wire global keyboard shortcuts to the view state.
 *
 * - Ctrl/Cmd + 1..6 → switch view in the order from `viewMath.VIEWS`.
 * - Ctrl/Cmd + T   → jump to today.
 * - Ctrl/Cmd + ←/→ → previous/next period.
 *
 * Ignores keystrokes while the user is typing in a form control.
 */
export function useViewShortcuts(): void {
  const { setView, jumpToToday, goPrev, goNext } = useViewState();

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditableTarget(e.target)) return;
      const cmd = e.ctrlKey || e.metaKey;
      if (!cmd) return;

      if (e.key >= '1' && e.key <= '9') {
        const index = Number(e.key) - 1;
        const next = VIEWS[index];
        if (next) {
          e.preventDefault();
          setView(next);
        }
        return;
      }

      const k = e.key.toLowerCase();
      if (k === 't') {
        e.preventDefault();
        jumpToToday();
        return;
      }
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        goPrev();
        return;
      }
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        goNext();
        return;
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [setView, jumpToToday, goPrev, goNext]);
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName.toLowerCase();
  if (tag === 'input' || tag === 'textarea' || tag === 'select') return true;
  if (target.isContentEditable) return true;
  return false;
}
