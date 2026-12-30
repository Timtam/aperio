import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AccessibilityInfo,
  Pressable,
  StyleSheet,
  Switch,
  Text,
  TextInput,
  View,
} from 'react-native';

import { enterGuest, guestOffers, OpenQuestion, say } from '@aperio/shared';
import type { AttendeeNotice, GuestOffer } from '@aperio/shared';

import { showSaid } from '../a11y/said';
import { useListFocusManager } from '../a11y/useListFocusManager';
import { useCacheReload } from '../state/cacheObserver';
import { useTheme, useThemedStyles, type ThemeColors } from '../theme';

// The guests of an event, the phone's counterpart of the desktop's AttendeePicker.
// Who may be invited, whom a contact stands for, and what is said of it comes from the
// core (`cal_core::guests`). The offers are a list of buttons below the field, not a
// combobox: TalkBack and VoiceOver know none. The reader's focus moves with an added or
// removed guest.

const SEARCH_DEBOUNCE_MS = 180;

export function AttendeesEditor({
  value,
  onChange,
  notify,
  onNotifyChange,
  notice,
  noticeSentence,
  addedNote,
  readOnly = false,
  wayChoice,
}: {
  value: string[];
  onChange: (next: string[]) => void;
  notify: boolean;
  onNotifyChange: (next: boolean) => void;
  /** The shared rule (`attendeeNotice`): `'offer'` shows the "notify
   *  attendees" switch, `'always'` the sentence that says who informs them
   *  (decision 76a), `'none'` neither. */
  notice: AttendeeNotice;
  /** The sentence shown for `'always'`. */
  noticeSentence: string;
  /** A sentence to say right after "X added" about what the new list means,
   *  or null: the editor's notice when the first guest makes the provider
   *  mail them (decision 76a). One announcement, so neither cuts the other
   *  off. */
  addedNote?: (next: string[]) => string | null;
  /** A meeting somebody else organizes: the guests are shown, not edited
   *  (decision 77a). The list stays readable; nothing that would write it
   *  is rendered. */
  readOnly?: boolean;
  /** Who sends the invitations (DESIGN-invitation-file.md, E5): shown under
   *  the guests and before the notice, as on the desktop. */
  wayChoice?: ReactNode;
}) {
  const { t, i18n } = useTranslation();
  const styles = useThemedStyles(makeStyles);
  const { colors } = useTheme();
  const [input, setInput] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [suggestions, setSuggestions] = useState<GuestOffer[]>([]);
  // Move SR focus to the new/sibling row after add/remove (RN won't on its own).
  const { registerRow, registerAdd, onAdd, onRemove } = useListFocusManager(value.length);

  /** Invite who was typed or picked. What invites nobody stays in the field. */
  const enter = (entry: string) => {
    if (entry.trim() === '') return;
    const { guests, said, is_refused } = enterGuest(value, entry);
    const words = say(said, t, i18n.language);
    if (is_refused) {
      showSaid(setError, words);
      return;
    }
    const isNew = guests.length > value.length;
    if (isNew) {
      onAdd();
      onChange(guests);
    }
    const note = isNew ? addedNote?.(guests) : null;
    AccessibilityInfo.announceForAccessibility(note ? `${words} ${note}` : words);
    setError(null);
    setInput('');
    setSuggestions([]);
  };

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
    onChange(out);
    AccessibilityInfo.announceForAccessibility(
      t('dialogs.event.attendees.removed', { name: removed }),
    );
  };

  return (
    <View style={styles.field}>
      {/* A heading over the attendee list and its input, as the task editor's
          date blocks. */}
      <Text
        style={styles.label}
        accessibilityRole={readOnly && value.length === 0 ? undefined : 'header'}
      >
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

      {wayChoice}

      {(notice === 'always' || notice === 'silent') && (
        <Text style={styles.switchLabel} accessible accessibilityRole="text">
          {noticeSentence}
        </Text>
      )}

      {notice === 'offer' && (
        <Pressable
          accessibilityRole="switch"
          accessibilityState={{ checked: notify }}
          accessibilityLabel={t('dialogs.event.fields.notifyAttendees')}
          onPress={() => onNotifyChange(!notify)}
          style={({ pressed }) => [styles.switchRow, pressed && styles.pressed]}
        >
          <Text style={styles.switchLabel} importantForAccessibility="no">
            {t('dialogs.event.fields.notifyAttendees')}
          </Text>
          <View pointerEvents="none">
            <Switch
              value={notify}
              trackColor={{ false: colors.border, true: colors.accent }}
              importantForAccessibility="no"
              accessibilityElementsHidden
            />
          </View>
        </Pressable>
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
    switchRow: {
      flexDirection: 'row',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 12,
      paddingVertical: 10,
      paddingHorizontal: 14,
      borderRadius: 10,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface,
    },
    switchLabel: { flex: 1, fontSize: 16, color: c.textPrimary },
    error: { fontSize: 14, fontWeight: '600', color: c.danger },
    pressed: { opacity: 0.7 },
  });
