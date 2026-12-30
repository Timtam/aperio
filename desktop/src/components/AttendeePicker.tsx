import {
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type Ref,
} from 'react';
import { useTranslation } from 'react-i18next';

import {
  enterGuest,
  guestOffers,
  OpenQuestion,
  sameContact,
  say,
  type GuestOffer,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useDialogState } from '../state/dialogStateContext';

/**
 * The guests of an event (DESIGN.md §10.4): a chip for each, and a combobox that
 * offers contacts with a mail address. Who may be invited, and what is said of it,
 * comes from the core (`cal_core::guests`).
 *
 * ARIA shape: the W3C APG's combobox with a listbox popup. The best offer is
 * highlighted by itself, but for who typed a whole address of somebody else.
 *
 * Keyboard:
 *  - ArrowDown / ArrowUp move through the offers
 *  - Enter takes the highlighted offer, or what was typed where none is
 *  - Tab takes the highlighted offer too; what was typed stays in the field
 *  - Escape closes the popup without taking anything
 *  - Backspace in the empty field removes the last guest
 */

const SEARCH_DEBOUNCE_MS = 180;

export interface AttendeePickerProps {
  /** Each a mail address, or `Name <address>`. */
  value: string[];
  /** What it says by `tell` at once, that the guests now get mail, say, is said together with
   *  who was added or removed: neither cuts the other off. */
  onChange: (next: string[], tell: (words: string) => void) => void;
  /** The address of who organizes the event, where that is known. */
  organizer: string | null;
  /** The id of what names the field. */
  labelledBy?: string;
  /** For a save, which takes along what is typed and not entered yet. */
  entryRef?: Ref<GuestEntry>;
}

export interface GuestEntry {
  /** Enter what is typed. Whether nobody is left in the field: else it says why, and has the
   *  focus. */
  settle(): boolean;
  /** Whether something is typed that was not entered. */
  isTyped(): boolean;
}

