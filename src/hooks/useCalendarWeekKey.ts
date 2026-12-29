import { useEffect } from 'react';
import { useTranslation } from 'react-i18next';

import { calendarWeekOf, calendarWeekSentence, localDateKey } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { CALENDAR_VIEWS } from '../state/calendarDay';
import { useSettings } from '../state/useSettings';
import { useViewState } from '../state/viewStateContext';

/**
 * The K key: say the calendar week of the day the view stands on, with its
 * days — "Kalenderwoche 45, 2. bis 8. November 2026" (calendar-week TODO). A
 * request, so it answers whether or not weeks are shown and announced
 * otherwise.
 *
 * The day is the anchor, which the day, week, month and year views move
 * with their focus. A view that moves its focus without it — the agenda's
 * entries — names the focused entry's day in `data-active-day` on its list.
 *
 * Only inside the calendar view itself. The sidebar finds entries by their
 * first letters, so a K there belongs to it, as it does in every text field;
 * the backlog is a region of its own that stands on no day, and its groups
 * name their weeks themselves.
 */
export function useCalendarWeekKey(): void {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const { view, anchor } = useViewState();
  const { weekStartsOn } = useSettings();

  useEffect(() => {
    if (!CALENDAR_VIEWS.has(view)) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key.toLowerCase() !== 'k') return;
      if (!(e.target instanceof HTMLElement)) return;
      const tag = e.target.tagName.toLowerCase();
      if (tag === 'input' || tag === 'textarea' || tag === 'select') return;
      if (e.target.isContentEditable) return;
      const region = e.target.closest<HTMLElement>('[data-region]');
      if (region?.dataset.region !== 'view') return;
      e.preventDefault();
      const day =
        e.target.closest<HTMLElement>('[data-active-day]')?.dataset.activeDay ??
        localDateKey(anchor);
      const week = calendarWeekOf(day, weekStartsOn);
      announce(calendarWeekSentence(t, i18n.language, week));
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [view, anchor, weekStartsOn, announce, t, i18n.language]);
}
