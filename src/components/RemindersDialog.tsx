import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  readErrorMessage,
  reminderTapData,
  reminderTapOf,
  type UpcomingReminder,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import {
  getEventById,
  getEvents,
  getTaskById,
  getTasks,
  listUpcomingReminders,
} from '../api/client';
import { useDateFormat } from '../intl/dateFormat';
import { useCalendarStore } from '../state/calendarStoreContext';
import { useDialogState } from '../state/dialogStateContext';
import { resolveReminderTap } from '../state/reminderTapTarget';
import { Modal } from './Modal';

/**
 * Reminders overview dialog (DESIGN.md section 14.6, `Ctrl+Shift+R`).
 *
 * Shows the chronologically sorted list of upcoming reminder triggers
 * that the local scheduler currently has on its plan. Enter on a row
 * opens the underlying event or task in its full edit dialog so the
 * user can adjust the reminder there.
 *
 * Listbox + aria-activedescendant matches the rest of the app's
 * keyboard-first navigation: NVDA stays in focus mode, arrow keys
 * walk the list without ever moving DOM focus, and Enter / Space
 * actuates the focused row.
 */
export interface RemindersDialogProps {
  isOpen: boolean;
  onClose: () => void;
}

export function RemindersDialog({ isOpen, onClose }: RemindersDialogProps) {
  const { t } = useTranslation();
  const fmt = useDateFormat();
  const announce = useAnnouncer();
  const { openTappedEvent, openTaskDialog } = useDialogState();
  const { calendars } = useCalendarStore();

  const [items, setItems] = useState<UpcomingReminder[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [focusIndex, setFocusIndex] = useState(0);

  // Re-fetch whenever the dialog reopens so the list reflects any
  // changes made since the last view.
  useEffect(() => {
    if (!isOpen) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    listUpcomingReminders()
      .then((res) => {
        if (cancelled) return;
        setItems(res);
        setFocusIndex(0);
      })
      .catch((err) => {
        if (cancelled) return;
        setError(readErrorMessage(err, t));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [isOpen, t]);

  useEffect(() => {
    if (focusIndex >= items.length) {
      setFocusIndex(Math.max(0, items.length - 1));
    }
  }, [items.length, focusIndex]);

  const idPrefix = useId();
  const itemId = (i: number) => `${idPrefix}-r-${i}`;

  // Two-track focus: the listbox carries the tab stop when there are
  // rows, otherwise the surrounding section does — so the screen
  // reader can still hear the heading + empty-state message in an
  // empty list. Same idea as ColorLabelDialog / AccountsDialog.
  const listRef = useRef<HTMLUListElement>(null);
  const sectionRef = useRef<HTMLElement>(null);
  // Land focus on the freshly-populated list ONCE after the async load, so
  // arrow keys work — but never yank focus off a control the user Tabbed to
  // during a slow load. Re-armed each mount (the dialog remounts per open). Only
  // acts when focus is still on the loading section or nowhere (<body>/null).
  const landOnLoadRef = useRef(true);
  useEffect(() => {
    if (!isOpen || loading) return;
    if (!landOnLoadRef.current) return;
    const active = document.activeElement;
    if (
      active === sectionRef.current ||
      active === document.body ||
      active === null
    ) {
      landOnLoadRef.current = false;
      (listRef.current ?? sectionRef.current)?.focus({ preventScroll: true });
    }
  }, [isOpen, loading, items.length]);

  const rows = useMemo(
    () =>
      items.map((r) => ({
        ...r,
        when: fmt.format(new Date(r.trigger_at), 'PPPp'),
      })),
    [items, fmt],
  );

  const openRow = useCallback(
    async (r: UpcomingReminder) => {
      // The row opens what a click on its notification opens (TODO A5): THAT
      // occurrence of a series, an external item through its calendar or
      // list, a birthday as its summary. Pushed on top of this list, so
      // closing the editor comes back here; `onClose` first would empty the
      // stack and land the user in the shell.
      const tap = reminderTapOf(reminderTapData(r));
      const target =
        tap == null
          ? ({ kind: 'notFound' } as const)
          : await resolveReminderTap(tap, {
              calendars,
              getEventById,
              getEvents,
              getTaskById,
              getTasks,
            });
      switch (target.kind) {
        case 'event':
          openTappedEvent(target.event, {
            initialScope: target.initialScope,
            shownOccurrence: target.shownOccurrence,
          });
          return;
        case 'task':
          openTaskDialog(target.task);
          return;
        case 'dayStart':
        case 'pendingChanges':
          return;
        case 'notFound':
          // Never the create editor in its place, as the list once opened.
          announce(t('dialogs.reminders.tapNotFound'), 'assertive');
          return;
      }
    },
    [calendars, openTappedEvent, openTaskDialog, announce, t],
  );

  const handleKey = (e: React.KeyboardEvent<HTMLUListElement>) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (rows.length === 0) return;
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        setFocusIndex((i) => Math.min(i + 1, rows.length - 1));
        return;
      case 'ArrowUp':
        e.preventDefault();
        setFocusIndex((i) => Math.max(i - 1, 0));
        return;
      case 'Home':
        e.preventDefault();
        setFocusIndex(0);
        return;
      case 'End':
        e.preventDefault();
        setFocusIndex(rows.length - 1);
        return;
      case 'Enter':
      case ' ':
      case 'Spacebar':
        e.preventDefault();
        if (rows[focusIndex]) openRow(items[focusIndex]);
        return;
      default:
        return;
    }
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={t('dialogs.reminders.title')}
      className="modal--form"
    >
      <div className="form">
        <p
          className="sr-only"
          aria-live="polite"
          aria-atomic="true"
        >
          {loading
            ? t('dialogs.reminders.loading')
            : t('dialogs.reminders.count', { count: rows.length })}
        </p>

        {error && (
          <p role="alert" className="form__error">
            {error}
          </p>
        )}

        <section
          ref={sectionRef}
          tabIndex={rows.length === 0 ? 0 : -1}
          aria-label={t('dialogs.reminders.listLabel')}
          aria-describedby={
            rows.length === 0 && !loading
              ? `${idPrefix}-empty`
              : undefined
          }
          className="reminders-section"
        >
        {rows.length === 0 && !loading && !error && (
          <p id={`${idPrefix}-empty`} className="form__hint">
            {t('dialogs.reminders.empty')}
          </p>
        )}

        {rows.length > 0 && (
          <ul
            ref={listRef}
            role="listbox"
            tabIndex={0}
            aria-label={t('dialogs.reminders.listLabel')}
            aria-activedescendant={itemId(focusIndex)}
            onKeyDown={handleKey}
            className="reminders-list"
          >
            {rows.map((r, i) => {
              const focused = i === focusIndex;
              return (
                <li
                  key={`${r.item_kind}-${r.item_id}-${r.trigger_at}-${i}`}
                  id={itemId(i)}
                  role="option"
                  aria-selected={focused}
                  aria-label={t(
                    r.item_kind === 'event'
                      ? 'dialogs.reminders.eventRow'
                      : 'dialogs.reminders.taskRow',
                    { title: r.title, when: r.when },
                  )}
                  className={
                    'reminders-list__item' +
                    (focused ? ' reminders-list__item--focused' : '')
                  }
                  onClick={() => {
                    setFocusIndex(i);
                    openRow(items[i]);
                  }}
                >
                  <span className="reminders-list__when">{r.when}</span>
                  <span className="reminders-list__title">{r.title}</span>
                  <span className="reminders-list__kind">
                    {t(
                      r.item_kind === 'event'
                        ? 'dialogs.reminders.kindEvent'
                        : 'dialogs.reminders.kindTask',
                    )}
                  </span>
                </li>
              );
            })}
          </ul>
        )}
        </section>

        <div className="form__actions">
          <button type="button" onClick={onClose} className="form__action">
            {t('dialogs.close')}
          </button>
        </div>
      </div>
    </Modal>
  );
}
