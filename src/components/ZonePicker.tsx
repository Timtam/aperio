import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { useTranslation } from 'react-i18next';

import { delayedSay, say, zonesToChoose, type EdgePick, type ZonesAsked } from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { Modal } from './Modal';

/** How long the typing must pause before the count line is said (122b). */
const COUNT_PAUSE_MS = 600;
/** How far Page Up and Page Down move the marking. */
const PAGE = 10;

export interface ZonePickerProps {
  /** The edge it picks for ("Zeitzone Beginn"). */
  title: string;
  asked: ZonesAsked;
  /** A row was chosen; the caller closes the picker and applies it. */
  onPick: (pick: EdgePick) => void;
  /** Escape, the close button or the backdrop: nothing was chosen. */
  onCancel: () => void;
}

/**
 * The time zone picker on the desktop (DESIGN-series-time-zone.md, stage 11,
 * "Die Zonenliste"; one per edge from DESIGN-event-time-zone.md, stage 2): a
 * dialog nested in the editor, its search field with the first focus and the
 * count line as its description, and a list in which the arrows move a marking
 * (the combobox pattern of the attendee picker). Page Up and Page Down move ten
 * rows, Home and End to the first and last (131a). Enter takes the marked row
 * and does nothing without one, or on a marked-off row, whose text already says
 * why. A marking alone changes nothing. Escape closes the picker alone; the
 * Modal puts the focus back on the button that opened it.
 *
 * The rows are the core's (`cal_core::zone_picker`). The count line is said once
 * the typing pauses (122b), and a choice or a close cancels it (measured
 * 2026-11-22).
 */
export function ZonePicker({ title, asked, onPick, onCancel }: ZonePickerProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const id = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const typed = useRef(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(-1);

  const sayCount = useMemo(() => delayedSay((text) => announce(text), COUNT_PAUSE_MS), [announce]);
  useEffect(() => () => sayCount.cancel(), [sayCount]);

  const { rows, count } = useMemo(() => {
    const list = zonesToChoose(asked, query, t);
    const words = (message: typeof list.count) => say(message, t, i18n.language);
    return {
      rows: list.rows.map((row) => ({ ...row, text: words(row.text) })),
      count: words(list.count),
    };
  }, [asked, query, t, i18n.language]);

  // The count line, once the typing pauses; never for the list as it opens,
  // where it is the search field's description.
  useEffect(() => {
    if (!typed.current) return;
    typed.current = false;
    sayCount.schedule(count);
  }, [rows, count, sayCount]);

  const optionId = (index: number) => `${id}-option-${index}`;
  useEffect(() => {
    if (active < 0) return;
    const option = document.getElementById(optionId(active));
    if (option && typeof option.scrollIntoView === 'function') {
      option.scrollIntoView({ block: 'nearest' });
    }
    // optionId only joins `id`, which never changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  const choose = (index: number) => {
    const row = rows[index];
    if (!row?.can_be_chosen) return;
    sayCount.cancel();
    onPick(row.pick);
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    const last = rows.length - 1;
    const markAt = (index: number) => {
      event.preventDefault();
      if (last < 0) return;
      setActive(Math.max(0, Math.min(last, index)));
    };
    switch (event.key) {
      case 'ArrowDown':
        markAt(active < 0 ? 0 : active + 1);
        return;
      case 'ArrowUp':
        markAt(active < 0 ? 0 : active - 1);
        return;
      case 'PageDown':
        markAt(active + PAGE);
        return;
      case 'PageUp':
        markAt(active < 0 ? 0 : active - PAGE);
        return;
      case 'Home':
        markAt(0);
        return;
      case 'End':
        markAt(last);
        return;
      case 'Enter':
        // Never the surrounding form's submit.
        event.preventDefault();
        if (active >= 0) choose(active);
        return;
      default:
        return;
    }
  };

  const listId = `${id}-list`;
  const countId = `${id}-count`;
  return (
    <Modal
      isOpen
      onClose={() => {
        sayCount.cancel();
        onCancel();
      }}
      title={title}
      initialFocusRef={inputRef}
      className="zone-picker"
    >
      <label className="form__field">
        <span className="form__label">{t('dialogs.seriesTimeZone.searchLabel')}</span>
        <input
          ref={inputRef}
          type="text"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={true}
          aria-controls={listId}
          aria-activedescendant={active >= 0 && active < rows.length ? optionId(active) : undefined}
          aria-describedby={countId}
          autoComplete="off"
          spellCheck={false}
          value={query}
          onChange={(event) => {
            typed.current = true;
            setQuery(event.target.value);
            setActive(-1);
          }}
          onKeyDown={onKeyDown}
        />
      </label>
      <p id={countId} className="zone-picker__count">
        {count}
      </p>
      <ul id={listId} role="listbox" aria-label={t('dialogs.seriesTimeZone.listLabel')} className="zone-picker__list">
        {rows.map((row, index) => (
          <li
            key={row.key}
            id={optionId(index)}
            role="option"
            aria-selected={index === active}
            aria-disabled={row.can_be_chosen ? undefined : true}
            // Mouse-down, so the choice lands before the search field's
            // blur; the main button only, never a right or middle click.
            onMouseDown={(event) => {
              if (event.button !== 0) return;
              event.preventDefault();
              setActive(index);
              choose(index);
            }}
            className={
              'zone-picker__option' +
              (index === active ? ' zone-picker__option--marked' : '') +
              (row.can_be_chosen ? '' : ' zone-picker__option--refused')
            }
          >
            {row.text}
          </li>
        ))}
      </ul>
    </Modal>
  );
}
