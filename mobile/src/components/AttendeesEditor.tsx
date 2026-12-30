import {
  useCallback,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
  type TextInputInstance,
} from 'react-native';

import { enterGuest, guestOffers, OpenQuestion, say } from '@aperio/shared';
import type { GuestOffer } from '@aperio/shared';

import { landOn } from '../a11y/landOn';
import { sayAfterFocusMove, sayAfterFocusMoveEverywhere, showSaid } from '../a11y/said';
import { useListFocusManager } from '../a11y/useListFocusManager';
import { useCacheReload } from '../state/cacheObserver';
import { useThemedStyles, type ThemeColors } from '../theme';

// The guests of an event, the phone's counterpart of the desktop's AttendeePicker.
// Who may be invited, whom a contact stands for, and what is said of it comes from the
// core (`cal_core::guests`). The offers are a list of buttons below the field, not a
// combobox: TalkBack and VoiceOver know none. The reader's focus moves with an added or
// removed guest.

const SEARCH_DEBOUNCE_MS = 180;

export interface GuestEntry {
  /** Enter what is typed. Whether nobody is left in the field: else it says why, and has the
   *  focus. */
  settle(): boolean;
}

export function AttendeesEditor({
  value,
  onChange,
  organizer,
  readOnly = false,
  entryRef,
  onTyped,
}: {
  value: string[];
  /** The address of who organizes the event, where that is known. */
  organizer: string | null;
  /** What `tell` is given at once is said together with who came or went. */
  onChange: (next: string[], tell: (words: string) => void) => void;
  /** A meeting somebody else organizes: the guests are shown, not edited
   *  (decision 77a). The list stays readable; nothing that would write it
   *  is rendered. */
  readOnly?: boolean;
  /** For a save, which takes along what is typed and not entered yet. */
  entryRef?: Ref<GuestEntry>;
  /** Whether something is typed that was not entered: leaving the editor asks then. */
  onTyped?: (isTyped: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const [input, setInput] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [suggestions, setSuggestions] = useState<GuestOffer[]>([]);
  const inputRef = useRef<TextInputInstance>(null);
  // Move SR focus to the new/sibling row after add/remove (RN won't on its own).
  const { registerRow, registerAdd, onAdd, onRemove } = useListFocusManager(value.length);

  /** Other guests, `said` with what follows from that. */
  const change = (next: string[], said: string) => {
    const words = [said];
    let isAtOnce = true;
    onChange(next, (more) => {
      if (isAtOnce) words.push(more);
      else AccessibilityInfo.announceForAccessibility(more);
    });
    isAtOnce = false;
    AccessibilityInfo.announceForAccessibility(words.join(' '));
  };

  /** Invite who was typed or picked. What invites nobody stays in the field: the answer is
   *  why. */
  const invite = (entry: string): string | null => {
    if (entry.trim() === '') return null;
    const { guests, said, is_refused } = enterGuest(value, entry, organizer);
    const words = say(said, t, i18n.language);
    if (is_refused) return words;
    if (guests.length > value.length) {
      onAdd();
      change(guests, words);
    } else {
      AccessibilityInfo.announceForAccessibility(words);
    }
    setError(null);
    setInput('');
    setSuggestions([]);
    return null;
  };
  const enter = (entry: string) => {
    const why = invite(entry);
    if (why === null) return;
    // TalkBack hears a line only where it changes.
    if (why === error) AccessibilityInfo.announceForAccessibility(why);
    else showSaid(setError, why);
  };
  useImperativeHandle(entryRef, () => ({
    settle() {
      const why = invite(input);
      if (why === null) return true;
      setError(why);
      landOn(inputRef.current);
      if (why === error) sayAfterFocusMoveEverywhere(why);
      else sayAfterFocusMove(why);
      return false;
    },
  }));

  // Another calendar may have another organizer, or none.
  useEffect(() => setError(null), [organizer]);

  const isTyped = input.trim() !== '';
  useEffect(() => onTyped?.(isTyped), [onTyped, isTyped]);

  // The contacts that match, looked for once typing pauses. How many there are is said
  // politely, so it does not interrupt it.
  const lastAnnounced = useRef<number>(-1);
  // A book the search had read in the background comes in: search again.
  const [refreshNonce, setRefreshNonce] = useState(0);
  const searchAgain = useCallback(() => setRefreshNonce((n) => n + 1), []);
  useCacheReload('contacts', searchAgain);
  const [question] = useState(() => new OpenQuestion());
  // An answer that comes after the editor closed announces nothing.
  useEffect(() => () => question.about(null), [question]);
  useEffect(() => {
    if (readOnly) return;
    const trimmed = input.trim();
    question.about(trimmed || null);
    if (trimmed.length < 1) {
      setSuggestions([]);
      lastAnnounced.current = -1;
      return;
    }
    const handle = setTimeout(() => {
      const counts = question.ask();
      void guestOffers(trimmed, value)
        .then((offers) => {
          if (!counts()) return;
          setSuggestions(offers);
          // Announce once per settled result set (the debounce already gates
          // this to typing pauses), not on every keystroke.
          if (offers.length !== lastAnnounced.current) {
            lastAnnounced.current = offers.length;
            if (offers.length > 0) {
              AccessibilityInfo.announceForAccessibility(
                t('dialogs.event.attendees.suggestionsCount', { count: offers.length }),
              );
            }
          }
        })
        .catch(() => {
          if (counts()) setSuggestions([]);
        });
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(handle);
  }, [input, value, t, readOnly, refreshNonce, question]);

  const remove = (i: number) => {
    const removed = value[i];
    onRemove(i);
    const out = value.slice();
    out.splice(i, 1);
    change(out, t('dialogs.event.attendees.removed', { name: removed }));
  };

  if (readOnly && value.length === 0) return null;
  return (
    <View style={styles.field}>
      {/* A heading over the attendee list and its input, as the task editor's
          date blocks. */}
      <Text style={styles.label} accessibilityRole="header">
        {t('dialogs.event.fields.attendees')}
      </Text>

      {value.length > 0 && (
        <View
          accessibilityRole="list"
          accessibilityLabel={t('dialogs.event.attendees.chipsLabel')}
          style={styles.list}
        >
          {value.map((attendee, i) => (
            // Index-keyed: controlled add/remove list, no reordering.
            <View key={`${attendee}-${i}`} style={styles.row}>
              <Text
                ref={registerRow(i)}
                style={styles.attendee}
                accessibilityRole="text"
                accessibilityLabel={attendee}
              >
                {attendee}
              </Text>
              {!readOnly && (
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={t('dialogs.event.attendees.removeLabel', {
                    name: attendee,
                  })}
                  onPress={() => remove(i)}
                  style={({ pressed }) => [styles.removeButton, pressed && styles.pressed]}
                >
                  <Text style={styles.removeButtonText}>{t('mobile.delete')}</Text>
                </Pressable>
              )}
            </View>
          ))}
        </View>
      )}

      {!readOnly && (
      <View style={styles.addRow}>
        <TextInput
          ref={inputRef}
          style={styles.input}
          value={input}
          onChangeText={(next) => {
            setInput(next);
            setError(null);
          }}
          placeholder={t('dialogs.event.attendees.placeholder')}
          // Not the heading's word again, nor the Add button's: what goes in.
          accessibilityLabel={t('dialogs.event.attendees.inputLabel')}
          autoCapitalize="none"
          autoCorrect={false}
          keyboardType="email-address"
          returnKeyType="done"
          onSubmitEditing={() => enter(input)}
        />
        <Pressable
          ref={registerAdd}
          accessibilityRole="button"
          accessibilityLabel={t('dialogs.event.attendees.add')}
          onPress={() => enter(input)}
          style={({ pressed }) => [styles.addButton, pressed && styles.pressed]}
        >
          <Text style={styles.addButtonText}>{t('mobile.add')}</Text>
        </Pressable>
      </View>
      )}

      {!readOnly && suggestions.length > 0 && (
        <View
          accessibilityRole="list"
          accessibilityLabel={t('dialogs.event.attendees.popupLabel')}
          style={styles.suggestions}
        >
          {suggestions.map((offer) => (
            <Pressable
              key={`${offer.list_id}/${offer.id}`}
              accessibilityRole="button"
              accessibilityLabel={t('dialogs.event.attendees.suggestionLabel', {
                name: offer.name,
                email: offer.address,
              })}
              onPress={() => enter(offer.entry)}
              style={({ pressed }) => [styles.suggestion, pressed && styles.pressed]}
            >
              <Text style={styles.suggestionName} importantForAccessibility="no">
                {offer.name}
              </Text>
              <Text style={styles.suggestionEmail} importantForAccessibility="no">
                {offer.address}
              </Text>
            </Pressable>
          ))}
        </View>
      )}

      {error != null && (
        <Text style={styles.error} accessibilityRole="text" accessibilityLiveRegion="assertive">
          {error}
        </Text>
      )}
    </View>
  );
}

const makeStyles = (c: ThemeColors) =>
  StyleSheet.create({
    field: { gap: 8 },
    label: { fontSize: 15, fontWeight: '600', color: c.textLabel },
    list: { gap: 8 },
    row: {
      flexDirection: 'row',
      alignItems: 'center',
      gap: 10,
      paddingVertical: 8,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    attendee: { flex: 1, fontSize: 16, color: c.textPrimary },
    addRow: { flexDirection: 'row', gap: 10, alignItems: 'center' },
    input: {
      flex: 1,
      fontSize: 17,
      color: c.textPrimary,
      paddingVertical: 12,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.background,
    },
    addButton: {
      paddingVertical: 12,
      paddingHorizontal: 18,
      borderRadius: 10,
      backgroundColor: c.accent,
      alignItems: 'center',
    },
    addButtonText: { fontSize: 16, fontWeight: '700', color: c.textOnAccent },
    suggestions: { gap: 6 },
    suggestion: {
      gap: 2,
      paddingVertical: 10,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surfaceAlt,
    },
    suggestionName: { fontSize: 16, fontWeight: '600', color: c.textPrimary },
    suggestionEmail: { fontSize: 14, color: c.textSecondary },
    removeButton: {
      paddingVertical: 8,
      paddingHorizontal: 12,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.dangerBorder,
      backgroundColor: c.dangerBg,
    },
    removeButtonText: { fontSize: 14, fontWeight: '600', color: c.danger },
    error: { fontSize: 14, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
  });
