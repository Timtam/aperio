import { useCallback, useId, useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import { isSameDay, isSameMonth, otherPeriod, viewDays } from '@aperio/shared';

import { useAutoFocus } from '../../hooks/useAutoFocus';
import { usePageTurnAnnouncement } from '../../hooks/usePageTurnAnnouncement';
import { useDateWords } from '../../intl/dateWords';
import { useSettings } from '../../state/useSettings';
import { useViewState } from '../../state/viewStateContext';

/** The day of `anchor` in another month of its year; the last one of a month too short for it. */
function inMonth(anchor: Date, month: number): Date {
  const last = new Date(anchor.getFullYear(), month + 1, 0).getDate();
  return new Date(anchor.getFullYear(), month, Math.min(anchor.getDate(), last));
}

/**
 * Year view — 12 mini-month grids as a listbox.
 *
 * Keyboard model from DESIGN.md section 3.3:
 *  - Left/Right move to the previous/next month, wrapping across years.
 *  - Up/Down step a whole year while keeping the same month focused.
 *  - Enter opens the focused month in MonthView.
 *
 * The active month is derived from `anchor.getMonth()`. Changing the
 * focused month means updating `anchor`, which keeps the view state
 * coherent with Ctrl+T (today) and Ctrl+Left/Right (period steps from
 * the global shortcut layer).
 */
export function YearView() {
  const { t } = useTranslation();
  const fmt = useDateWords();
  const { anchor, setAnchor, setView } = useViewState();
  const { weekStartsOn } = useSettings();

  const months = useMemo(
    () => Array.from({ length: 12 }, (_, i) => inMonth(anchor, i)),
    [anchor],
  );
  const today = useMemo(() => new Date(), []);

  const focusIndex = anchor.getMonth();
  const idPrefix = useId();
  const itemId = (i: number) => `${idPrefix}-month-${i}`;
  const listRef = useAutoFocus<HTMLDivElement>();
  // Paged from outside the list: say the year. In the list the focused month
  // names its year.
  usePageTurnAnnouncement(String(anchor.getFullYear()), listRef, {
    focusNameSays: true,
  });

  const openMonth = useCallback(
    (date: Date) => {
      setAnchor(date);
      setView('month');
    },
    [setAnchor, setView],
  );

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      switch (e.key) {
        case 'ArrowLeft':
          e.preventDefault();
          setAnchor(otherPeriod('month', anchor, true));
          return;
        case 'ArrowRight':
          e.preventDefault();
          setAnchor(otherPeriod('month', anchor, false));
          return;
        case 'ArrowUp':
          e.preventDefault();
          setAnchor(otherPeriod('year', anchor, true));
          return;
        case 'ArrowDown':
          e.preventDefault();
          setAnchor(otherPeriod('year', anchor, false));
          return;
        case 'Home':
          e.preventDefault();
          setAnchor(months[0]);
          return;
        case 'End':
          e.preventDefault();
          setAnchor(months[11]);
          return;
        case 'Enter':
        case ' ':
        case 'Spacebar':
          e.preventDefault();
          openMonth(months[focusIndex]);
          return;
        default:
          return;
      }
    },
    [anchor, setAnchor, openMonth, months, focusIndex],
  );

  return (
    <section className="view view--year" aria-label={t('views.year.title')}>
      <header className="view__header">
        <h2>{anchor.getFullYear()}</h2>
      </header>

      <div
        ref={listRef}
        role="listbox"
        data-region-target
        tabIndex={0}
        aria-label={t('views.year.gridLabel')}
        aria-activedescendant={itemId(focusIndex)}
        onKeyDown={handleKeyDown}
        className="year-grid"
      >
        {months.map((month, i) => {
          const cells = viewDays('month_grid', month, weekStartsOn);
          const isCurrentMonth = isSameMonth(month, today);
          const focused = i === focusIndex;
          return (
            <div
              key={month.toISOString()}
              id={itemId(i)}
              role="option"
              aria-selected={focused}
              aria-current={isCurrentMonth ? 'date' : undefined}
              aria-label={t('views.year.monthLabel', {
                month: fmt.month(month),
              })}
              className={
                'year-mini' +
                (isCurrentMonth ? ' year-mini--current' : '') +
                (focused ? ' year-mini--focused' : '')
              }
              onClick={() => openMonth(month)}
              onDoubleClick={() => openMonth(month)}
            >
              <span className="year-mini__title">
                {fmt.monthName(month)}
              </span>
              <div className="year-mini__grid" aria-hidden="true">
                {cells.slice(0, 7).map((d) => (
                  <span key={d.toISOString()} className="year-mini__dow">
                    {fmt.weekdayLetter(d)}
                  </span>
                ))}
                {cells.map((day) => (
                  <span
                    key={day.toISOString()}
                    className={
                      'year-mini__day' +
                      (!isSameMonth(day, month)
                        ? ' year-mini__day--outside'
                        : '') +
                      (isSameDay(day, today) ? ' year-mini__day--today' : '')
                    }
                  >
                    {day.getDate()}
                  </span>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