export function AttendeePicker({
  value,
  onChange,
  organizer,
  labelledBy,
  entryRef,
}: AttendeePickerProps) {
  const { t, i18n } = useTranslation();
  const announce = useAnnouncer();
  const id = useId();
  const inputRef = useRef<HTMLInputElement>(null);

  const [query, setQuery] = useState('');
  // Debounced query — what actually drives the search command.
  // 180ms is the sweet spot in our local tests: short enough that
  // the user doesn't perceive it as laggy, long enough that
  // typing "max@example.com" doesn't trigger 17 round-trips.
  const [debouncedQuery, setDebouncedQuery] = useState('');
  useEffect(() => {
    const handle = window.setTimeout(
      () => setDebouncedQuery(query),
      SEARCH_DEBOUNCE_MS,
    );
    return () => window.clearTimeout(handle);
  }, [query]);

  const [suggestions, setSuggestions] = useState<GuestOffer[]>([]);
  const [highlightedIndex, setHighlightedIndex] = useState<number>(-1);
  const [open, setOpen] = useState(false);
  /** Why what was entered invites nobody, until something else is typed. */
  const [refusal, setRefusal] = useState<string | null>(null);
  const { dataVersion } = useDialogState();
  const [question] = useState(() => new OpenQuestion());
  /** The query the suggestions answer, and the suggestions. */
  const answered = useRef<{ query: string; hits: GuestOffer[] } | null>(null);
  const highlighted = useRef(-1);
  highlighted.current = highlightedIndex;
  // Two answers may come before the next render, and the second one asks who
  // the first one highlighted.
  const highlight = useCallback((index: number) => {
    highlighted.current = index;
    setHighlightedIndex(index);
  }, []);

  // Run the search whenever the debounced needle changes, and again when a
  // book it had read in the background comes in (`dataVersion`). Empty /
  // whitespace queries close the popup without a wire hit.
  useEffect(() => {
    const trimmed = debouncedQuery.trim();
    question.about(trimmed || null);
    if (trimmed.length < 1) {
      answered.current = null;
      setSuggestions([]);
      setOpen(false);
      setHighlightedIndex(-1);
      return;
    }
    const counts = question.ask();
    guestOffers(trimmed, value)
      .then((offers) => {
        if (!counts()) return;
        const before =
          answered.current?.query === trimmed ? answered.current.hits : null;
        // The same question, answered again: whoever is highlighted stays in
        // the list and stays it, so Enter adds nobody else.
        const held = before?.[highlighted.current];
        const isHeld = (offer: GuestOffer) => held != null && sameContact(offer, held);
        const filtered =
          held && !offers.some(isHeld) ? [...offers.slice(0, -1), held] : offers;
        answered.current = { query: trimmed, hits: filtered };
        setSuggestions(filtered);
        if (before !== null && before.length > 0) {
          // A popup the user closed stays closed.
          highlight(filtered.findIndex(isHeld));
          if (filtered.length === 0) setOpen(false);
          return;
        }
        // Hits that only come later open nothing where the user has gone on.
        setOpen(
          filtered.length > 0 &&
            (before === null || document.activeElement === inputRef.current),
        );
        highlight(filtered.findIndex((offer) => offer.is_first_choice));
      })
      .catch((err) => {
        if (!counts()) return;
        console.warn('guest_offers failed', err);
        answered.current = { query: trimmed, hits: [] };
        setSuggestions([]);
        setOpen(false);
      });
  }, [debouncedQuery, value, dataVersion, question, highlight]);

  const optionId = useCallback(
    (i: number) => `${id}-opt-${i}`,
    [id],
  );

  // Another calendar may have another organizer, or none.
  useEffect(() => setRefusal(null), [organizer]);

  /** Change the guests, and say so. */
  const change = useCallback(
    (next: string[], words: string) => {
      const said = [words];
      onChange(next, (note) => said.push(note));
      announce(said.join(' '));
    },
    [onChange, announce],
  );

  /** Whether it is entered. */
  const addAttendee = useCallback(
    (entry: string): boolean => {
      if (!entry.trim()) return true;
      const { guests, said, is_refused } = enterGuest(value, entry, organizer);
      const words = say(said, t, i18n.language);
      if (is_refused) {
        setRefusal(words);
        announce(words);
        return false;
      }
      if (guests.length > value.length) change(guests, words);
      else announce(words);
      setRefusal(null);
      setQuery('');
      setDebouncedQuery('');
      setSuggestions([]);
      setOpen(false);
      setHighlightedIndex(-1);
      return true;
    },
    [value, organizer, change, announce, t, i18n.language],
  );

  useImperativeHandle(
    entryRef,
    () => ({
      settle() {
        const isSettled = addAttendee(query);
        if (!isSettled) inputRef.current?.focus();
        return isSettled;
      },
      isTyped: () => query.trim() !== '',
    }),
    [addAttendee, query],
  );

  const removeAt = useCallback(
    (index: number) => {
      const next = value.slice();
      const [removed] = next.splice(index, 1);
      if (removed) change(next, t('dialogs.event.attendees.removed', { name: removed }));
      // Focus stays inside the picker — return to the input so the
      // user can keep adding without reaching for the mouse.
      queueMicrotask(() => inputRef.current?.focus());
    },
    [value, change, t],
  );

  /** The highlighted offer, where it answers what is typed by now. */
  const chosen = useCallback(
    () =>
      answered.current?.query === query.trim() ? suggestions[highlightedIndex] : undefined,
    [query, suggestions, highlightedIndex],
  );

  const handleKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLInputElement>) => {
      switch (event.key) {
        case 'ArrowDown':
          if (suggestions.length === 0) return;
          event.preventDefault();
          setOpen(true);
          setHighlightedIndex((i) =>
            Math.min(i + 1, suggestions.length - 1),
          );
          return;
        case 'ArrowUp':
          if (suggestions.length === 0) return;
          event.preventDefault();
          setOpen(true);
          setHighlightedIndex((i) => Math.max(i - 1, 0));
          return;
        case 'Enter':
          // Prevent the surrounding form from submitting. The
          // picker is inside the EventDialog's form, and a stray
          // Enter on the input would save-and-close instead of
          // adding the attendee — which is almost certainly NOT
          // what the user means while typing in the picker.
          event.preventDefault();
          addAttendee(chosen()?.entry ?? query);
          return;
        case 'Escape':
          if (open) {
            // Eat the keystroke so the surrounding Modal doesn't
            // close on the same Escape.
            event.stopPropagation();
            setOpen(false);
            setHighlightedIndex(-1);
          }
          return;
        case 'Tab':
          // Autoselect-on-tab: commit the highlighted suggestion
          // before focus leaves, then close the popup. The user
          // expects "type-tab" to confirm; the APG autoselect
          // pattern recommends this for email-shaped pickers.
          {
            const offer = chosen();
            if (offer) addAttendee(offer.entry);
          }
          setOpen(false);
          return;
        case 'Backspace':
          if (query.length === 0 && value.length > 0) {
            event.preventDefault();
            removeAt(value.length - 1);
          }
          return;
        default:
          return;
      }
    },
    [
      suggestions,
      open,
      query,
      value,
      addAttendee,
      removeAt,
      chosen,
    ],
  );

  const popupId = `${id}-popup`;
  const refusalId = `${id}-refusal`;

  // Picker is a single, self-contained block — no portal, sits
  // where the dialog lays it out. The popup is absolutely
  // positioned below the input via CSS.
  const showPopup = open && suggestions.length > 0;

  // Stable input-aria-activedescendant: only set when the popup is
  // open AND a real option is highlighted, otherwise NVDA reads
  // the option name on every focus event even when the listbox
  // isn't visible.
  const ariaActiveDescendant = useMemo(() => {
    if (!showPopup || highlightedIndex < 0) return undefined;
    return optionId(highlightedIndex);
  }, [showPopup, highlightedIndex, optionId]);

  return (
    <div className="attendee-picker">
      {value.length > 0 && (
        <ul
          role="list"
          className="attendee-picker__chips"
          aria-label={t('dialogs.event.attendees.chipsLabel')}
        >
          {value.map((entry, i) => (
            <li
              key={`${entry}-${i}`}
              role="listitem"
              className="attendee-picker__chip"
            >
              <span className="attendee-picker__chip-text">{entry}</span>
              <button
                type="button"
                className="attendee-picker__chip-remove"
                onClick={() => removeAt(i)}
                aria-label={t('dialogs.event.attendees.removeLabel', {
                  name: entry,
                })}
              >
                <span aria-hidden="true">×</span>
              </button>
            </li>
          ))}
        </ul>
      )}

      <div className="attendee-picker__combo">
        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setRefusal(null);
          }}
          onKeyDown={handleKeyDown}
          onFocus={() => {
            if (suggestions.length > 0) setOpen(true);
          }}
          onBlur={() => {
            // Close the popup on blur, but don't commit — the user
            // may have clicked a chip's delete button or the
            // surrounding form. Click on an option fires before
            // blur, so the suggestion add path runs first.
            setOpen(false);
          }}
          placeholder={t('dialogs.event.attendees.placeholder')}
          role="combobox"
          aria-labelledby={labelledBy}
          aria-controls={popupId}
          aria-expanded={showPopup}
          aria-autocomplete="list"
          aria-activedescendant={ariaActiveDescendant}
          aria-invalid={refusal != null || undefined}
          aria-describedby={refusal != null ? refusalId : undefined}
          autoComplete="off"
          spellCheck={false}
          className="attendee-picker__input"
        />

        {showPopup && (
          <ul
            id={popupId}
            role="listbox"
            className="attendee-picker__popup"
            aria-label={t('dialogs.event.attendees.popupLabel')}
          >
            {suggestions.map((c, i) => {
              const focused = i === highlightedIndex;
              return (
                <li
                  key={`${c.list_id}/${c.id}`}
                  id={optionId(i)}
                  role="option"
                  aria-selected={focused}
                  // Mouse-down (not click) so the option commits
                  // BEFORE the input's blur handler fires and
                  // closes the popup. Otherwise clicking with the
                  // mouse never lands.
                  onMouseDown={(e) => {
                    e.preventDefault();
                    addAttendee(c.entry);
                  }}
                  className={
                    'attendee-picker__option' +
                    (focused ? ' attendee-picker__option--focused' : '')
                  }
                >
                  <span className="attendee-picker__option-name">
                    {c.name}
                  </span>
                  <span className="attendee-picker__option-email">
                    {c.address}
                  </span>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      {refusal != null && (
        <p id={refusalId} className="form__error">
          {refusal}
        </p>
      )}
    </div>
  );
}
